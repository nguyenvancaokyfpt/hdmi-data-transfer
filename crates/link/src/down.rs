//! Down link: PC to phone, carried by video frames.
use chacha20poly1305::{ChaCha20Poly1305, aead::Aead};
use hdmi_data_core::{fec, frame::FRAME};

const BLK: usize = 2048;
const PAY: usize = BLK - 8;
const PER_FRAME: u64 = (FRAME / BLK - 1) as u64;
const KMAX: usize = 10_000;
const MAX_BLOB: usize = 64 << 20;
pub const CANCELS: usize = 8;

/// State the PC attaches to every frame.
#[derive(Clone, PartialEq, Debug)]
pub struct Control {
    pub session: u64,
    /// Latest up-link packet received without gaps.
    pub ack: u32,
    /// Request being sent (0 = none) and its length once encrypted.
    pub tx: u32,
    pub size: u32,
    /// The PC is leaving Claude mode: the phone restores the original EDID.
    pub bye: bool,
    /// Pairing session, no shared key yet.
    pub pairing: bool,
    /// Counts up; the phone answers with Status.
    pub ping: u32,
    /// While pairing: the PC's commitment, then its opening (all zeros until revealed).
    pub commit: [u8; 32],
    pub reveal: [u8; 64],
    /// Requests that Claude Code has given up on.
    pub cancelled: [u32; CANCELS],
}

impl Default for Control {
    fn default() -> Self {
        Control { session: 0, ack: 0, tx: 0, size: 0, bye: false, pairing: false, ping: 0, commit: [0; 32], reveal: [0; 64], cancelled: [0; CANCELS] }
    }
}

const PAIR_AT: usize = 128;

fn crc(salt: u32, b: &[u8]) -> u32 {
    let mut h = crc32fast::Hasher::new_with_initial(salt);
    h.update(&b[..4]);
    h.update(&b[8..]);
    h.finalize()
}

fn salt(c: &Control) -> u32 {
    crc32fast::hash(&[&c.session.to_le_bytes()[..], &c.tx.to_le_bytes()].concat())
}

fn nonce(n: u32) -> [u8; 12] {
    let mut b = [0; 12];
    b[..4].copy_from_slice(&n.to_le_bytes());
    b
}

/// An encrypted request, ready to send.
pub struct Blob {
    pub id: u32,
    size: u32,
    enc: fec::Enc,
    next: u64,
}

impl Blob {
    pub fn new(cipher: &ChaCha20Poly1305, id: u32, data: &[u8]) -> Option<Blob> {
        let ct = cipher.encrypt(&nonce(id).into(), data).ok()?;
        (ct.len() <= MAX_BLOB).then_some(())?;
        Some(Blob { id, size: ct.len() as u32, enc: fec::Enc::open(&ct, PAY, KMAX)?, next: 0 })
    }
}

pub fn build(mut c: Control, blob: Option<&mut Blob>) -> Vec<u8> {
    let mut raw = vec![0u8; FRAME];
    let (head, rest) = raw.split_at_mut(BLK);
    if let Some(b) = blob {
        (c.tx, c.size) = (b.id, b.size);
        let s = salt(&c);
        let mut p = [0u8; PAY + 4];
        for out in rest.chunks_exact_mut(BLK) {
            b.enc.packet(b.next, &mut p);
            b.next += 1;
            out[..4].copy_from_slice(&p[..4]);
            out[8..].copy_from_slice(&p[4..]);
            let sum = crc(s, out);
            out[4..8].copy_from_slice(&sum.to_le_bytes());
        }
        debug_assert_eq!(b.next % PER_FRAME, 0);
    }
    head[..4].copy_from_slice(b"HDN1");
    let mut w = head[8..].chunks_exact_mut(4);
    let words = [c.session as u32, (c.session >> 32) as u32, c.ack, c.tx, c.size, c.bye as u32 | (c.pairing as u32) << 1, c.ping];
    for v in words.into_iter().chain(c.cancelled) {
        w.next().unwrap().copy_from_slice(&v.to_le_bytes());
    }
    head[PAIR_AT..PAIR_AT + 32].copy_from_slice(&c.commit);
    head[PAIR_AT + 32..PAIR_AT + 96].copy_from_slice(&c.reveal);
    let sum = crc(0, head);
    head[4..8].copy_from_slice(&sum.to_le_bytes());
    raw
}

/// Phone side: reads the control block and collects requests.
#[derive(Default)]
pub struct Receiver {
    current: Option<(u64, u32, fec::Dec, usize)>,
    done: (u64, u32),
}

impl Receiver {
    pub fn control(raw: &[u8]) -> Option<Control> {
        let h = raw.get(..BLK)?;
        let w = |i: usize| u32::from_le_bytes(h[i * 4..i * 4 + 4].try_into().unwrap());
        if &h[..4] != b"HDN1" || crc(0, h) != w(1) { return None; }
        Some(Control { session: w(2) as u64 | (w(3) as u64) << 32, ack: w(4), tx: w(5), size: w(6), bye: w(7) & 1 != 0, pairing: w(7) & 2 != 0,
            ping: w(8), commit: h[PAIR_AT..PAIR_AT + 32].try_into().unwrap(), reveal: h[PAIR_AT + 32..PAIR_AT + 96].try_into().unwrap(),
            cancelled: std::array::from_fn(|i| w(9 + i)) })
    }

    /// Returns a request once it is complete. `cipher` is this session's down-link key.
    pub fn feed(&mut self, c: &Control, raw: &[u8], cipher: &ChaCha20Poly1305) -> Option<(u32, Vec<u8>)> {
        if c.tx == 0 || self.done == (c.session, c.tx) || c.size as usize > MAX_BLOB { return None; }
        if self.current.as_ref().is_none_or(|x| (x.0, x.1) != (c.session, c.tx)) {
            self.current = Some((c.session, c.tx, fec::Dec::open(c.size as usize, PAY, KMAX)?, c.size as usize));
        }
        let dec = &mut self.current.as_mut()?.2;
        let s = salt(c);
        let mut ready = false;
        for b in raw[BLK..].chunks_exact(BLK) {
            if crc(s, b) == u32::from_le_bytes(b[4..8].try_into().unwrap()) {
                ready = dec.push(b[..4].try_into().unwrap(), &b[8..]);
                if ready { break; }
            }
        }
        if !ready { return None; }
        let ct = dec.finish()?;
        self.current = None;
        let plain = cipher.decrypt(&nonce(c.tx).into(), &ct[..]).ok()?;
        self.done = (c.session, c.tx);
        Some((c.tx, plain))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_cipher;

    #[test]
    fn yeu_cau_di_tron_duong() {
        let k = session_cipher(&[7; 32], 99, 0);
        let mut r = Receiver::default();
        for (id, n) in [(1u32, 0usize), (2, 10), (3, 2_500_000)] {
            let data: Vec<u8> = (0..n).map(|i| (i * 31 / 7) as u8).collect();
            let mut b = Blob::new(&k, id, &data).unwrap();
            let mut got = None;
            for f in 0..20 {
                let mut raw = build(Control { session: 99, ack: 5, ..Default::default() }, Some(&mut b));
                raw[FRAME / 2..FRAME / 2 + 5000].fill(3); // corrupt a stretch of the frame
                if f == 1 { continue; } // drop a frame
                let c = Receiver::control(&raw).unwrap();
                assert_eq!((c.ack, c.tx), (5, id));
                got = r.feed(&c, &raw, &k);
                if got.is_some() { break; }
            }
            assert!(got == Some((id, data)));
        }
    }

    #[test]
    fn dieu_khien_giu_du_truong() {
        let c = Control { session: 7 << 40, ack: 3, bye: true, pairing: true, ping: 12, commit: [5; 32], reveal: [6; 64], cancelled: [1, 2, 3, 4, 5, 6, 7, 8], ..Default::default() };
        assert_eq!(Receiver::control(&build(c.clone(), None)), Some(c));
        assert_eq!(Receiver::control(&vec![0; FRAME]), None);
    }

    #[test]
    fn khoa_sai_thi_khong_mo_duoc() {
        let mut b = Blob::new(&session_cipher(&[7; 32], 99, 0), 1, b"bi mat").unwrap();
        let raw = build(Control { session: 99, ..Default::default() }, Some(&mut b));
        assert!(!raw.windows(6).any(|w| w == b"bi mat"));
        let c = Receiver::control(&raw).unwrap();
        assert!(Receiver::default().feed(&c, &raw, &session_cipher(&[8; 32], 99, 0)).is_none());
    }
}
