//! Finds the capture card's display and switches it to 640×480 while sending.
use hdmi_data_core::frame::{H, W};
use std::{mem::{size_of, zeroed}, ptr::null};
use windows_sys::Win32::{Devices::Display::*, Foundation::*, Graphics::Gdi::*};

#[derive(Clone, PartialEq)]
pub struct Card {
    /// GDI device name, for example \\.\DISPLAY3
    pub device: [u16; 32],
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

fn text(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())])
}

fn mode(device: &[u16; 32]) -> Option<DEVMODEW> {
    unsafe {
        let mut m: DEVMODEW = zeroed();
        m.dmSize = size_of::<DEVMODEW>() as u16;
        (EnumDisplaySettingsW(device.as_ptr(), ENUM_CURRENT_SETTINGS, &mut m) != 0).then_some(m)
    }
}

/// The active display named MACROSILICON (the capture card's chip).
pub fn find_card() -> Option<Card> {
    unsafe {
        let (mut np, mut nm) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != ERROR_SUCCESS {
            return None;
        }
        let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = vec![zeroed(); np as usize];
        let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = vec![zeroed(); nm as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), std::ptr::null_mut()) != ERROR_SUCCESS {
            return None;
        }
        for p in &paths[..np as usize] {
            let mut t: DISPLAYCONFIG_TARGET_DEVICE_NAME = zeroed();
            t.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            t.header.size = size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
            t.header.adapterId = p.targetInfo.adapterId;
            t.header.id = p.targetInfo.id;
            if DisplayConfigGetDeviceInfo(&mut t.header) != 0 || !text(&t.monitorFriendlyDeviceName).to_uppercase().contains("MACROSILICON") {
                continue;
            }
            let mut s: DISPLAYCONFIG_SOURCE_DEVICE_NAME = zeroed();
            s.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            s.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            s.header.adapterId = p.sourceInfo.adapterId;
            s.header.id = p.sourceInfo.id;
            if DisplayConfigGetDeviceInfo(&mut s.header) != 0 {
                continue;
            }
            let m = mode(&s.viewGdiDeviceName)?;
            let at = m.Anonymous1.Anonymous2.dmPosition;
            return Some(Card { device: s.viewGdiDeviceName, x: at.x, y: at.y, width: m.dmPelsWidth as i32, height: m.dmPelsHeight as i32 });
        }
        None
    }
}

/// Keeps the card at 640×480 60 Hz; restores the old mode when dropped.
pub struct ModeGuard([u16; 32]);

impl ModeGuard {
    pub fn set(card: &Card) -> Result<ModeGuard, String> {
        unsafe {
            let mut m = mode(&card.device).ok_or("Could not read the card's display mode")?;
            (m.dmPelsWidth, m.dmPelsHeight, m.dmDisplayFrequency) = (W as u32, H as u32, 60);
            m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
            // CDS_FULLSCREEN: temporary change, Windows reverts it if the program exits unexpectedly
            match ChangeDisplaySettingsExW(card.device.as_ptr(), &m, std::ptr::null_mut(), CDS_FULLSCREEN, null()) {
                DISP_CHANGE_SUCCESSFUL => Ok(ModeGuard(card.device)),
                _ => Err("Could not switch the card's display to 640×480".into()),
            }
        }
    }
}

impl Drop for ModeGuard {
    fn drop(&mut self) {
        unsafe { ChangeDisplaySettingsExW(self.0.as_ptr(), null(), std::ptr::null_mut(), CDS_FULLSCREEN, null()) };
    }
}
