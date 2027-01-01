//! Reads the uncompressed YUYV stream from the MS2130 or MS2130S card directly through usbdevfs (no system driver needed).
//!
//! The transparent-mode registers were discovered by Steve Markgraf's hsdaoh project:
//! https://github.com/steve-m/hsdaoh
use libc::{c_int, c_uint, c_ulong, c_void};
use std::io::{Error, Result};
use std::sync::{Mutex, atomic::{AtomicBool, Ordering}};

#[repr(C)]
struct Ctrl { typ: u8, req: u8, value: u16, index: u16, len: u16, timeout: u32, data: *mut c_void }

#[repr(C)]
struct Urb {
    typ: u8, endpoint: u8, status: c_int, flags: c_uint, buffer: *mut c_void, length: c_int, actual: c_int,
    start_frame: c_int, packets: c_int, errors: c_int, signr: c_uint, context: *mut c_void,
}

const fn ioc(dir: c_ulong, nr: c_ulong, size: usize) -> c_ulong {
    dir << 30 | (size as c_ulong) << 16 | (b'U' as c_ulong) << 8 | nr
}
const CONTROL: c_ulong = ioc(3, 0, size_of::<Ctrl>());
const SUBMIT: c_ulong = ioc(2, 10, size_of::<Urb>());
const DISCARD: c_ulong = ioc(0, 11, 0);
const REAP_NOWAIT: c_ulong = ioc(1, 13, size_of::<*mut c_void>());
const CLEAR_HALT: c_ulong = ioc(2, 21, 4);

fn ioctl<T>(fd: c_int, req: c_ulong, arg: *mut T) -> Result<c_int> {
    let r = unsafe { libc::ioctl(fd, req as _, arg) };
    if r < 0 { Err(Error::last_os_error()) } else { Ok(r) }
}

fn msg(s: &str) -> Error {
    Error::other(s.to_string())
}

/// Parameters picked from the card's USB descriptors.
#[derive(Debug, Clone, Copy)]
pub struct Mode { interface: u8, endpoint: u8, packet: usize, format: u8, frame: u8, interval: u32 }

pub fn find_mode(desc: &[u8], w: u16, h: u16) -> Option<Mode> {
    let (mut i, mut streaming, mut iface, mut format, mut found, mut ep) = (0, false, 0, None, None, None);
    while i + 2 <= desc.len() {
        let n = desc[i] as usize;
        if n < 2 || i + n > desc.len() { break; }
        let d = &desc[i..i + n];
        match d[1] {
            4 if n >= 9 => {
                streaming = (d[5], d[6]) == (14, 2);
                if streaming { iface = d[2]; }
            }
            0x24 if streaming && n > 3 => match d[2] {
                4 if n > 20 && d[5..9] == *b"YUY2" => format = Some(d[3]),
                4 | 6 => format = None,
                5 if n >= 30 && format.is_some() && found.is_none() && [d[5], d[6], d[7], d[8]] == [w.to_le_bytes(), h.to_le_bytes()].concat()[..] => {
                    let fps = d[26..].chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).min();
                    found = fps.zip(format).map(|(t, f)| (f, d[3], t));
                }
                _ => {}
            },
            5 if streaming && n >= 7 && d[2] & 0x80 != 0 && d[3] & 3 == 2 => {
                ep = Some((iface, d[2], (d[4] as usize | (d[5] as usize) << 8) & 2047));
            }
            _ => {}
        }
        i += n;
    }
    let ((interface, endpoint, packet), (format, frame, interval)) = (ep?, found?);
    (packet > 0).then_some(Mode { interface, endpoint, packet, format, frame, interval })
}

fn control(fd: c_int, typ: u8, req: u8, value: u16, index: u16, data: &mut [u8]) -> Result<usize> {
    let mut c = Ctrl { typ, req, value, index, len: data.len() as u16, timeout: 1000, data: data.as_mut_ptr() as _ };
    ioctl(fd, CONTROL, &mut c).map(|n| n as usize)
}

/// The chip families differ in how registers are reached over HID and where the picture registers are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Chip { Ms2130, Ms2130s }

impl Chip {
    /// Chip and HID interface number, from the card's USB descriptors. None means no command may be sent:
    /// an MS2130S takes a report in the MS2130 format for a flash write and damages its own firmware.
    /// The size of the HID report descriptor tells the formats apart, also on cards sold under another USB ID.
    pub fn find(desc: &[u8]) -> Option<(Chip, u8)> {
        let id = desc.get(8..12)?;
        let (mut i, mut hid) = (0, None);
        while i + 2 <= desc.len() {
            let n = desc[i] as usize;
            if n < 2 || i + n > desc.len() { break; }
            let d = &desc[i..i + n];
            match d[1] {
                4 if n >= 9 => hid = (d[5] == 3).then_some(d[2]),
                0x21 if n >= 9 && d[6] == 0x22 => if let Some(interface) = hid {
                    let chip = match u16::from_le_bytes([d[7], d[8]]) {
                        54 => Chip::Ms2130s,
                        23 => Chip::Ms2130,
                        _ if id == [0x5F, 0x34, 0x30, 0x21] => Chip::Ms2130, // 345F:2130
                        _ => return None,
                    };
                    return Some((chip, interface));
                },
                _ => {}
            }
            i += n;
        }
        None
    }

    /// HID feature report carrying a command: its wValue and bytes.
    fn report(self, op: u8, addr: u16, value: u8) -> (u16, Vec<u8>) {
        let [hi, lo] = addr.to_be_bytes();
        let command = [op, hi, lo, value, 0, 0, 0, 0];
        match self {
            Chip::Ms2130 => (0x0300 | op as u16, command.to_vec()),
            Chip::Ms2130s => (0x0301, [&[1], &command[..]].concat()),
        }
    }
}

const READ: u8 = 0xB5;
const WRITE: u8 = 0xB6;

/// Register access to an open card. Only touches RAM, never the flash.
pub struct Card {
    pub fd: c_int,
    chip: Chip,
    hid: u16,
    /// A read takes two transfers that must not be mixed with another thread's.
    busy: Mutex<()>,
}

impl Card {
    pub fn new(fd: c_int, (chip, hid): (Chip, u8)) -> Card { Card { fd, chip, hid: hid as u16, busy: Mutex::new(()) } }

    /// Writes one register. Takes about 4 ms.
    pub fn write(&self, addr: u16, value: u8) -> Result<()> {
        let (report, mut data) = self.chip.report(WRITE, addr, value);
        let _busy = self.busy.lock().unwrap();
        control(self.fd, 0x21, 0x09, report, self.hid, &mut data).map(|_| ()) // SET_REPORT feature
    }

    pub fn read(&self, addr: u16) -> Result<u8> {
        let (report, mut data) = self.chip.report(READ, addr, 0);
        let _busy = self.busy.lock().unwrap();
        control(self.fd, 0x21, 0x09, report, self.hid, &mut data)?;
        match self.chip {
            Chip::Ms2130 => {
                let mut r = [0u8; 8];
                control(self.fd, 0xA1, 0x01, 0x0300, self.hid, &mut r)?;
                Ok(r[3])
            }
            Chip::Ms2130s => {
                let mut r = [0u8; 9];
                control(self.fd, 0xA1, 0x01, 0x0301, self.hid, &mut r)?;
                if r[1..4] != data[1..4] { return Err(msg("The card answered another command")); }
                Ok(r[4])
            }
        }
    }

    /// Turns one bit on or off. The MS2130S may use the other bits, so they are kept there.
    pub fn switch(&self, addr: u16, bit: u8, on: bool) -> Result<()> {
        let other = if self.chip == Chip::Ms2130s { self.read(addr)? & !bit } else { 0 };
        self.write(addr, if on { other | bit } else { other })
    }

    /// Turns on transparent mode: the card returns exact pixel values with no colour processing, sharpening or scaling.
    /// The card forgets it when the HDMI signal changes, so call this again then.
    /// `all`: also the MS2130S registers that hsdaoh sets only once per stream.
    pub fn set_transparent(&self, all: bool) -> Result<()> {
        let (always, once): (&[(u16, u8)], &[(u16, u8)]) = match self.chip {
            Chip::Ms2130 => (&[
                (0xF039, 0x00), (0xF030, 0x02), // treat the input as YCbCr 4:2:2: byte 1 = G channel, byte 2 = R channel
                (0xF6B0, 0x00),                 // sharpening off
                (0xF6BE, 0x11), (0xF6BF, 0x11), // brightness and colour adjustment off
                (0xF65C, 0x10), (0xF65E, 0x10), // horizontal and vertical scaling off
                (0xF600, 0x80),                 // chroma interpolation off
            ], &[]),
            Chip::Ms2130s => (&[
                (0xF130, 0x12),                 // treat the input as YCbCr 4:2:2
                (0xFC80, 0x00),                 // sharpening off
                (0xFC8E, 0x11), (0xFC8F, 0x11), // brightness and colour adjustment off
            ], &[
                (0xF618, 0x11), (0xF135, 0x0A), // chroma interpolation off
            ]),
        };
        for &(addr, value) in always.iter().chain(if all { once } else { &[] }) {
            self.write(addr, value)?;
        }
        Ok(())
    }
}

/// Negotiates the format and returns the largest payload transfer size.
fn negotiate(fd: c_int, m: &Mode) -> Result<usize> {
    let ix = m.interface as u16;
    let mut p = [0u8; 34];
    let n = control(fd, 0xA1, 0x81, 0x0100, ix, &mut p)?.max(26); // GET_CUR probe to learn the length
    p = [0; 34];
    p[0] = 1;
    p[2] = m.format;
    p[3] = m.frame;
    p[4..8].copy_from_slice(&m.interval.to_le_bytes());
    control(fd, 0x21, 0x01, 0x0100, ix, &mut p[..n])?; // SET_CUR probe
    control(fd, 0xA1, 0x81, 0x0100, ix, &mut p[..n])?;
    control(fd, 0x21, 0x01, 0x0200, ix, &mut p[..n])?; // SET_CUR commit
    Ok(u32::from_le_bytes(p[22..26].try_into().unwrap()) as usize)
}

/// Joins UVC payloads into raw frames of exactly `size` bytes.
struct Assembler { buf: Vec<u8>, size: usize, fid: u8, ok: bool, in_payload: usize, payload_max: usize }

impl Assembler {
    fn new(payload_max: usize, size: usize) -> Assembler {
        Assembler { buf: Vec::with_capacity(size), size, fid: 2, ok: true, in_payload: 0, payload_max }
    }

    fn flush(&mut self, out: &mut impl FnMut(Vec<u8>)) {
        if self.ok && self.buf.len() == self.size {
            out(std::mem::replace(&mut self.buf, Vec::with_capacity(self.size)));
        }
        self.buf.clear();
        self.ok = true;
    }

    /// `short`: the payload ends here (short USB packet).
    fn push(&mut self, d: &[u8], short: bool, out: &mut impl FnMut(Vec<u8>)) {
        let mut body = d;
        let mut eof = false;
        if self.in_payload == 0 && !d.is_empty() {
            let n = d[0] as usize;
            if n < 2 || n > d.len() {
                self.ok = false;
            } else {
                let (fid, flags) = (d[1] & 1, d[1]);
                if fid != self.fid {
                    self.flush(out);
                    self.fid = fid;
                }
                self.ok &= flags & 0x40 == 0;
                eof = flags & 2 != 0;
                body = &d[n..];
            }
        }
        if self.buf.len() + body.len() > self.size {
            self.ok = false;
        } else {
            self.buf.extend_from_slice(body);
        }
        self.in_payload += d.len();
        if short || self.in_payload >= self.payload_max {
            self.in_payload = 0;
        }
        if eof && self.in_payload == 0 {
            self.flush(out);
        }
    }

    fn broken(&mut self) {
        self.ok = false;
        self.in_payload = 0;
    }
}

/// Reads until `stop` is set or the card is unplugged. Every complete frame of `frame` bytes goes to `out`.
pub fn stream(fd: c_int, m: &Mode, frame: usize, stop: &AtomicBool, mut out: impl FnMut(Vec<u8>)) -> Result<()> {
    let _ = ioctl(fd, CLEAR_HALT, &mut (m.endpoint as c_uint)); // stop a previous stream if there is one
    let payload = negotiate(fd, m)?;
    if payload == 0 {
        return Err(msg("The card did not report a transfer size"));
    }
    let size = payload.min(64 << 10).next_multiple_of(m.packet);
    let count = ((4 << 20) / size).clamp(4, 128);
    let mut bufs: Vec<Vec<u8>> = (0..count).map(|_| vec![0u8; size]).collect();
    let mut urbs: Vec<Box<Urb>> = bufs.iter_mut().enumerate().map(|(i, b)| Box::new(Urb {
        typ: 3, endpoint: m.endpoint, status: 0, flags: 0, buffer: b.as_mut_ptr() as _, length: size as c_int, actual: 0,
        start_frame: 0, packets: 0, errors: 0, signr: 0, context: i as *mut c_void,
    })).collect();
    let mut asm = Assembler::new(payload, frame);
    let mut pending = 0usize;
    let mut result = Ok(());
    for u in urbs.iter_mut() {
        match ioctl(fd, SUBMIT, &mut **u) {
            Ok(_) => pending += 1,
            Err(e) if pending < 4 => { result = Err(e); break; }
            Err(_) => break, // out of usbfs memory: use what we have
        }
    }
    let mut idle = 0;
    while result.is_ok() && !stop.load(Ordering::Relaxed) {
        let mut done: *mut Urb = std::ptr::null_mut();
        match ioctl(fd, REAP_NOWAIT, &mut done) {
            Err(e) if e.raw_os_error() == Some(libc::EAGAIN) => {
                let mut p = libc::pollfd { fd, events: libc::POLLOUT, revents: 0 };
                let r = unsafe { libc::poll(&mut p, 1, 200) };
                idle = if r == 0 { idle + 1 } else { 0 };
                if idle >= 25 { result = Err(msg("The card sent no picture for 5 seconds")); }
                continue;
            }
            Err(e) => { result = Err(e); break; }
            Ok(_) => idle = 0,
        }
        pending -= 1;
        let u = unsafe { &mut *done };
        let n = u.actual as usize;
        match u.status {
            0 => asm.push(&bufs[u.context as usize][..n], n < size, &mut out),
            s if s == -libc::ENODEV || s == -libc::ESHUTDOWN => { result = Err(msg("The card was unplugged")); break; }
            s if s == -libc::EPIPE => { asm.broken(); let _ = ioctl(fd, CLEAR_HALT, &mut (m.endpoint as c_uint)); }
            _ => asm.broken(),
        }
        u.status = 0;
        u.actual = 0;
        match ioctl(fd, SUBMIT, done) {
            Ok(_) => pending += 1,
            Err(e) => result = Err(e),
        }
    }
    // The kernel still points at bufs: reclaim them all before freeing
    for u in urbs.iter_mut() {
        let _ = ioctl(fd, DISCARD, &mut **u);
    }
    for _ in 0..200 {
        if pending == 0 { break; }
        let mut done: *mut Urb = std::ptr::null_mut();
        match ioctl(fd, REAP_NOWAIT, &mut done) {
            Ok(_) => pending -= 1,
            Err(e) if e.raw_os_error() == Some(libc::EAGAIN) => std::thread::sleep(std::time::Duration::from_millis(5)),
            Err(_) => break,
        }
    }
    if pending > 0 {
        std::mem::forget((bufs, urbs));
    }
    let _ = ioctl(fd, CLEAR_HALT, &mut (m.endpoint as c_uint));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Device descriptor, a video interface, then the HID interface with a report descriptor of `len` bytes.
    fn descriptors(id: [u8; 4], len: u8) -> Vec<u8> {
        let mut d = vec![18, 1, 0, 3, 0, 0, 0, 9];
        d.extend(id);
        d.extend([0; 6]);
        d.extend([9, 4, 1, 0, 1, 14, 2, 0, 0]);
        d.extend([9, 4, 4, 0, 1, 3, 0, 0, 0]);
        d.extend([9, 0x21, 0x10, 1, 0, 1, 0x22, len, 0]);
        d
    }

    #[test]
    fn tells_the_chips_apart() {
        let (ms2130, ms2130s, ugreen) = ([0x5F, 0x34, 0x30, 0x21], [0x5F, 0x34, 0x32, 0x21], [0x89, 0x2B, 0x48, 0x53]);
        assert_eq!(Chip::find(&descriptors(ms2130, 23)), Some((Chip::Ms2130, 4)));
        assert_eq!(Chip::find(&descriptors(ms2130, 30)), Some((Chip::Ms2130, 4)));
        assert_eq!(Chip::find(&descriptors(ms2130s, 54)), Some((Chip::Ms2130s, 4)));
        assert_eq!(Chip::find(&descriptors(ugreen, 54)), Some((Chip::Ms2130s, 4)));
        // Unknown: send nothing
        assert_eq!(Chip::find(&descriptors(ms2130s, 30)), None);
        assert_eq!(Chip::find(&descriptors(ms2130, 23)[..27]), None);
        assert_eq!(Chip::find(&[]), None);
    }

    /// Any other wValue makes an MS2130S write to its flash.
    #[test]
    fn ms2130s_only_gets_numbered_reports() {
        for op in [READ, WRITE] {
            assert_eq!(Chip::Ms2130s.report(op, 0xF900, 7), (0x0301, vec![1, op, 0xF9, 0x00, 7, 0, 0, 0, 0]));
        }
        assert_eq!(Chip::Ms2130.report(WRITE, 0xF900, 7), (0x03B6, vec![WRITE, 0xF9, 0x00, 7, 0, 0, 0, 0]));
        assert_eq!(Chip::Ms2130.report(READ, 0xF900, 0), (0x03B5, vec![READ, 0xF9, 0x00, 0, 0, 0, 0, 0]));
    }

    #[test]
    fn ghep_khung_theo_fid_va_eof() {
        let mut got = vec![];
        let mut a = Assembler::new(6, 5);
        let mut out = |v| got.push(v);
        a.push(&[2, 0, 1, 2, 3, 4], false, &mut out); // 6 bytes = end of payload
        a.push(&[2, 2, 5], true, &mut out); // EOF
        a.push(&[2, 1, 9, 9], true, &mut out); // too short: dropped
        a.push(&[2, 0, 1, 1, 1], true, &mut out); // FID toggles
        a.push(&[2, 0, 1, 1], true, &mut out);
        a.push(&[2, 0x41, 8], true, &mut out); // error flag: drop this frame, keep the previous one
        a.push(&[2, 0], true, &mut out);
        assert_eq!(got, vec![vec![1, 2, 3, 4, 5], vec![1; 5]]);
    }
}
