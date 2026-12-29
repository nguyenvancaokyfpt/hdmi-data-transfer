//! Code shared by the sender (Windows) and the receiver (Android).
//!
//! `frame` defines how data is laid out in an image, `fec` generates and decodes the fountain code,
//! `session` collects received frames into a file.
pub mod fec;
pub mod frame;
pub mod session;
