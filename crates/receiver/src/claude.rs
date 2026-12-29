//! Claude Code over HDMI: requests arrive as video, go to the API over the phone's network, and replies return through the EDID.
//!
//! Shares the card connection with the file receiver. No root needed: everything uses the fd Android hands out.
use crate::uvc;
use hdmi_data_link::{Cipher, down::Receiver, mux::{Events, Msg, Queue}, pair::{Answer, Paired}, session_cipher, up};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const API: &str = "https://api.anthropic.com";
const EDID: u16 = 0xF900;
/// With no control frame for this long, the PC is considered gone.
const LOST: Duration = Duration::from_secs(15);
/// Headers worth sending back; the rest are dropped to save bandwidth.
const KEEP: [&str; 4] = ["content-type", "request-id", "retry-after", "x-should-retry"];

#[derive(Default)]
struct State {
    session: u64,
    /// The session that just ended, so late frames cannot revive it.
    previous: u64,
    pairing: bool,
    seen: Option<Instant>,
    ack: u32,
    ping: u32,
    queue: Queue,
    cancelled: HashSet<u32>,
    active: HashSet<u32>,
    down: Receiver,
    answer: Option<Answer>,
    paired: Option<Paired>,
    /// The user has confirmed the code in this session.
    confirmed: bool,
}

pub struct Claude {
    fd: i32,
    dir: PathBuf,
    key: Mutex<Option<[u8; 32]>>,
    state: Mutex<State>,
    wake: Condvar,
    /// Name of the network Claude may use; None = no Internet access for Claude.
    network: Mutex<Option<String>>,
    agent: Mutex<ureq::Agent>,
    error: Mutex<String>,
    total: AtomicU64,
    sent: AtomicU64,
    received: AtomicU64,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().http_status_as_error(false).max_redirects(0).timeout_connect(Some(Duration::from_secs(15))).build().into()
}

impl Claude {
    pub fn new(fd: i32, dir: PathBuf) -> Claude {
        let key = std::fs::read(dir.join("claude.key")).ok().and_then(|k| k.try_into().ok());
        Claude { fd, dir, key: Mutex::new(key), state: Default::default(), wake: Condvar::new(), network: Mutex::new(None), agent: Mutex::new(agent()),
            error: Default::default(), total: AtomicU64::new(0), sent: AtomicU64::new(0), received: AtomicU64::new(0) }
    }

    pub fn set_network(&self, name: Option<String>) {
        let mut n = self.network.lock().unwrap();
        if *n != name {
            *n = name;
            *self.agent.lock().unwrap() = agent(); // old connections may still be bound to the previous network
        }
    }

    /// The user's answer to "do the codes match?".
    pub fn confirm(&self, same: bool) {
        let mut s = self.state.lock().unwrap();
        if let Some(p) = s.paired.clone() && same {
            if let Err(e) = std::fs::write(self.dir.join("claude.key"), p.key) {
                *self.error.lock().unwrap() = format!("Could not save the pairing key: {e}");
                return;
            }
            *self.key.lock().unwrap() = Some(p.key);
            s.confirmed = true;
            s.queue.push_front(Msg::PairOk);
            self.wake.notify_all();
        } else {
            (s.paired, s.answer) = (None, None);
        }
    }

    pub fn forget(&self) {
        let _ = std::fs::remove_file(self.dir.join("claude.key"));
        *self.key.lock().unwrap() = None;
        let mut s = self.state.lock().unwrap();
        s.previous = s.session;
        s.session = 0;
    }

    /// Status lines for the user interface.
    pub fn status(&self) -> String {
        let s = self.state.lock().unwrap();
        let live = s.session != 0 && s.seen.is_some_and(|t| t.elapsed() < Duration::from_secs(3));
        let link = if !live { "off" } else if s.pairing { "pairing" } else { "on" };
        let code = s.paired.as_ref().filter(|_| s.pairing && !s.confirmed).map_or("", |p| &p.code);
        format!("c_link={link}\nc_paired={}\nc_code={code}\nc_confirmed={}\nc_active={}\nc_total={}\nc_sent={}\nc_received={}\nc_error={}",
            self.key.lock().unwrap().is_some(), s.confirmed, s.active.len(), self.total.load(Relaxed), self.sent.load(Relaxed), self.received.load(Relaxed),
            self.error.lock().unwrap().replace('\n', " "))
    }

    /// Handles a control frame. Returns false if the frame is not Claude's.
    pub fn frame(self: &Arc<Self>, raw: &[u8]) -> bool {
        let Some(c) = Receiver::control(raw) else { return false };
        let mut s = self.state.lock().unwrap();
        if c.session != s.session {
            // An unknown session with acknowledgements means this side just restarted: stay silent so the PC opens a new one
            if c.bye || c.ack != 0 || c.session == s.previous || (!c.pairing && self.key.lock().unwrap().is_none()) { return true; }
            *s = State { session: c.session, previous: s.session, pairing: c.pairing, ..Default::default() };
            self.error.lock().unwrap().clear();
        }
        s.seen = Some(Instant::now());
        if c.bye {
            s.previous = s.session;
            s.session = 0;
        }
        if c.ack > s.ack { s.ack = c.ack; }
        if c.ping > s.ping {
            s.ping = c.ping;
            let net = self.network.lock().unwrap().clone().unwrap_or_default();
            s.queue.push_front(Msg::Status(c.ping, net));
        }
        for &id in c.cancelled.iter().filter(|&&id| id != 0) {
            if s.cancelled.insert(id) {
                s.queue.drop_request(id);
                s.active.remove(&id);
            }
        }
        if c.pairing {
            if s.answer.as_ref().is_none_or(|a| *a.commit() != c.commit) {
                let a = Answer::new(c.commit);
                s.queue.push_front(Msg::PairKey(a.public));
                (s.answer, s.paired) = (Some(a), None);
            }
            if s.paired.is_none() && c.reveal != [0; 64] {
                s.paired = s.answer.as_ref().and_then(|a| a.finish(&c.reveal));
            }
        } else if let Some(k) = *self.key.lock().unwrap() && let Some((id, req)) = s.down.feed(&c, raw, &session_cipher(&k, c.session, 0)) {
            s.queue.push(id, Msg::Got);
            s.active.insert(id);
            self.total.fetch_add(1, Relaxed);
            let (me, session) = (self.clone(), c.session);
            std::thread::spawn(move || {
                if let Err(e) = me.call(session, id, &req) {
                    *me.error.lock().unwrap() = e.clone();
                    me.push(session, id, Msg::Fail(e));
                }
                me.state.lock().unwrap().active.remove(&id);
            });
        }
        drop(s);
        self.wake.notify_all();
        true
    }

    /// Returns false if the request was cancelled or the session changed.
    fn push(&self, session: u64, id: u32, m: Msg) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.session != session || s.cancelled.contains(&id) { return false; }
        s.queue.push(id, m);
        self.wake.notify_all();
        true
    }

    fn call(&self, session: u64, id: u32, req: &[u8]) -> Result<(), String> {
        if self.network.lock().unwrap().is_none() { return Err("The phone does not allow Claude to use its network, or the chosen network is unavailable".into()); }
        let n = u32::from_le_bytes(req.get(..4).ok_or("malformed request")?.try_into().unwrap()) as usize;
        let head = std::str::from_utf8(req.get(4..4 + n).ok_or("malformed request")?).map_err(|e| e.to_string())?;
        let mut lines = head.lines();
        let (method, path) = lines.next().and_then(|l| l.split_once(' ')).filter(|p| p.1.starts_with('/')).ok_or("malformed request")?;
        let mut b = ureq::http::Request::builder().method(method).uri(format!("{API}{path}"));
        for (k, v) in lines.filter_map(|l| l.split_once(": ")) { b = b.header(k, v); }
        let body = &req[4 + n..];
        let agent = self.agent.lock().unwrap().clone();
        let bad = |e: ureq::http::Error| e.to_string();
        let mut res = if body.is_empty() { agent.run(b.body(()).map_err(bad)?) } else { agent.run(b.body(body).map_err(bad)?) }
            .map_err(|e| format!("Could not reach the Claude server: {e}"))?;
        self.sent.fetch_add(req.len() as u64, Relaxed);
        let h: Vec<String> = res.headers().iter().filter(|(k, _)| KEEP.contains(&k.as_str())).map(|(k, v)| format!("{k}: {}", v.to_str().unwrap_or(""))).collect();
        let sse = res.headers().get("content-type").is_some_and(|v| v.as_bytes().starts_with(b"text/event-stream"));
        if !self.push(session, id, Msg::Head(res.status().as_u16(), h.join("\n"))) { return Ok(()); }
        let mut events = Events::default();
        let mut r = res.body_mut().as_reader();
        let mut buf = [0u8; 8192];
        loop {
            let n = r.read(&mut buf).map_err(|e| format!("Lost the connection to the Claude server: {e}"))?;
            if n == 0 { break; }
            self.received.fetch_add(n as u64, Relaxed);
            let parts = if sse { events.push(&buf[..n]) } else { vec![buf[..n].to_vec()] };
            for p in parts {
                if !self.push(session, id, Msg::Body(p)) { return Ok(()); }
            }
        }
        let rest = events.rest();
        if !rest.is_empty() { self.push(session, id, Msg::Body(rest)); }
        self.push(session, id, Msg::End);
        Ok(())
    }

    /// The only thread that writes the EDID. At most two unacknowledged packets, one per slot.
    pub fn talk(&self, stopped: impl Fn() -> bool) {
        let mut edid = Edid { fd: self.fd, saved: self.dir.join("edid.bin"), original: None, now: HashMap::new() };
        let (mut session, mut seq, mut squeeze) = (0, 1u32, up::Squeeze::new());
        let mut key: Option<Cipher> = None;
        let mut pending: Vec<Vec<u8>> = vec![];
        while !stopped() {
            let packet = {
                let mut s = self.state.lock().unwrap();
                if s.session != 0 && s.seen.is_some_and(|t| t.elapsed() > LOST) {
                    s.previous = s.session;
                    s.session = 0;
                }
                if s.session != session {
                    session = s.session;
                    let psk = if s.pairing { Some([0; 32]) } else { *self.key.lock().unwrap() };
                    key = psk.map(|k| session_cipher(&k, session, 1));
                    (seq, squeeze) = (1, up::Squeeze::new());
                    pending.clear();
                    if session == 0 {
                        s.active.clear();
                        drop(s);
                        edid.restore();
                        continue;
                    }
                }
                if session == 0 || seq > s.ack + 2 || pending.is_empty() && s.queue.is_empty() {
                    drop(self.wake.wait_timeout(s, Duration::from_millis(200)).unwrap());
                    continue;
                }
                if pending.is_empty() {
                    let z = squeeze.push(&s.queue.take(600));
                    let n = z.len().div_ceil(up::PAY - 1);
                    pending = z.chunks(up::PAY - 1).enumerate().map(|(i, c)| [&[(i + 1 == n) as u8][..], c].concat()).collect();
                    pending.reverse();
                }
                pending.pop().unwrap()
            };
            let Some(k) = &key else { continue };
            if let Err(e) = edid.put(up::slot_offset(seq), &up::seal(k, seq, &packet)) {
                *self.error.lock().unwrap() = e;
                let mut s = self.state.lock().unwrap();
                s.previous = s.session;
                s.session = 0;
                continue;
            }
            std::thread::sleep(Duration::from_millis(14)); // give the PC time to read a whole slot
            seq += 1;
        }
        edid.restore();
    }
}

/// The card's EDID RAM. Keeps the original and always puts it back.
struct Edid {
    fd: i32,
    saved: PathBuf,
    original: Option<Vec<u8>>,
    /// Slots changed so far and their current values, to skip bytes that are already right (4 ms each).
    now: HashMap<u8, u8>,
}

pub fn valid_edid(e: &[u8]) -> bool {
    e.len() == 256 && e.starts_with(&[0, 255, 255, 255, 255, 255, 255, 0]) && e.chunks(128).all(|b| b.iter().fold(0u8, |a, v| a.wrapping_add(*v)) == 0)
}

impl Edid {
    fn write(&self, a: u16, v: u8) -> bool { uvc::write_register(self.fd, a, v).is_ok() }

    /// While `f` runs, the RAM belongs to the chip and the PC cannot read it.
    fn edit<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        self.write(0xF062, 0x80);
        let r = f(self);
        self.write(0xF062, 0x00);
        r
    }

    /// Reads the original EDID once, and trusts it only if the checksums are valid.
    fn prepare(&mut self) -> Result<(), String> {
        if self.original.is_some() { return Ok(()); }
        self.write(0xF063, 0x08); // let the PC access it over I2C
        let fd = self.fd;
        let e: Vec<u8> = self.edit(|_| (0..256).map(|i| uvc::read_register(fd, EDID + i).unwrap_or(0)).collect());
        let e = if valid_edid(&e) {
            let _ = std::fs::write(&self.saved, &e);
            e
        } else {
            // The previous run was interrupted: use the saved copy and restore it right away
            let old = std::fs::read(&self.saved).ok().filter(|o| valid_edid(o)).ok_or("The card's EDID is damaged. Unplug the card and plug it back in.")?;
            for i in 128..=255u8 {
                if e[i as usize] != old[i as usize] { self.now.insert(i, e[i as usize]); }
            }
            old
        };
        self.original = Some(e);
        Ok(())
    }

    fn put(&mut self, at: u8, data: &[u8]) -> Result<(), String> {
        self.prepare()?;
        self.edit(|s| {
            for (i, &v) in data.iter().enumerate() {
                let a = at + i as u8;
                if s.now.get(&a).copied().unwrap_or(s.original.as_ref().unwrap()[a as usize]) == v { continue; }
                if !s.write(EDID + a as u16, v) { return Err("Could not write to the card".to_string()); }
                s.now.insert(a, v);
            }
            Ok(())
        })
    }

    fn restore(&mut self) {
        let Some(o) = self.original.clone() else { return };
        if self.now.is_empty() { return; }
        self.edit(|s| {
            let now = std::mem::take(&mut s.now);
            for (a, v) in now {
                let good = o[a as usize];
                if v != good && !s.write(EDID + a as u16, good) { break; } // card unplugged: it loads its original EDID when plugged back in
            }
        });
    }
}
