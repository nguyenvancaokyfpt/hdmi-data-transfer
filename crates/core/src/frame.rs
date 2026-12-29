//! Data frame: a 640×480 image carrying 2 bytes per pixel.
//!
//! In transparent mode the MS2130 card returns the green and red channels of the RGB signal untouched
//! (even byte = G, odd byte = R). A frame is 300 consecutive packets of 2048 bytes: packet id (4), CRC32 (4),
//! data (2040). The first packet describes the file, the others are fountain code.
use crate::fec;
use sha2::{Digest, Sha256};

pub const W: usize = 640;
pub const H: usize = 480;
/// Raw bytes in a frame.
pub const FRAME: usize = W * H * 2;
/// Data bytes in a packet.
pub const PAY: usize = BLK - 8;
/// The receiver keeps the whole file in RAM, hence the 1 GB limit.
pub const MAX_SIZE: u64 = 1 << 30;
const BLK: usize = 2048;
const SLOTS: usize = FRAME / BLK;
/// Data packets per frame, not counting the info packet.
pub const PER_FRAME: usize = SLOTS - 1;
const META: u32 = u32::MAX;
const MAGIC: &[u8; 4] = b"HDR3";
/// Most source packets in one fountain code block.
const KMAX: usize = 10_000;
/// The 0..255 ramp in the first packet lets the receiver notice a graphics card that alters colours.
const RAMP: std::ops::Range<usize> = 1024..1280;

#[derive(Clone, PartialEq, Debug)]
pub struct Meta {
    pub size: u64,
    pub sha: [u8; 32],
    pub kmax: u32,
    pub name: String,
}

pub struct Frame {
    pub seq: u32,
    pub meta: Meta,
    /// Intact packets, each a 4-byte id + PAY data bytes.
    pub packets: Vec<u8>,
    pub bad: usize,
}

#[derive(Debug, PartialEq)]
pub enum Reject {
    /// Not a data frame, for example the desktop.
    NotData,
    /// A data frame whose colour values were altered on the way.
    ColorsAltered,
}

fn crc(salt: u32, id: &[u8], data: &[u8]) -> u32 {
    let mut h = crc32fast::Hasher::new_with_initial(salt);
    h.update(id);
    h.update(data);
    h.finalize()
}

fn u32le(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}

/// Reads the packets from a raw frame delivered by the card.
pub fn read(raw: &[u8]) -> Result<Frame, Reject> {
    if raw.len() != FRAME {
        return Err(Reject::NotData);
    }
    let b = &raw[..BLK];
    if u32le(b) != META || &b[8..12] != MAGIC || crc(0, &b[..4], &b[8..]) != u32le(&b[4..]) {
        return Err(if altered(&b[RAMP]) { Reject::ColorsAltered } else { Reject::NotData });
    }
    let meta = Meta {
        size: u64::from_le_bytes(b[16..24].try_into().unwrap()),
        sha: b[24..56].try_into().unwrap(),
        kmax: u32le(&b[56..]),
        name: String::from_utf8_lossy(&b[61..61 + b[60] as usize]).into_owned(),
    };
    let salt = crc32fast::hash(&meta.sha);
    let (mut packets, mut bad) = (Vec::with_capacity(PER_FRAME * (PAY + 4)), 0);
    for b in raw[BLK..].chunks_exact(BLK) {
        if crc(salt, &b[..4], &b[8..]) == u32le(&b[4..]) {
            packets.extend_from_slice(&b[..4]);
            packets.extend_from_slice(&b[8..]);
        } else {
            bad += 1;
        }
    }
    Ok(Frame { seq: u32le(&b[12..]), meta, packets, bad })
}

/// The 0..255 ramp still rises on both channels but no longer has the exact values.
fn altered(ramp: &[u8]) -> bool {
    let rises = |k: usize| {
        let v: Vec<u8> = ramp.iter().skip(k).step_by(2).copied().collect();
        v.windows(2).all(|w| w[0] <= w[1]) && v[v.len() - 1] > v[0].saturating_add(100)
    };
    rises(0) && rises(1) && ramp.iter().enumerate().any(|(i, &v)| v != i as u8)
}

/// Turns a file into frames.
pub struct Encoder {
    fec: fec::Enc,
    /// File info shared by every frame, starting after the sequence number.
    info: Vec<u8>,
    salt: u32,
    size: usize,
}

fn put(out: &mut [u8], id: [u8; 4], salt: u32) {
    out[..4].copy_from_slice(&id);
    let sum = crc(salt, &id, &out[8..]);
    out[4..8].copy_from_slice(&sum.to_le_bytes());
}

impl Encoder {
    pub fn new(name: &str, data: &[u8]) -> Option<Encoder> {
        let sha: [u8; 32] = Sha256::digest(data).into();
        let mut end = name.len().min(200);
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        let mut info = (data.len() as u64).to_le_bytes().to_vec();
        info.extend(sha);
        info.extend((KMAX as u32).to_le_bytes());
        info.push(end as u8);
        info.extend(&name.as_bytes()[..end]);
        Some(Encoder { fec: fec::Enc::open(data, PAY, KMAX)?, info, salt: crc32fast::hash(&sha), size: data.len() })
    }

    /// Fewest frames the receiver needs to rebuild the file.
    pub fn min_frames(&self) -> u32 {
        self.size.div_ceil(PAY).max(1).div_ceil(PER_FRAME) as u32
    }

    /// Frame number `seq` as raw bytes.
    pub fn frame(&self, seq: u32) -> Vec<u8> {
        let mut raw = vec![0u8; FRAME];
        let (first, rest) = raw.split_at_mut(BLK);
        first[8..12].copy_from_slice(MAGIC);
        first[12..16].copy_from_slice(&seq.to_le_bytes());
        first[16..16 + self.info.len()].copy_from_slice(&self.info);
        for (i, v) in first[RAMP].iter_mut().enumerate() {
            *v = i as u8;
        }
        put(first, META.to_le_bytes(), 0);
        let mut packet = [0u8; PAY + 4];
        for (j, out) in rest.chunks_exact_mut(BLK).enumerate() {
            self.fec.packet(seq as u64 * PER_FRAME as u64 + j as u64, &mut packet);
            out[8..].copy_from_slice(&packet[4..]);
            put(out, packet[..4].try_into().unwrap(), self.salt);
        }
        raw
    }
}

/// Converts a raw frame to RGB pixels for display.
pub fn to_rgb(raw: &[u8]) -> Vec<u8> {
    raw.chunks_exact(2).flat_map(|p| [p[1], p[0], 0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;

    #[test]
    fn doc_lai_duoc_file() {
        for size in [0usize, 1, 5000, 700_001, 3_000_000] {
            let data: Vec<u8> = (0..size).map(|i| (i * i / 7) as u8).collect();
            let e = Encoder::new("thử nghiệm.bin", &data).unwrap();
            let mut s = Session::new();
            let from = 1000; // start midway, repair packets only
            for q in from..from + e.min_frames() + 3 {
                let f = read(&e.frame(q)).expect("read frame");
                assert_eq!((f.seq, f.bad), (q, 0));
                s.feed(f);
                if s.finished() { break; }
            }
            assert!(s.data.as_ref() == Some(&data), "size {size}");
            assert_eq!(s.meta.unwrap().name, "thử nghiệm.bin");
        }
    }

    #[test]
    fn ten_dai_cat_dung_ky_tu() {
        let e = Encoder::new(&"ế".repeat(150), b"x").unwrap();
        let f = read(&e.frame(0)).unwrap();
        assert!(f.meta.name.chars().all(|c| c == 'ế') && f.meta.name.len() <= 200);
    }

    #[test]
    fn che_mot_goc_van_du_file() {
        let data: Vec<u8> = (0..5_000_000).map(|i| (i / 3) as u8).collect();
        let e = Encoder::new("a", &data).unwrap();
        let mut s = Session::new();
        for q in 0..30 {
            let mut raw = e.frame(q);
            for row in 70..130 {
                raw[(row * W + 500) * 2..(row + 1) * W * 2].fill(30);
            }
            let f = read(&raw).unwrap();
            assert!(f.bad > 0);
            s.feed(f);
            if s.finished() { break; }
        }
        assert!(s.data.as_ref() == Some(&data));
    }

    #[test]
    fn phan_biet_anh_thuong_va_mau_bi_doi() {
        assert_eq!(read(&vec![0; FRAME]).err(), Some(Reject::NotData));
        assert_eq!(read(&[200; 10]).err(), Some(Reject::NotData));
        let raw = Encoder::new("a", b"x").unwrap().frame(0);
        let limited: Vec<u8> = raw.iter().map(|&v| 16 + (v as u32 * 219 / 255) as u8).collect();
        assert_eq!(read(&limited).err(), Some(Reject::ColorsAltered));
    }

    #[test]
    fn khong_ghi_de_file_chua_luu() {
        let (a, b) = (Encoder::new("a", b"mot").unwrap(), Encoder::new("b", b"hai").unwrap());
        let mut s = Session::new();
        s.feed(read(&a.frame(0)).unwrap());
        s.feed(read(&b.frame(0)).unwrap());
        assert_eq!(s.data.take().unwrap(), b"mot");
        s.feed(read(&b.frame(1)).unwrap());
        assert_eq!(s.data.unwrap(), b"hai");
    }
}
