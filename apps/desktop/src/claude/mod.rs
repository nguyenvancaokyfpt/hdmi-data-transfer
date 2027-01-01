//! Lets Claude Code use the phone's network over the HDMI cable.
//!
//! Claude Code talks to a local HTTP port (`http`). Requests are encrypted and sent as video frames,
//! replies are read from the card's EDID over DDC (`ddc`).
pub mod ddc;
mod http;
pub mod view;

use crate::display::find_card;
use hdmi_data_link::{down::{Blob, CANCELS, Control}, limits::Limits, mux::{Msg, decode_all}, pair::{Offer, Paired, random}, session_cipher, up};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, mpsc::Sender};
use std::time::{Duration, Instant};

const PING: Duration = Duration::from_secs(3);
/// With nothing heard from the phone for this long, a new session starts.
const LOST: Duration = Duration::from_secs(12);
const HISTORY: usize = 50;

#[derive(Clone, PartialEq, Debug)]
pub enum Phase {
    /// Waiting for the phone to speak up.
    Connecting,
    /// The phone's network; empty if the phone has not allowed it or is offline.
    Connected(String),
    /// The 6-digit code once keys are exchanged, and whether the user confirmed it on the PC.
    Pairing(Option<(String, bool)>),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Step { Sending, Waiting, Receiving, Done, Failed(String), Cancelled }

#[derive(Clone)]
pub struct Request {
    pub id: u32,
    pub what: String,
    pub size: u64,
    pub step: Step,
    pub at: Instant,
    /// Seconds from sending to the first part of the reply.
    pub first: Option<f32>,
    pub took: Option<f32>,
    pub reply: u64,
}

pub struct Monitor {
    pub phase: Phase,
    pub card_error: Option<String>,
    pub round_trip: Option<Duration>,
    pub requests: VecDeque<Request>,
    /// Usage limits reported by the latest reply.
    pub limits: Limits,
}

struct Pairing { offer: Offer, result: Option<Paired>, here: bool, there: bool }

/// The request being sent.
pub struct Outgoing { session: u64, id: u32, pub blob: Blob }

pub struct Link {
    pub port: u16,
    control: Mutex<Control>,
    key: Mutex<Option<[u8; 32]>>,
    pairing: Mutex<Option<Pairing>>,
    queue: Mutex<VecDeque<(u32, Vec<u8>)>>,
    waiting: Mutex<HashMap<u32, Sender<Msg>>>,
    next_id: AtomicU32,
    /// Latest request the phone has received in full.
    got: AtomicU32,
    stop: AtomicBool,
    monitor: Mutex<Monitor>,
    /// Bytes that actually crossed the cable in each direction.
    pub down: AtomicU64,
    pub up: AtomicU64,
}

/// Where the pairing key and app choices live.
pub fn folder() -> PathBuf { PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".hdmi-data") }

pub fn is_paired() -> bool { folder().join("claude.key").exists() }

/// Whether Claude was left on last time.
pub fn was_enabled() -> bool { folder().join("claude.on").exists() }

pub fn remember_enabled(on: bool) {
    let p = folder().join("claude.on");
    let _ = if on { std::fs::create_dir_all(folder()).and_then(|_| std::fs::write(p, "")) } else { std::fs::remove_file(p) };
}

impl Link {
    pub fn start(pair: bool) -> Result<Arc<Link>, String> {
        let (http, port) = http::bind()?;
        let key = std::fs::read(folder().join("claude.key")).ok().and_then(|k| k.try_into().ok());
        let link = Arc::new(Link {
            port, control: Default::default(), key: Mutex::new(key), pairing: Mutex::new(None), queue: Default::default(), waiting: Default::default(),
            next_id: AtomicU32::new(0), got: AtomicU32::new(0), stop: AtomicBool::new(false), down: AtomicU64::new(0), up: AtomicU64::new(0),
            monitor: Mutex::new(Monitor { phase: Phase::Connecting, card_error: None, round_trip: None, requests: VecDeque::new(), limits: Limits::default() }),
        });
        link.new_session(pair || key.is_none());
        let l = link.clone();
        std::thread::spawn(move || l.listen());
        let l = link.clone();
        std::thread::spawn(move || http::run(http, l));
        Ok(link)
    }

    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
        self.fail_all("Claude over HDMI was turned off");
    }

    pub fn monitor(&self) -> MutexGuard<'_, Monitor> { self.monitor.lock().unwrap() }
    pub fn control(&self) -> Control { self.control.lock().unwrap().clone() }
    pub fn set_card_error(&self, e: Option<String>) { self.monitor().card_error = e; }

    pub fn new_session(&self, pair: bool) {
        let mut c = Control { session: u64::from_le_bytes(random()) | 1, pairing: pair, ping: 1, ..Default::default() };
        let offer = pair.then(Offer::new);
        if let Some(o) = &offer { c.commit = o.commit(); }
        *self.pairing.lock().unwrap() = offer.map(|offer| Pairing { offer, result: None, here: false, there: false });
        *self.control.lock().unwrap() = c;
        let mut m = self.monitor();
        m.phase = if pair { Phase::Pairing(None) } else { Phase::Connecting };
        m.round_trip = None;
        drop(m);
        self.fail_all("Lost the connection to the phone");
    }

    fn fail_all(&self, why: &str) {
        self.queue.lock().unwrap().clear();
        for (_, tx) in self.waiting.lock().unwrap().drain() { let _ = tx.send(Msg::Fail(why.into())); }
    }

    /// The user confirms on the PC that the codes match.
    pub fn confirm_pairing(&self) {
        if let Some(p) = self.pairing.lock().unwrap().as_mut() { p.here = p.result.is_some(); }
        self.finish_pairing();
    }

    fn finish_pairing(&self) {
        let key = {
            let p = self.pairing.lock().unwrap();
            let Some(p) = p.as_ref() else { return };
            let Some(r) = &p.result else { return };
            self.monitor().phase = Phase::Pairing(Some((r.code.clone(), p.here)));
            if !(p.here && p.there) { return; }
            r.key
        };
        if let Err(e) = std::fs::create_dir_all(folder()).and_then(|_| std::fs::write(folder().join("claude.key"), key)) {
            self.monitor().card_error = Some(format!("Could not save the pairing key: {e}"));
            return;
        }
        *self.key.lock().unwrap() = Some(key);
        self.new_session(false);
    }

    /// Updates the request being sent: drops a finished one, picks the next.
    pub fn next_request(&self, now: &mut Option<Outgoing>) {
        let session = self.control.lock().unwrap().session;
        if now.as_ref().is_some_and(|o| o.session != session || self.got.load(Relaxed) >= o.id || !self.waiting.lock().unwrap().contains_key(&o.id)) {
            *now = None;
        }
        if now.is_none() && let Some(key) = *self.key.lock().unwrap() && let Some((id, data)) = self.queue.lock().unwrap().pop_front() {
            self.down.fetch_add(data.len() as u64, Relaxed);
            *now = Blob::new(&session_cipher(&key, session, 0), id, &data).map(|blob| Outgoing { session, id, blob });
        }
    }

    fn cancel(&self, id: u32) {
        if self.waiting.lock().unwrap().remove(&id).is_some() {
            self.queue.lock().unwrap().retain(|o| o.0 != id);
            self.control.lock().unwrap().cancelled[id as usize % CANCELS] = id;
        }
    }

    fn update(&self, id: u32, f: impl FnOnce(&mut Request)) {
        if let Some(r) = self.monitor().requests.iter_mut().find(|r| r.id == id) { f(r); }
    }

    /// Reads the EDID continuously, waiting for the next packet to appear in its slot.
    fn listen(&self) {
        let mut ddc: Option<ddc::Ddc> = None;
        let (mut session, mut seq, mut expand, mut batch) = (0, 1u32, up::Expand::new(), vec![]);
        let mut cipher = None;
        let (mut heard, mut pinged, mut read_ok) = (Instant::now(), Instant::now(), Instant::now());
        while !self.stop.load(Relaxed) {
            let c = self.control();
            if c.session != session {
                session = c.session;
                let psk = if c.pairing { Some([0; 32]) } else { *self.key.lock().unwrap() };
                cipher = psk.map(|k| session_cipher(&k, session, 1));
                (seq, expand) = (1, up::Expand::new());
                batch.clear();
                (heard, pinged) = (Instant::now(), Instant::now());
            }
            if seq > 1 && heard.elapsed() > LOST {
                self.new_session(c.pairing);
                continue;
            }
            if pinged.elapsed() > PING {
                pinged = Instant::now();
                self.control.lock().unwrap().ping += 1;
            }
            if ddc.is_none() || read_ok.elapsed() > Duration::from_secs(5) {
                read_ok = Instant::now();
                ddc = match find_card().map(|c| ddc::Ddc::open(&c.device)) {
                    Some(Ok(d)) => { self.set_card_error(None); Some(d) }
                    Some(Err(e)) => { self.set_card_error(Some(e)); None }
                    None => None,
                };
                if ddc.is_none() { std::thread::sleep(Duration::from_secs(1)); continue; }
            }
            let mut p = [0u8; up::SLOT];
            let ok = ddc.as_ref().unwrap().read(up::slot_offset(seq), &mut p);
            if ok { read_ok = Instant::now(); }
            let Some(d) = cipher.as_ref().filter(|_| ok).and_then(|k| up::open(k, seq, &p)) else {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            };
            {
                let mut c = self.control.lock().unwrap();
                if c.session != session { continue; }
                c.ack = seq;
            }
            self.up.fetch_add(d.len() as u64, Relaxed);
            heard = Instant::now();
            seq += 1;
            batch.extend(&d[1..]);
            if d[0] == 0 { continue; } // first byte = 1 in the last packet of a compressed batch
            match expand.batch(&std::mem::take(&mut batch)) {
                Some(plain) => for (id, m) in decode_all(&plain) { self.receive(id, m, pinged); },
                None => self.new_session(c.pairing),
            }
        }
    }

    fn receive(&self, id: u32, m: Msg, pinged: Instant) {
        match m {
            Msg::Got => {
                self.got.fetch_max(id, Relaxed);
                self.update(id, |r| if r.step == Step::Sending { r.step = Step::Waiting });
            }
            Msg::Status(ping, net) => {
                let current = self.control.lock().unwrap().ping == ping;
                let mut m = self.monitor();
                if !matches!(m.phase, Phase::Pairing(_)) { m.phase = Phase::Connected(net); }
                if current && ping > 1 { m.round_trip = Some(pinged.elapsed()); }
            }
            Msg::PairKey(k) => {
                if let Some(p) = self.pairing.lock().unwrap().as_mut() {
                    p.result = Some(p.offer.finish(k));
                    self.control.lock().unwrap().reveal = p.offer.reveal();
                }
                self.finish_pairing();
            }
            Msg::PairOk => {
                if let Some(p) = self.pairing.lock().unwrap().as_mut() { p.there = true; }
                self.finish_pairing();
            }
            m => {
                let mut w = self.waiting.lock().unwrap();
                let last = matches!(m, Msg::End | Msg::Fail(_));
                if let Some(tx) = w.get(&id) { let _ = tx.send(m); }
                if last { w.remove(&id); }
            }
        }
    }
}
