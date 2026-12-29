//! Multiplexes replies into one up-link stream and merges small SSE events.
use serde_json::{Value, json};
use std::collections::VecDeque;

#[derive(Clone, PartialEq, Debug)]
pub enum Msg {
    /// The phone has the whole request.
    Got,
    /// Status code and the headers worth keeping, one "name: value" per line.
    Head(u16, String),
    Body(Vec<u8>),
    End,
    Fail(String),
    /// Answer to a ping, with the network in use (empty = not allowed or offline).
    Status(u32, String),
    /// Pairing: the phone's public key.
    PairKey([u8; 32]),
    /// The user confirmed on the phone that the codes match.
    PairOk,
}

fn varint(out: &mut Vec<u8>, mut n: usize) {
    while n > 127 { out.push(n as u8 | 128); n >>= 7; }
    out.push(n as u8);
}

fn read_varint(b: &[u8], at: &mut usize) -> Option<usize> {
    let (mut n, mut s) = (0, 0);
    loop {
        let v = *b.get(*at)?;
        *at += 1;
        n |= ((v & 127) as usize) << s;
        if v < 128 { return Some(n); }
        s += 7;
        if s > 28 { return None; }
    }
}

pub fn encode(id: u32, m: &Msg, out: &mut Vec<u8>) {
    let (t, d) = match m {
        Msg::Got => (0, vec![]),
        Msg::Head(s, h) => (1, [&s.to_le_bytes()[..], h.as_bytes()].concat()),
        Msg::Body(b) => (2, b.clone()),
        Msg::End => (3, vec![]),
        Msg::Fail(e) => (4, e.as_bytes().to_vec()),
        Msg::Status(p, n) => (5, [&p.to_le_bytes()[..], n.as_bytes()].concat()),
        Msg::PairKey(k) => (6, k.to_vec()),
        Msg::PairOk => (7, vec![]),
    };
    out.push(t);
    varint(out, id as usize);
    varint(out, d.len());
    out.extend(d);
}

pub fn decode_all(mut b: &[u8]) -> Vec<(u32, Msg)> {
    let mut v = vec![];
    while !b.is_empty() {
        let mut at = 1;
        let (Some(id), Some(n)) = (read_varint(b, &mut at), read_varint(b, &mut at)) else { break };
        let Some(d) = b.get(at..at + n) else { break };
        let text = |d: &[u8]| String::from_utf8_lossy(d).into_owned();
        v.push((id as u32, match b[0] {
            0 => Msg::Got,
            1 if n >= 2 => Msg::Head(u16::from_le_bytes([d[0], d[1]]), text(&d[2..])),
            2 => Msg::Body(d.to_vec()),
            3 => Msg::End,
            5 if n >= 4 => Msg::Status(u32::from_le_bytes(d[..4].try_into().unwrap()), text(&d[4..])),
            6 if n == 32 => Msg::PairKey(d.try_into().unwrap()),
            7 => Msg::PairOk,
            _ => Msg::Fail(text(d)),
        }));
        b = &b[at + n..];
    }
    v
}

/// The text inside a delta event: (index, type, field name, text).
fn delta(ev: &[u8]) -> Option<(u64, String, &'static str, String)> {
    let s = std::str::from_utf8(ev).ok()?.strip_prefix("event: content_block_delta\ndata: ")?;
    let v: Value = serde_json::from_str(s.trim_end()).ok()?;
    let d = v.get("delta")?.as_object()?;
    let kind = d.get("type")?.as_str()?;
    let field = match kind { "text_delta" => "text", "input_json_delta" => "partial_json", "thinking_delta" => "thinking", _ => return None };
    // Leave events with unknown fields untouched so nothing gets lost
    if v.as_object()?.len() != 3 || d.len() != 2 { return None; }
    Some((v.get("index")?.as_u64()?, kind.to_string(), field, d.get(field)?.as_str()?.to_string()))
}

/// Up-link queue. The link is slower than the API, so waiting deltas are merged into one.
#[derive(Default)]
pub struct Queue(VecDeque<(u32, Msg)>);

impl Queue {
    pub fn push(&mut self, id: u32, m: Msg) {
        if let Msg::Body(b) = &m {
            if b.starts_with(b"event: ping\n") { return; }
            if let (Some((last, Msg::Body(a))), Some((i, kind, field, text))) = (self.0.back_mut(), delta(b)) {
                if *last == id && let Some((i0, kind0, _, text0)) = delta(a) && (i0, &kind0) == (i, &kind) {
                    let v = json!({"type": "content_block_delta", "index": i, "delta": {"type": kind, field: text0 + &text}});
                    *a = format!("event: content_block_delta\ndata: {v}\n\n").into_bytes();
                    return;
                }
            }
        }
        self.0.push_back((id, m));
    }

    /// Short messages that belong to no request go first.
    pub fn push_front(&mut self, m: Msg) {
        self.0.push_front((0, m));
    }

    pub fn drop_request(&mut self, id: u32) {
        self.0.retain(|m| m.0 != id);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Takes the waiting messages, up to about `limit` bytes.
    pub fn take(&mut self, limit: usize) -> Vec<u8> {
        let mut out = vec![];
        while out.len() < limit && let Some((id, m)) = self.0.pop_front() {
            encode(id, &m, &mut out);
        }
        out
    }
}

/// Splits an SSE stream into whole events.
#[derive(Default)]
pub struct Events(Vec<u8>);

impl Events {
    pub fn push(&mut self, d: &[u8]) -> Vec<Vec<u8>> {
        self.0.extend(d);
        let mut v = vec![];
        while let Some(i) = self.0.windows(2).position(|w| w == b"\n\n") {
            v.push(self.0.drain(..i + 2).collect());
        }
        v
    }
    pub fn rest(self) -> Vec<u8> { self.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(i: u32, t: &str) -> Vec<u8> {
        format!("event: content_block_delta\ndata: {}\n\n", json!({"type":"content_block_delta","index":i,"delta":{"type":"text_delta","text":t}})).into_bytes()
    }

    #[test]
    fn gop_delta_ma_khong_mat_chu() {
        let mut q = Queue::default();
        q.push(1, Msg::Head(200, "content-type: text/event-stream".into()));
        let mut e = Events::default();
        let all = [ev(0, "Xin "), b"event: ping\ndata: {\"type\": \"ping\"}\n\n".to_vec(), ev(0, "chào \"bạn\"\n"), ev(1, "other block")].concat();
        for c in all.chunks(7) {
            for x in e.push(c) { q.push(1, Msg::Body(x)); }
        }
        q.push(1, Msg::End);
        assert!(e.rest().is_empty());
        let got = decode_all(&q.take(usize::MAX));
        assert_eq!(got, vec![(1, Msg::Head(200, "content-type: text/event-stream".into())), (1, Msg::Body(ev(0, "Xin chào \"bạn\"\n"))), (1, Msg::Body(ev(1, "other block"))), (1, Msg::End)]);
    }

    #[test]
    fn khong_gop_giua_hai_yeu_cau() {
        let mut q = Queue::default();
        q.push(1, Msg::Body(ev(0, "a")));
        q.push(2, Msg::Body(ev(0, "b")));
        q.push(300, Msg::Fail("broken".into()));
        assert_eq!(decode_all(&q.take(usize::MAX)).len(), 3);
        for m in [Msg::Status(9, "4G".into()), Msg::PairKey([3; 32]), Msg::PairOk] {
            q.push_front(m.clone());
            assert_eq!(decode_all(&q.take(1)), vec![(0, m)]);
        }
        q.push(1, Msg::Got);
        q.push(2, Msg::End);
        q.drop_request(1);
        assert_eq!(decode_all(&q.take(9999)), vec![(2, Msg::End)]);
    }
}
