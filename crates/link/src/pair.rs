//! Pairs the two devices: X25519 key exchange, then the user compares a 6-digit code.
//!
//! The PC first sends a commitment (hash of its public key and a nonce), the phone answers with its key,
//! and only then does the PC open the commitment. A man in the middle cannot search for a matching code.
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    getrandom::fill(&mut b).expect("system random source");
    b
}

fn hash(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts { h.update(p); }
    h.finalize().into()
}

#[derive(PartialEq, Debug, Clone)]
pub struct Paired {
    /// 6-digit code shown on both screens.
    pub code: String,
    /// Shared key, stored only after the user confirms the codes match.
    pub key: [u8; 32],
}

fn finish(secret: &StaticSecret, peer: [u8; 32], pc: &[u8; 32], phone: &[u8; 32], nonce: &[u8]) -> Paired {
    let shared = secret.diffie_hellman(&PublicKey::from(peer));
    let code = hash(&[b"hdmi-data code", pc, phone, nonce]);
    let n = u32::from_le_bytes(code[..4].try_into().unwrap()) % 1_000_000;
    Paired { code: format!("{:03} {:03}", n / 1000, n % 1000), key: hash(&[b"hdmi-data key", shared.as_bytes(), pc, phone, nonce]) }
}

/// PC side.
pub struct Offer { secret: StaticSecret, public: [u8; 32], nonce: [u8; 32] }

impl Offer {
    pub fn new() -> Offer {
        let secret = StaticSecret::from(random::<32>());
        Offer { public: PublicKey::from(&secret).to_bytes(), secret, nonce: random() }
    }
    pub fn commit(&self) -> [u8; 32] { hash(&[b"hdmi-data commit", &self.public, &self.nonce]) }
    /// Opens the commitment. Send it only after receiving the phone's key.
    pub fn reveal(&self) -> [u8; 64] { [self.public, self.nonce].concat().try_into().unwrap() }
    pub fn finish(&self, phone: [u8; 32]) -> Paired { finish(&self.secret, phone, &self.public, &phone, &self.nonce) }
}

impl Default for Offer { fn default() -> Self { Self::new() } }

/// Phone side.
pub struct Answer { secret: StaticSecret, pub public: [u8; 32], commit: [u8; 32] }

impl Answer {
    pub fn new(commit: [u8; 32]) -> Answer {
        let secret = StaticSecret::from(random::<32>());
        Answer { public: PublicKey::from(&secret).to_bytes(), secret, commit }
    }
    pub fn commit(&self) -> &[u8; 32] { &self.commit }
    /// None if the PC revealed something other than what it committed to.
    pub fn finish(&self, reveal: &[u8; 64]) -> Option<Paired> {
        if hash(&[b"hdmi-data commit", reveal]) != self.commit { return None; }
        let pc: [u8; 32] = reveal[..32].try_into().unwrap();
        Some(finish(&self.secret, pc, &pc, &self.public, &reveal[32..]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hai_ben_ra_cung_ma_va_khoa() {
        let o = Offer::new();
        let a = Answer::new(o.commit());
        let (p, q) = (o.finish(a.public), a.finish(&o.reveal()).unwrap());
        assert_eq!(p, q);
        assert_eq!(p.code.len(), 7);
        assert!(a.finish(&Offer::new().reveal()).is_none());
    }

    #[test]
    fn ke_dung_giua_lam_ma_khac_nhau() {
        let (pc, evil, phone_side) = (Offer::new(), Answer::new([0; 32]), Offer::new());
        let phone = Answer::new(phone_side.commit());
        assert_ne!(pc.finish(evil.public).key, phone.finish(&phone_side.reveal()).unwrap().key);
    }
}
