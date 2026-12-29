//! Collects packets from many frames into a complete file.
use crate::{fec, frame::{Frame, MAX_SIZE, Meta, PAY}};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::time::{Duration, Instant};

pub struct Session {
    pub meta: Option<Meta>,
    dec: Option<fec::Dec>,
    ids: HashSet<[u8; 4]>,
    seqs: HashSet<u32>,
    pub good: u64,
    pub bad: u64,
    pub started: Option<Instant>,
    pub took: Option<Duration>,
    pub data: Option<Vec<u8>>,
    pub error: Option<String>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Session {
        Session { meta: None, dec: None, ids: HashSet::new(), seqs: HashSet::new(), good: 0, bad: 0,
            started: None, took: None, data: None, error: None }
    }

    pub fn needed(&self) -> usize {
        self.meta.as_ref().map_or(0, |m| (m.size as usize).div_ceil(PAY).max(1))
    }

    pub fn received(&self) -> usize {
        self.ids.len()
    }

    pub fn finished(&self) -> bool {
        self.took.is_some()
    }

    pub fn feed(&mut self, f: Frame) {
        if self.meta.as_ref() != Some(&f.meta) {
            if self.data.is_some() {
                return; // the previous file is not saved yet, do not overwrite it
            }
            *self = Session::new();
            self.started = Some(Instant::now());
            if f.meta.size > MAX_SIZE {
                self.error = Some("The file is larger than 1 GB, which is not supported".into());
            } else {
                self.dec = fec::Dec::open(f.meta.size as usize, PAY, f.meta.kmax as usize);
                if self.dec.is_none() {
                    self.error = Some("Invalid file information".into());
                }
            }
            self.meta = Some(f.meta);
        }
        let (Some(dec), Some(meta)) = (self.dec.as_mut(), self.meta.as_ref()) else { return };
        if self.seqs.insert(f.seq) {
            self.good += (f.packets.len() / (PAY + 4)) as u64;
            self.bad += f.bad as u64;
        }
        let mut ready = false;
        for p in f.packets.chunks_exact(PAY + 4) {
            let id: [u8; 4] = p[..4].try_into().unwrap();
            if self.ids.insert(id) {
                ready = dec.push(id, &p[4..]);
            }
        }
        if !ready {
            return;
        }
        if let Some(d) = dec.finish() {
            if Sha256::digest(&d)[..] == meta.sha[..] {
                self.took = self.started.map(|t| t.elapsed());
                self.data = Some(d);
                self.dec = None;
            } else {
                // A corrupt packet slipped past the CRC: start over
                self.dec = fec::Dec::open(meta.size as usize, PAY, meta.kmax as usize);
                self.ids.clear();
            }
        }
    }
}
