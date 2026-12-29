//! The only thread that draws on the card's display. File sending and Claude Code share it:
//! Claude's frames go first because they are small and urgent, the rest is for files.
use crate::claude::Link;
use crate::display::find_card;
use crate::present::{Screen, use_card_mode, wait_for_relock};
use hdmi_data_core::frame::{Encoder, to_rgb};
use hdmi_data_link::down;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, mpsc::{Receiver, TryRecvError, sync_channel}};
use std::{thread::JoinHandle, time::{Duration, Instant}};

/// While a file is being sent, a Claude control frame is still inserted after this many frames.
const KEEP_LINK: u32 = 10;

#[derive(Clone, PartialEq, Debug)]
pub enum Status { Preparing, Sending, Failed(String) }

pub struct FileJob {
    path: PathBuf,
    stop: AtomicBool,
    pub status: Mutex<Status>,
    /// File frames sent so far.
    pub sent: AtomicU32,
    /// Fewest frames the phone needs to rebuild the file.
    pub needed: AtomicU32,
    pub started: Mutex<Option<Instant>>,
}

#[derive(Default)]
struct Slots { file: Option<Arc<FileJob>>, claude: Option<Arc<Link>>, quit: bool }

#[derive(Default)]
struct Shared { slots: Mutex<Slots>, wake: Condvar }

pub struct Output { shared: Arc<Shared>, thread: Mutex<Option<JoinHandle<()>>> }

impl Output {
    pub fn new() -> Output {
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        Output { shared, thread: Mutex::new(Some(std::thread::spawn(move || s.run()))) }
    }

    /// Sends this file, replacing the current one if any.
    pub fn send_file(&self, path: PathBuf) -> Arc<FileJob> {
        let job = Arc::new(FileJob { path, stop: AtomicBool::new(false), status: Mutex::new(Status::Preparing), sent: AtomicU32::new(0),
            needed: AtomicU32::new(0), started: Mutex::new(None) });
        self.set_file(Some(job.clone()));
        job
    }

    pub fn stop_file(&self) { self.set_file(None); }

    fn set_file(&self, job: Option<Arc<FileJob>>) {
        let old = std::mem::replace(&mut self.shared.slots.lock().unwrap().file, job);
        if let Some(o) = old { o.stop.store(true, Relaxed); }
        self.shared.wake.notify_all();
    }

    pub fn set_claude(&self, link: Option<Arc<Link>>) {
        self.shared.slots.lock().unwrap().claude = link;
        self.shared.wake.notify_all();
    }

    /// Stops everything, tells the phone to restore the original EDID, then closes the output window.
    pub fn shutdown(&self) {
        self.stop_file();
        let mut s = self.shared.slots.lock().unwrap();
        (s.claude, s.quit) = (None, true);
        drop(s);
        self.shared.wake.notify_all();
        if let Some(t) = self.thread.lock().unwrap().take() { let _ = t.join(); }
    }
}

/// A file's frames, built on their own thread so the display never waits.
struct Producer { job: Arc<FileJob>, frames: Receiver<Vec<u8>> }

impl Producer {
    fn start(job: Arc<FileJob>) -> Producer {
        let (tx, frames) = sync_channel(8);
        let j = job.clone();
        std::thread::spawn(move || match prepare(&j.path) {
            Err(e) => *j.status.lock().unwrap() = Status::Failed(e),
            Ok(enc) => {
                j.needed.store(enc.min_frames(), Relaxed);
                for seq in 0.. {
                    if j.stop.load(Relaxed) || tx.send(to_rgb(&enc.frame(seq))).is_err() { break; }
                }
            }
        });
        Producer { job, frames }
    }
}

fn prepare(path: &Path) -> Result<Encoder, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let data = std::fs::read(path).map_err(|e| format!("Could not read the file: {e}"))?;
    Encoder::new(&name, &data).ok_or("The file is too large".into())
}

impl Shared {
    fn run(&self) {
        loop {
            {
                let mut s = self.slots.lock().unwrap();
                while s.file.is_none() && s.claude.is_none() {
                    if s.quit { return; }
                    s = self.wake.wait(s).unwrap();
                }
            }
            if let Err(e) = self.present() {
                let mut s = self.slots.lock().unwrap();
                if let Some(f) = s.file.take() {
                    f.stop.store(true, Relaxed);
                    *f.status.lock().unwrap() = Status::Failed(e.clone());
                }
                if let Some(c) = &s.claude { c.set_card_error(Some(e)); }
                if s.quit { return; }
                drop(self.wake.wait_timeout(s, Duration::from_secs(1)).unwrap()); // Claude retries by itself
            }
        }
    }

    fn idle(&self) -> bool {
        let s = self.slots.lock().unwrap();
        s.file.is_none() && s.claude.is_none()
    }

    /// Draws continuously until there is nothing left to do.
    fn present(&self) -> Result<(), String> {
        let card = find_card().ok_or("HDMI card not found. Check the HDMI cable and the card's power.")?;
        use_card_mode(&card)?;
        wait_for_relock(|| self.idle());
        let card = find_card().ok_or("Lost the HDMI card's signal")?;
        let screen = Screen::open(&card)?;
        let mut checked = Instant::now();
        let mut producer: Option<Producer> = None;
        let mut link: Option<Arc<Link>> = None;
        let (mut request, mut last, mut since) = (None, down::Control::default(), 0);
        loop {
            let (file, claude) = {
                let s = self.slots.lock().unwrap();
                (s.file.clone(), s.claude.clone())
            };
            if producer.as_ref().map(|p| Arc::as_ptr(&p.job)) != file.as_ref().map(Arc::as_ptr) {
                producer = file.map(Producer::start);
            }
            if link.as_ref().map(Arc::as_ptr) != claude.as_ref().map(Arc::as_ptr) {
                if let Some(old) = &link {
                    let bye = to_rgb(&down::build(down::Control { bye: true, ..old.control() }, None));
                    for _ in 0..20 { screen.show(&bye)?; } // so the phone restores the original EDID
                }
                request = None;
                link = claude;
            }
            if producer.is_none() && link.is_none() { return Ok(()); }

            if checked.elapsed() > Duration::from_secs(1) {
                checked = Instant::now();
                let c = find_card().ok_or("The HDMI card was unplugged")?;
                if c != card { return Err("The card's display changed resolution or position.".into()); }
                if let Some(l) = &link { l.set_card_error(None); }
            }

            let mut frame = None;
            if let Some(l) = &link {
                l.next_request(&mut request);
                let c = l.control();
                if request.is_some() || c != last || since >= KEEP_LINK || producer.is_none() {
                    last = c.clone();
                    since = 0;
                    frame = Some(to_rgb(&down::build(c, request.as_mut().map(|r| &mut r.blob))));
                }
            }
            if frame.is_none() && let Some(p) = &producer {
                match p.frames.try_recv() {
                    Ok(f) => {
                        since += 1;
                        if p.job.sent.fetch_add(1, Relaxed) == 0 {
                            *p.job.started.lock().unwrap() = Some(Instant::now());
                            *p.job.status.lock().unwrap() = Status::Sending;
                        }
                        frame = Some(f);
                    }
                    // Still reading the file, or it failed (the UI reports and removes it)
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => since = KEEP_LINK,
                }
            }
            match frame {
                Some(f) => screen.show(&f)?,
                None => std::thread::sleep(Duration::from_millis(2)),
            }
        }
    }
}
