//! Fountain code (RaptorQ).
//!
//! The file is split into Z blocks of nearly equal size, each with at most `kmax` symbols.
//! Every run of Z packets holds one packet per block (in a rotating order) with ESI = i / Z, so losing consecutive frames hurts all blocks evenly.
//! ESI < K is source data, ESI >= K is repair data; the stream never has to repeat itself.
//! Packets must pass the CRC check before they reach the decoder.

use raptorq::{EncodingPacket, ObjectTransmissionInformation, PayloadId, SourceBlockDecoder, SourceBlockEncoder};
use std::collections::HashSet;

const ESI_LIMIT: u64 = (1 << 24) - 1;
const EXTRA: usize = 2; // 2 extra packets bring the chance of a failed decode down to about 1e-6

#[derive(Clone)]
struct Plan {
    len: usize,
    sym: usize,
    blocks: Vec<(usize, usize)>, // (first symbol, symbol count)
    config: ObjectTransmissionInformation,
}

impl Plan {
    fn new(len: usize, sym: usize, kmax: usize) -> Option<Plan> {
        if sym == 0 || sym > 65528 || sym % 8 != 0 || kmax == 0 || kmax > 56403 {
            return None;
        }
        let total = len.div_ceil(sym).max(1);
        let z = total.div_ceil(kmax);
        if z > 255 {
            return None;
        }
        let (base, extra) = (total / z, total % z);
        let mut start = 0;
        let blocks = (0..z)
            .map(|i| {
                let k = base + (i < extra) as usize;
                start += k;
                (start - k, k)
            })
            .collect();
        let config = ObjectTransmissionInformation::new((total * sym) as u64, sym as u16, z as u8, 1, 8);
        Some(Plan { len, sym, blocks, config })
    }
}

/// Generates an endless packet stream from a file.
pub struct Enc {
    plan: Plan,
    data: Vec<u8>,
    blocks: Vec<SourceBlockEncoder>,
}

impl Enc {
    fn new(plan: Plan, src: &[u8]) -> Enc {
        let mut data = src.to_vec();
        data.resize(plan.config.transfer_length() as usize, 0);
        let blocks = par(plan.blocks.len(), |b| {
            let (s, k) = plan.blocks[b];
            SourceBlockEncoder::new(b as u8, &plan.config, &data[s * plan.sym..(s + k) * plan.sym])
        });
        Enc { plan, data, blocks }
    }

    pub fn open(data: &[u8], sym: usize, kmax: usize) -> Option<Enc> {
        Plan::new(data.len(), sym, kmax).map(|p| Enc::new(p, data))
    }

    /// Writes packet i of the stream to out (4 + sym bytes).
    pub fn packet(&self, i: u64, out: &mut [u8]) {
        let z = self.blocks.len() as u64;
        // Rotate the block order every round, so a bad spot at a fixed place in the frame does not always hit the same block
        let (round, turn) = (i / z, (i / z).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32);
        let (b, esi) = (((i + turn) % z) as usize, (round % ESI_LIMIT) as u32);
        let (s, k) = self.plan.blocks[b];
        let sym = self.plan.sym;
        out[..4].copy_from_slice(&PayloadId::new(b as u8, esi).serialize());
        if (esi as usize) < k {
            let at = (s + esi as usize) * sym;
            out[4..].copy_from_slice(&self.data[at..at + sym]);
        } else {
            out[4..].copy_from_slice(self.blocks[b].repair_packets(esi - k as u32, 1)[0].data());
        }
    }
}

struct Block {
    k: usize,
    seen: HashSet<u32>,
    source: usize,
    pending: Vec<EncodingPacket>,
    dec: SourceBlockDecoder,
    out: Option<Vec<u8>>,
}

/// Rebuilds the file from any sufficient set of packets.
pub struct Dec {
    plan: Plan,
    blocks: Vec<Block>,
}

impl Dec {
    fn new(plan: Plan) -> Dec {
        let blocks = plan.blocks.iter().enumerate().map(|(b, &(_, k))| Block {
            k,
            seen: HashSet::new(),
            source: 0,
            pending: vec![],
            dec: SourceBlockDecoder::new(b as u8, &plan.config, (k * plan.sym) as u64),
            out: None,
        }).collect();
        Dec { plan, blocks }
    }

    pub fn open(len: usize, sym: usize, kmax: usize) -> Option<Dec> {
        Plan::new(len, sym, kmax).map(Dec::new)
    }

    /// Takes one packet. Returns true once there are enough to try decoding.
    pub fn push(&mut self, id: [u8; 4], data: &[u8]) -> bool {
        let id = PayloadId::deserialize(&id);
        let esi = id.encoding_symbol_id();
        if let Some(b) = self.blocks.get_mut(id.source_block_number() as usize) {
            if !b.ready() && b.seen.insert(esi) {
                b.source += ((esi as usize) < b.k) as usize;
                b.pending.push(EncodingPacket::new(id, data.to_vec()));
            }
        }
        self.blocks.iter().all(Block::ready)
    }

    pub fn finish(&mut self) -> Option<Vec<u8>> {
        std::thread::scope(|s| {
            for b in self.blocks.iter_mut().filter(|b| b.out.is_none()) {
                s.spawn(move || b.out = b.dec.decode(std::mem::take(&mut b.pending)));
            }
        });
        if self.blocks.iter().any(|b| b.out.is_none()) {
            // Rare: singular matrix. Ask for one more packet and try again.
            for b in self.blocks.iter_mut().filter(|b| b.out.is_none()) {
                b.k += 1;
                b.source = 0;
            }
            return None;
        }
        let mut all = Vec::with_capacity(self.plan.config.transfer_length() as usize);
        self.blocks.iter().for_each(|b| all.extend_from_slice(b.out.as_ref().unwrap()));
        all.truncate(self.plan.len);
        Some(all)
    }
}

impl Block {
    fn ready(&self) -> bool {
        self.out.is_some() || self.source == self.k || self.seen.len() >= self.k + EXTRA
    }
}

fn par<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    std::thread::scope(|s| {
        let h: Vec<_> = (0..n).map(|i| { let f = &f; s.spawn(move || f(i)) }).collect();
        h.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(n: usize) -> Vec<u8> {
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        (0..n).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x as u8 }).collect()
    }

    /// Sends from `from`, skipping packets when drop(i); returns the number of packets received.
    fn run(src: &[u8], kmax: usize, from: u64, drop: impl Fn(u64) -> bool) -> usize {
        let e = Enc::new(Plan::new(src.len(), 64, kmax).unwrap(), src);
        let mut d = Dec::new(Plan::new(src.len(), 64, kmax).unwrap());
        let (mut p, mut got) = (vec![0u8; 68], 0);
        for i in from.. {
            assert!(i < from + 100_000, "failed to decode");
            if drop(i) { continue; }
            e.packet(i, &mut p);
            got += 1;
            if d.push([p[0], p[1], p[2], p[3]], &p[4..]) {
                if let Some(v) = d.finish() { assert!(v == src); return got; }
            }
        }
        unreachable!()
    }

    #[test]
    fn khong_mat_goi_thi_khong_ton_them() {
        assert_eq!(run(&data(64 * 1000), 300, 0, |_| false), 1000);
    }

    #[test]
    fn cac_kich_thuoc_bien() {
        for n in [0, 1, 63, 64, 65, 64 * 10, 64 * 10 + 1] {
            run(&data(n), 10, 0, |i| i % 3 == 0);
        }
    }

    #[test]
    fn vao_giua_chung_va_mat_nhieu() {
        let d = data(64 * 2000 + 7);
        let got = run(&d, 500, 5000, |i| i % 2 == 0 || i % 700 < 100);
        assert!(got < 2001 + 200, "took {got} packets");
    }

    #[test]
    fn hong_mot_vi_tri_co_dinh() {
        // 110 packets per frame, 5 blocks, the same 5 positions lost in every frame: overhead must stay small
        let d = data(64 * 10_000);
        let got = run(&d, 2000, 0, |i| i % 110 % 5 == 0 && i % 110 < 25);
        assert!(got < 10_000 + 150, "took {got} packets");
    }

    #[test]
    fn tham_so_sai() {
        assert!(Plan::new(10, 0, 10).is_none());
        assert!(Plan::new(64 * 3000, 64, 10).is_none());
    }
}
