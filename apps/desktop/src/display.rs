//! Finds the capture card's display and switches it to 640×480 while sending.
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

pub fn text(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())])
}

fn mode(device: &[u16; 32]) -> Option<DEVMODEW> {
    unsafe {
        let mut m: DEVMODEW = zeroed();
        m.dmSize = size_of::<DEVMODEW>() as u16;
        (EnumDisplaySettingsW(device.as_ptr(), ENUM_CURRENT_SETTINGS, &mut m) != 0).then_some(m)
    }
}

pub struct Gpu { pub name: String, pub pci_vendor: u32 }

/// The graphics card that drives a display. The vendor is 0 if Windows does not say.
pub fn gpu_of(device: &[u16; 32]) -> Gpu {
    unsafe {
        let mut d: DISPLAY_DEVICEW = zeroed();
        d.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        let mut i = 0;
        while EnumDisplayDevicesW(null(), i, &mut d, 0) != 0 {
            if text(&d.DeviceName) == text(device) {
                // For example PCI\\VEN_10DE&DEV_2C02&SUBSYS_...
                let vendor = text(&d.DeviceID).split_once("VEN_").and_then(|(_, v)| u32::from_str_radix(v.get(..4)?, 16).ok());
                return Gpu { name: text(&d.DeviceString), pci_vendor: vendor.unwrap_or(0) };
            }
            i += 1;
        }
        Gpu { name: "?".into(), pci_vendor: 0 }
    }
}

/// Bytes 8 to 11 of the EDID (maker HJW, product 2130) on cards sold under another name, such as "HDMI TO USB" (MS2130) or "HD TO USB" (MS2130S).
/// That name alone is not enough: cards with other chips may use it too.
pub const CARD_ID: [u8; 4] = [0x21, 0x57, 0x30, 0x21];

/// Whether a display is the capture card, from its name and the maker and product bytes of its EDID.
pub fn is_card(name: &str, id: [u8; 4]) -> bool {
    name.to_uppercase().contains("MACROSILICON") || id == CARD_ID
}

/// The active display that is the capture card.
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
            if DisplayConfigGetDeviceInfo(&mut t.header) != 0 {
                continue;
            }
            let ([a, b], [c, d]) = (t.edidManufactureId.to_le_bytes(), t.edidProductCodeId.to_le_bytes());
            if !is_card(&text(&t.monitorFriendlyDeviceName), [a, b, c, d]) {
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

/// Changes the card's mode and returns the previous one as [width, height, refresh rate].
///
/// Every mode change makes the graphics driver restart all displays, so screens go black for a moment.
/// The mode is therefore saved in Windows: the card comes back with it and needs no further change.
pub fn set_mode(card: &Card, [width, height, rate]: [u32; 3]) -> Result<[u32; 3], String> {
    unsafe {
        let mut m = mode(&card.device).ok_or("Could not read the card's display mode")?;
        let old = [m.dmPelsWidth, m.dmPelsHeight, m.dmDisplayFrequency];
        (m.dmPelsWidth, m.dmPelsHeight, m.dmDisplayFrequency) = (width, height, rate);
        m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
        match ChangeDisplaySettingsExW(card.device.as_ptr(), &m, std::ptr::null_mut(), CDS_UPDATEREGISTRY, null()) {
            DISP_CHANGE_SUCCESSFUL => Ok(old),
            _ => Err("Could not switch the card's display to 640×480".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_the_card() {
        assert!(is_card("MACROSILICON", [0; 4]));
        assert!(is_card("HDMI TO USB", CARD_ID));
        assert!(is_card("HD TO USB", CARD_ID)); // MS2130S
        assert!(!is_card("HDMI TO USB", [0x21, 0x57, 0x09, 0x21]));
        assert!(!is_card("DELL U2724DE", [0x10, 0xAC, 0xDF, 0x42]));
    }
}
