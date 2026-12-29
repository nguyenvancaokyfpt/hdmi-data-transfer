//! Allows a single running copy: two would fight over the card's display.
use std::path::PathBuf;
use windows_sys::Win32::{Foundation::{ERROR_ALREADY_EXISTS, GetLastError}, System::Threading::CreateMutexW, UI::WindowsAndMessaging::{FindWindowW, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow}};
use windows_sys::w;

fn inbox() -> PathBuf { crate::claude::folder().join("open.txt") }

/// True for the first copy. Otherwise hands the files to the running copy and brings its window forward.
pub fn claim(files: &[PathBuf]) -> bool {
    unsafe {
        CreateMutexW(std::ptr::null(), 1, w!("Local\\HdmiDataSingleInstance")); // held until exit
        if GetLastError() != ERROR_ALREADY_EXISTS {
            let _ = std::fs::remove_file(inbox());
            return true;
        }
        if !files.is_empty() {
            let list: Vec<String> = files.iter().map(|f| std::path::absolute(f).unwrap_or(f.clone()).to_string_lossy().into_owned()).collect();
            let _ = std::fs::create_dir_all(crate::claude::folder()).and_then(|_| std::fs::write(inbox(), list.join("\n")));
        }
        let h = FindWindowW(std::ptr::null(), w!("HDMI Data"));
        if !h.is_null() {
            if IsIconic(h) != 0 { ShowWindow(h, SW_RESTORE); }
            SetForegroundWindow(h);
        }
        false
    }
}

/// Files handed over by a later launch.
pub fn take() -> Vec<PathBuf> {
    let Ok(s) = std::fs::read_to_string(inbox()) else { return vec![] };
    let _ = std::fs::remove_file(inbox());
    s.lines().map(PathBuf::from).collect()
}
