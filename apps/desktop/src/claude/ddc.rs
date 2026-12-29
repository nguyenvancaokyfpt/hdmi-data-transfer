//! Reads the card's EDID directly over I2C on the HDMI port, using NVAPI. Read only.
use std::{ffi::c_void, mem::{size_of, transmute}, ptr::null_mut};
use windows_sys::{Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA}, core::PCSTR};

type P = *mut c_void;

#[repr(C)]
struct I2c { version: u32, mask: u32, is_ddc: u8, addr: u8, reg: *const u8, reg_size: u32, data: *mut u8, size: u32, speed: u32, khz: u32, port: u8, port_set: u32 }

pub struct Ddc { read: unsafe extern "C" fn(P, *mut I2c) -> i32, gpu: P, mask: u32 }
unsafe impl Send for Ddc {}

impl Ddc {
    /// `device`: GDI name of the display, for example \\.\DISPLAY3
    pub fn open(device: &[u16; 32]) -> Result<Ddc, String> {
        unsafe {
            let lib = LoadLibraryA(c"nvapi64.dll".as_ptr() as PCSTR);
            let q = GetProcAddress(lib, c"nvapi_QueryInterface".as_ptr() as PCSTR).ok_or("An NVIDIA graphics card is required")?;
            let q: unsafe extern "C" fn(u32) -> P = transmute(q);
            let get = |id: u32| { let p = q(id); if p.is_null() { Err(format!("NVAPI function is missing: {id:#x}")) } else { Ok(p) } };
            let init: unsafe extern "C" fn() -> i32 = transmute(get(0x0150_E828)?);
            let handle: unsafe extern "C" fn(*const u8, *mut P) -> i32 = transmute(get(0x35C2_9134)?);
            let output: unsafe extern "C" fn(P, *mut u32) -> i32 = transmute(get(0xD995_937E)?);
            let gpus: unsafe extern "C" fn(P, *mut P, *mut u32) -> i32 = transmute(get(0x34EF_9506)?); // GetPhysicalGPUsFromDisplay
            let read = transmute::<P, unsafe extern "C" fn(P, *mut I2c) -> i32>(get(0x2FDE_12C5)?);
            let name: Vec<u8> = device.iter().take_while(|&&c| c != 0).map(|&c| c as u8).chain([0]).collect();
            let (mut h, mut mask, mut list, mut n) = (null_mut(), 0, [null_mut(); 64], 0);
            if init() != 0 || handle(name.as_ptr(), &mut h) != 0 || output(h, &mut mask) != 0 || gpus(h, list.as_mut_ptr(), &mut n) != 0 || n == 0 {
                return Err("NVAPI does not recognise the card's display".into());
            }
            Ok(Ddc { read, gpu: list[0], mask })
        }
    }

    pub fn read(&self, offset: u8, buf: &mut [u8]) -> bool {
        let mut i = I2c { version: size_of::<I2c>() as u32 | 3 << 16, mask: self.mask, is_ddc: 1, addr: 0xA0, reg: &offset, reg_size: 1,
            data: buf.as_mut_ptr(), size: buf.len() as u32, speed: 0xFFFF, khz: 0, port: 0, port_set: 0 };
        unsafe { (self.read)(self.gpu, &mut i) == 0 }
    }
}
