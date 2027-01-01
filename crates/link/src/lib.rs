//! Two-way protocol over a single HDMI cable.
//!
//! PC to phone: 640x480 frames, the first block is control, the rest is fountain code (~35 MB/s).
//! Phone to PC: bytes written to the card's EDID RAM, which the PC reads over DDC (~170 bytes/s).
pub mod down;
pub mod limits;
pub mod mux;
pub mod pair;
pub mod up;

use chacha20poly1305::{ChaCha20Poly1305, KeyInit};
use sha2::{Digest, Sha256};

pub use chacha20poly1305::ChaCha20Poly1305 as Cipher;

/// A separate key for each session and direction, derived from the key both devices share.
pub fn session_cipher(psk: &[u8; 32], session: u64, dir: u8) -> ChaCha20Poly1305 {
    let mut h = Sha256::new();
    h.update(b"hdmi-data link 1");
    h.update(psk);
    h.update(session.to_le_bytes());
    h.update([dir]);
    let key: [u8; 32] = h.finalize().into();
    ChaCha20Poly1305::new(&key.into())
}
