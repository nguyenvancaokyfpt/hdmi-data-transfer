//! Reads the card's EDID directly over I2C on the HDMI port. Read only.
//!
//! Windows has no API for this, so each graphics driver is asked in its own way. To support another
//! driver, write a module with an `open` function like the ones below and add it to `DRIVERS`.
mod amd;
mod intel;
mod nvidia;

use crate::display::{CARD_ID, Gpu, gpu_of};
use std::{ffi::{CStr, c_void}, ptr::null_mut};
use windows_sys::{Win32::System::LibraryLoader::*, core::{PCSTR, PCWSTR}, w};

type P = *mut c_void;

/// 8-bit I2C address of the EDID.
const EDID: u8 = 0xA0;

trait Reader: Send {
    /// Reads at most 128 bytes. The error is the driver's own code.
    fn read(&self, offset: u8, buf: &mut [u8]) -> Result<(), i32>;
}

type Opened = Result<Box<dyn Reader>, String>;

struct Driver {
    name: &'static str,
    pci_vendor: u32,
    library: PCWSTR,
    /// Finds the card among the driver's outputs. `device`: GDI name of the card's display, for example \\.\DISPLAY3
    open: fn(&Library, device: &[u16; 32]) -> Opened,
}

const DRIVERS: [Driver; 3] = [
    Driver { name: "NVIDIA", pci_vendor: 0x10DE, library: w!("nvapi64.dll"), open: nvidia::open },
    Driver { name: "Intel", pci_vendor: 0x8086, library: w!("ControlLib.dll"), open: intel::open },
    Driver { name: "AMD", pci_vendor: 0x1002, library: w!("atiadlxx.dll"), open: amd::open },
];

/// A driver library; tests replace it with stand-in functions.
struct Library<'a>(&'a dyn Fn(&CStr) -> P);

impl Library<'_> {
    fn get(&self, name: &CStr) -> Result<P, String> {
        let p = (self.0)(name);
        if p.is_null() { Err(format!("The graphics driver is too old: {}", name.to_string_lossy())) } else { Ok(p) }
    }
}

pub struct Ddc(Box<dyn Reader>);

impl Ddc {
    pub fn open(device: &[u16; 32]) -> Result<Ddc, String> {
        let gpu = gpu_of(device);
        let mut drivers: Vec<&Driver> = DRIVERS.iter().collect();
        drivers.sort_by_key(|d| d.pci_vendor != gpu.pci_vendor); // the display's own driver first
        let mut error = None;
        for d in drivers {
            match d.load(device) {
                Some(Ok(reader)) => return Ok(Ddc(reader)),
                Some(Err(e)) => { error.get_or_insert(e); }
                None => {}
            }
        }
        // Another vendor's driver has nothing useful to say about this display
        let known = DRIVERS.iter().any(|d| d.pci_vendor == gpu.pci_vendor);
        Err(error.filter(|_| known).unwrap_or_else(|| unsupported(&gpu)))
    }

    pub fn read(&self, offset: u8, buf: &mut [u8]) -> bool { self.0.read(offset, buf).is_ok() }
}

fn unsupported(gpu: &Gpu) -> String {
    format!("Claude cannot use this graphics card or its driver yet, but sending files still works: {}", gpu.name)
}

/// What each installed driver says about the card, for bug reports.
pub fn describe(device: &[u16; 32]) -> Vec<String> {
    DRIVERS.iter().map(|d| {
        let result = match d.load(device) {
            None => "not installed".into(),
            Some(Err(e)) => e,
            Some(Ok(reader)) => {
                let (start, mut good, mut code) = (std::time::Instant::now(), 0, 0);
                for _ in 0..20 {
                    match reader.read(0x80, &mut [0; 64]) { Ok(()) => good += 1, Err(e) => code = e }
                }
                let ms = start.elapsed().as_secs_f64() * 1000.0 / 20.0;
                format!("card found, {good}/20 reads, {ms:.1} ms each{}", if code != 0 { format!(", last error {code:#x}") } else { String::new() })
            }
        };
        format!("{}: {result}", d.name)
    }).collect()
}

impl Driver {
    /// None: this PC does not have the driver.
    fn load(&self, device: &[u16; 32]) -> Option<Opened> {
        let lib = unsafe { LoadLibraryExW(self.library, null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        (!lib.is_null()).then(|| {
            let get = |name: &CStr| unsafe { GetProcAddress(lib, name.as_ptr() as PCSTR) }.map_or(null_mut(), |f| f as P);
            (self.open)(&Library(&get), device)
        })
    }
}

/// The display's maker, product and name are in the first EDID block, which the phone never changes.
fn is_card(reader: &impl Reader) -> Result<bool, i32> {
    let mut name = [0; 64];
    reader.read(0x40, &mut name)?;
    if name.windows(12).any(|w| w.eq_ignore_ascii_case(b"MACROSILICON")) { return Ok(true); }
    let mut start = [0; 64];
    reader.read(0, &mut start)?;
    Ok(start[8..12] == CARD_ID)
}

/// Stand-ins for the drivers: output 0 has nothing connected, output 1 an ordinary monitor, output 2 the card.
#[cfg(test)]
mod tests {
    use super::*;

    pub const GOOD: usize = 2;

    pub fn edid() -> [u8; 256] {
        let mut e = std::array::from_fn(|i| i as u8);
        e[0x71..0x7D].copy_from_slice(b"MACROSILICON");
        e
    }

    /// Answers a read of `output` the way the hardware would.
    pub unsafe fn answer(output: usize, offset: usize, to: *mut u8, size: usize) -> bool {
        let e = if output == GOOD { edid() } else { [b'x'; 256] };
        if output == 0 || offset + size > 256 { return false; }
        unsafe { to.copy_from_nonoverlapping(e[offset..].as_ptr(), size) };
        true
    }

    pub fn check(opened: Opened) {
        let reader = opened.unwrap_or_else(|e| panic!("{e}"));
        for offset in [0, 0x80, 0xC0] {
            let mut b = [0; 64];
            reader.read(offset, &mut b).unwrap();
            assert_eq!(b, edid()[offset as usize..][..64]);
        }
    }

    #[test]
    fn card_with_another_name_is_found() {
        struct Fake([u8; 256]);
        impl Reader for Fake {
            fn read(&self, offset: u8, buf: &mut [u8]) -> Result<(), i32> {
                buf.copy_from_slice(&self.0[offset as usize..][..buf.len()]);
                Ok(())
            }
        }
        let mut e = [b'x'; 256];
        assert_eq!(is_card(&Fake(e)), Ok(false));
        e[8..12].copy_from_slice(&CARD_ID);
        assert_eq!(is_card(&Fake(e)), Ok(true));
    }

    #[test]
    fn old_driver_is_reported() {
        for d in &DRIVERS {
            let e = (d.open)(&Library(&|_| null_mut()), &[0; 32]).err().unwrap();
            assert!(e.starts_with("The graphics driver is too old: "), "{}: {e}", d.name);
        }
    }
}
