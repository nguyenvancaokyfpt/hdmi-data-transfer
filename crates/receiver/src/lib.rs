//! Android receiver core: reads the USB card, collects packets, rebuilds the file.
#![cfg(any(target_os = "android", target_os = "linux"))]
pub mod claude;
pub mod engine;
mod jni_api;
pub mod uvc;
