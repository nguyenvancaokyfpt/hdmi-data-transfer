//! Runs the USB reader and decoder threads and feeds the results to Session.
use crate::{claude::Claude, uvc::{self, Card, Chip}};
use hdmi_data_core::{frame::{self, FRAME, H, Reject, W}, session::Session};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// Most frames waiting to be decoded (about half a second, 20 MB), enough to ride out busy moments.
const QUEUE: usize = 32;
/// While idle only 1 in 6 frames is examined (10 per second) to save battery.
const IDLE_SKIP: u64 = 6;
/// After this many frames with nothing new, the engine counts as idle.
const IDLE_AFTER: u64 = 30;
/// After this many frames without a valid one, transparent mode is switched on again.
const RETUNE: Duration = Duration::from_millis(400);
/// The first of this many attempts also sets the registers that are normally set once.
const FULL_RETUNE: u32 = 10;

#[derive(Default)]
pub struct Stats {
    pub captured: AtomicU64,
    pub valid: AtomicU64,
    pub dropped: AtomicU64,
    /// How many of the latest frames in a row had their colours altered by the graphics card.
    pub altered: AtomicU64,
    idle: AtomicU64,
    /// Number of Claude control frames.
    link: AtomicU64,
}

pub struct Shared {
    stop: AtomicBool,
    queue: Mutex<VecDeque<Vec<u8>>>,
    wake: Condvar,
    pub stats: Stats,
    pub session: Mutex<Session>,
    pub usb_error: Mutex<Option<String>>,
    pub claude: Arc<Claude>,
}

pub struct Engine {
    pub shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Engine {
    /// `dir`: the app's private folder for the pairing key and original EDID. `fd` must stay open while the Engine lives, with the card's video and HID interfaces claimed.
    pub fn start(fd: i32, desc: &[u8], workers: usize, dir: std::path::PathBuf) -> Result<Engine, String> {
        let mode = uvc::find_mode(desc, W as u16, H as u16).ok_or("This card has no 640x480 YUYV mode. Only cards with the MS2130 or MS2130S chip are supported.")?;
        let chip = Chip::find(desc).ok_or("This card is not supported. A card with the MS2130 or MS2130S chip is required.")?;
        let card = Arc::new(Card::new(fd, chip));
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false), queue: Default::default(), wake: Condvar::new(), stats: Stats::default(),
            session: Mutex::new(Session::new()), usb_error: Mutex::new(None), claude: Arc::new(Claude::new(card.clone(), dir)),
        });
        let mut threads = vec![];
        let s = shared.clone();
        threads.push(std::thread::spawn(move || {
            let r = uvc::stream(fd, &mode, FRAME, &s.stop, |raw| s.enqueue(raw));
            if let Err(e) = r {
                *s.usb_error.lock().unwrap() = Some(e.to_string());
            }
        }));
        let s = shared.clone();
        threads.push(std::thread::spawn(move || s.keep_transparent(&card)));
        let s = shared.clone();
        threads.push(std::thread::spawn(move || s.claude.talk(|| s.stop.load(Relaxed) || s.usb_error.lock().unwrap().is_some())));
        for _ in 0..workers {
            let s = shared.clone();
            threads.push(std::thread::spawn(move || s.work()));
        }
        Ok(Engine { shared, threads })
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        self.shared.wake.notify_all();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

impl Shared {
    fn enqueue(&self, raw: Vec<u8>) {
        let n = self.stats.captured.fetch_add(1, Relaxed);
        if self.stats.idle.load(Relaxed) > IDLE_AFTER && n % IDLE_SKIP != 0 {
            return;
        }
        let mut q = self.queue.lock().unwrap();
        if q.len() >= QUEUE {
            q.pop_front();
            self.stats.dropped.fetch_add(1, Relaxed);
        }
        q.push_back(raw);
        drop(q);
        self.wake.notify_one();
    }

    /// The card falls back to normal mode whenever the HDMI signal changes, so switch it again when no data shows up.
    fn keep_transparent(&self, card: &Card) {
        let (mut last, mut tries) = (0, 0u32);
        while !self.stop.load(Relaxed) && self.usb_error.lock().unwrap().is_none() {
            std::thread::sleep(RETUNE);
            let valid = self.stats.valid.load(Relaxed) + self.stats.link.load(Relaxed);
            if valid == last && self.stats.captured.load(Relaxed) > 0 {
                let _ = card.set_transparent(tries % FULL_RETUNE == 0); // if the card is unplugged, the reader thread reports it
                tries += 1;
            }
            last = valid;
        }
    }

    fn work(&self) {
        let st = &self.stats;
        loop {
            let raw = {
                let mut q = self.queue.lock().unwrap();
                loop {
                    if self.stop.load(Relaxed) { return; }
                    if let Some(j) = q.pop_front() { break j; }
                    q = self.wake.wait_timeout(q, Duration::from_millis(200)).unwrap().0;
                }
            };
            if self.claude.frame(&raw) {
                st.link.fetch_add(1, Relaxed);
                st.altered.store(0, Relaxed);
                st.idle.store(0, Relaxed);
                continue;
            }
            match frame::read(&raw) {
                Err(e) => {
                    st.idle.fetch_add(1, Relaxed);
                    if e == Reject::ColorsAltered { st.altered.fetch_add(1, Relaxed); } else { st.altered.store(0, Relaxed); }
                }
                Ok(f) => {
                    st.valid.fetch_add(1, Relaxed);
                    st.altered.store(0, Relaxed);
                    let mut s = self.session.lock().unwrap();
                    s.feed(f);
                    // The file is done; if the PC keeps sending there is no need to read everything
                    if s.finished() { st.idle.fetch_add(1, Relaxed); } else { st.idle.store(0, Relaxed); }
                }
            }
        }
    }
}
