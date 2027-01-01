//! A plain English summary of this PC's hardware for bug reports. It holds no names, paths, keys or serial numbers.
use crate::{claude::ddc, display};
use std::fmt::Write;
use windows_sys::{Win32::System::Registry::*, core::{PCWSTR, w}};

fn registry(key: &str, value: PCWSTR) -> Option<String> {
    let key: Vec<u16> = key.encode_utf16().chain([0]).collect();
    let (mut text, mut size) = ([0u16; 256], 512);
    let e = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), value, RRF_RT_REG_SZ, std::ptr::null_mut(), text.as_mut_ptr() as _, &mut size) };
    (e == 0).then(|| display::text(&text).trim().to_string())
}

/// Takes about a second when the card is connected, because it times real reads.
pub fn build() -> String {
    let unknown = || "unknown".to_string();
    let mut r = format!("HDMI Data {} ({})\n", env!("CARGO_PKG_VERSION"), std::env::consts::ARCH);
    let build = registry(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", w!("CurrentBuildNumber")).unwrap_or_else(unknown);
    let cpu = registry(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", w!("ProcessorNameString")).unwrap_or_else(unknown);
    let _ = writeln!(r, "Windows build {build}\nCPU: {cpu}");
    for i in 0..32 {
        let key = format!(r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{i:04}");
        if let Some(name) = registry(&key, w!("DriverDesc")).filter(|n| !n.starts_with("Microsoft Remote")) {
            let _ = writeln!(r, "Graphics driver: {name}, {}", registry(&key, w!("DriverVersion")).unwrap_or_else(unknown));
        }
    }
    match display::find_card() {
        None => r += "Card's display: not found\n",
        Some(c) => {
            let gpu = display::gpu_of(&c.device);
            let _ = writeln!(r, "Card's display: {}x{} on {} ({:04X})", c.width, c.height, gpu.name, gpu.pci_vendor);
            for line in ddc::describe(&c.device) { let _ = writeln!(r, "{line}"); }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_hardware() {
        let r = super::build();
        println!("{r}"); // shown with --nocapture
        assert!(!r.contains("CPU: unknown") && !r.contains("build unknown"));
    }
}
