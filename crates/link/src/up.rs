//! Up link: phone to PC through the EDID RAM. Two 64-byte slots take turns: while one waits for
//! the PC's acknowledgement the other is written. A byte takes 4 ms to write, so every byte counts.
use chacha20poly1305::{ChaCha20Poly1305, aead::AeadInPlace};
use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress};

pub const SLOT: usize = 64;
/// Only the second half of the EDID is used, so Windows still recognises the display.
pub const BASE: u8 = 0x80;
const TAG: usize = 6;
pub const PAY: usize = SLOT - 2 - TAG;

pub fn slot_offset(seq: u32) -> u8 {
    BASE + (seq % 2) as u8 * SLOT as u8
}

fn nonce(seq: u32) -> [u8; 12] {
    let mut b = [0; 12];
    b[..4].copy_from_slice(&seq.to_le_bytes());
    b
}

pub fn seal(k: &ChaCha20Poly1305, seq: u32, data: &[u8]) -> Vec<u8> {
    assert!(!data.is_empty() && data.len() <= PAY);
    let mut p = vec![seq as u8, data.len() as u8];
    let mut body = data.to_vec();
    let tag = k.encrypt_in_place_detached(&nonce(seq).into(), &p, &mut body).unwrap();
    p.extend(body);
    p.extend(&tag[..TAG]);
    p
}

/// None unless this is packet `seq`, intact (reads can land in the middle of a write).
pub fn open(k: &ChaCha20Poly1305, seq: u32, p: &[u8]) -> Option<Vec<u8>> {
    let n = p[1] as usize;
    if p[0] != seq as u8 || n == 0 || n > PAY || p.len() < 2 + n + TAG { return None; }
    // The tag is truncated, so recompute it: encrypting twice with the same keystream restores the ciphertext and tag
    let mut body = p[2..2 + n].to_vec();
    k.encrypt_in_place_detached(&nonce(seq).into(), b"", &mut body).ok()?;
    let plain = body.clone();
    let tag = k.encrypt_in_place_detached(&nonce(seq).into(), &p[..2], &mut body).ok()?;
    (tag[..TAG] == p[2 + n..2 + n + TAG]).then_some(plain)
}

/// Common patterns preloaded into the compressor so even the first bytes compress well.
const DICT: &str = concat!(
    r#"{"type":"error","error":{"type":"overloaded_error","message":"rate_limit_error authentication_error invalid_request_error"},"request_id":"req_"}"#,
    "content-type: application/json\ncontent-type: text/event-stream; charset=utf-8\nrequest-id: req_\n",
    r#"event: message_start
data: {"type":"message_start","message":{"model":"claude-","id":"msg_","type":"message","role":"assistant","content":[],"stop_reason":null,"stop_sequence":null,"stop_details":null,"usage":{"input_tokens":1,"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"cache_creation":{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":0},"output_tokens":1,"service_tier":"standard","inference_geo":"not_available"}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"
event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"
event: content_block_start
data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_","name":"Bash","input":{}}}

event: content_block_delta
data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"command\": \"file_path\": \"description\": \"
event: content_block_stop
data: {"type":"content_block_stop","index":1}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null,"stop_details":null},"usage":{"input_tokens":1,"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":1},"context_management":{"applied_edits":[]}}

event: message_stop
data: {"type":"message_stop"}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":""#);
const SYNC: [u8; 4] = [0, 0, 0xFF, 0xFF];

/// One compression stream for the whole session, flushed after every call.
pub struct Squeeze(Compress);
pub struct Expand(Decompress);

impl Squeeze {
    pub fn new() -> Squeeze {
        let mut s = Squeeze(Compress::new(Compression::best(), false));
        s.push(DICT.as_bytes());
        s
    }

    pub fn push(&mut self, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() + 64);
        let start = self.0.total_in();
        loop {
            out.reserve(4096);
            let used = (self.0.total_in() - start) as usize;
            self.0.compress_vec(&data[used..], &mut out, FlushCompress::Sync).unwrap();
            if (self.0.total_in() - start) as usize == data.len() && out.len() < out.capacity() { break; }
        }
        assert!(out.ends_with(&SYNC));
        out.truncate(out.len() - 4);
        out
    }
}

impl Expand {
    pub fn new() -> Expand {
        let mut e = Expand(Decompress::new(false));
        let primer = Squeeze(Compress::new(Compression::best(), false)).push(DICT.as_bytes());
        e.push(&[primer, SYNC.to_vec()].concat()).unwrap();
        e
    }

    fn push(&mut self, data: &[u8]) -> Option<Vec<u8>> {
        let (mut out, start) = (Vec::new(), self.0.total_in());
        loop {
            out.reserve(8192);
            let used = (self.0.total_in() - start) as usize;
            let before = (used, out.len());
            self.0.decompress_vec(&data[used..], &mut out, FlushDecompress::Sync).ok()?;
            let used = (self.0.total_in() - start) as usize;
            if used == data.len() && out.len() < out.capacity() { return Some(out); }
            if (used, out.len()) == before { return None; } // no progress: corrupt data
        }
    }

    /// Decompresses one whole batch (its 4 trailing bytes were dropped before sending).
    pub fn batch(&mut self, data: &[u8]) -> Option<Vec<u8>> {
        self.push(&[data, &SYNC].concat())
    }
}

impl Default for Squeeze { fn default() -> Self { Self::new() } }
impl Default for Expand { fn default() -> Self { Self::new() } }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_cipher;

    #[test]
    fn goi_nguyen_ven_moi_mo_duoc() {
        let k = session_cipher(&[1; 32], 5, 1);
        for n in [1, 7, PAY] {
            let d: Vec<u8> = (0..n as u8).collect();
            let mut p = seal(&k, 300, &d);
            assert!(p.len() <= SLOT);
            p.resize(SLOT, 0xEE);
            assert_eq!(open(&k, 300, &p), Some(d));
            assert_eq!(open(&k, 300 + 256, &p), None); // same sequence byte, different packet
            p[2] ^= 1;
            assert_eq!(open(&k, 300, &p), None);
        }
        assert_eq!(open(&k, 1, &[0xFF; SLOT]), None);
    }

    #[test]
    fn nen_lien_tuc_nhieu_dot() {
        let (mut s, mut e) = (Squeeze::new(), Expand::new());
        let ev = "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Xin chào\"}}\n\n";
        let first = s.push(ev.as_bytes());
        assert!(first.len() < 40, "first batch is {} bytes", first.len());
        assert_eq!(e.batch(&first).unwrap(), ev.as_bytes());
        let big: Vec<u8> = (0..200_000u32).map(|i| (i.wrapping_mul(2654435761) >> 20) as u8).collect();
        for d in [&big[..], b"", b"x", &big[..5000], &ev.repeat(3000).into_bytes(), &big[..70_000]] {
            assert_eq!(e.batch(&s.push(d)).unwrap(), d);
        }
    }
}
