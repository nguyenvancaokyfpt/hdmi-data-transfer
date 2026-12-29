//! OpenGL window that covers the card's display and changes frames in step with 60 Hz.
use crate::display::{Card, ModeGuard};
use hdmi_data_core::frame::{H, W};
use std::sync::Mutex;
use std::{mem::{size_of, zeroed}, ptr::{null, null_mut}, time::{Duration, Instant}};
use windows_sys::Wdk::Graphics::Direct3D::*;
use windows_sys::Win32::{Foundation::*, Graphics::{Gdi::*, OpenGL::*}, System::{LibraryLoader::GetModuleHandleW, Power::*, Threading::*}, UI::{HiDpi::*, WindowsAndMessaging::*}};
use windows_sys::w;

/// Frames are pushed this long after vblank to avoid racing the Windows compositor.
const SETTLE: Duration = Duration::from_millis(6);

/// The card stays at 640×480 while the app is open, because it needs seconds to lock on after every mode change.
static MODE: Mutex<Option<(ModeGuard, Instant)>> = Mutex::new(None);
/// Measured: about 4.5 seconds from the mode change until the phone reads its first frame.
const RELOCK: Duration = Duration::from_millis(5500);

/// Switches the card to transfer mode if needed. Safe to call repeatedly.
pub fn use_card_mode(card: &Card) -> Result<(), String> {
    if (card.width, card.height) != (W as i32, H as i32) {
        let mut mode = MODE.lock().unwrap();
        *mode = None;
        *mode = Some((ModeGuard::set(card)?, Instant::now()));
    }
    Ok(())
}

pub fn wait_for_relock(stop: impl Fn() -> bool) {
    let changed = MODE.lock().unwrap().as_ref().map(|m| m.1);
    while changed.is_some_and(|t| t.elapsed() < RELOCK) && !stop() {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Returns the card's display to its previous resolution.
pub fn restore_card_mode() {
    *MODE.lock().unwrap() = None;
}

pub struct Screen { hwnd: HWND, dc: HDC, gl: HGLRC, vblank: D3DKMT_WAITFORVERTICALBLANKEVENT }

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_SETCURSOR => { SetCursor(null_mut()); 1 }
            WM_CLOSE => 0, // closed only from the main window
            WM_ERASEBKGND => 1,
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

impl Screen {
    pub fn open(card: &Card) -> Result<Screen, String> {
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
            let class = w!("HdmiDataOutput");
            let inst = GetModuleHandleW(null());
            let mut wc: WNDCLASSW = zeroed();
            (wc.style, wc.lpfnWndProc, wc.hInstance, wc.lpszClassName) = (CS_OWNDC, Some(proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT), inst, class);
            RegisterClassW(&wc); // later calls fail with "already exists", which is fine
            let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class, w!("HDMI Data output"), WS_POPUP,
                card.x, card.y, W as i32, H as i32, null_mut(), null_mut(), inst, null());
            if hwnd.is_null() { return Err("Could not create the output window".into()); }
            let mut s = Screen { hwnd, dc: GetDC(hwnd), gl: null_mut(), vblank: zeroed() };
            let mut pf: PIXELFORMATDESCRIPTOR = zeroed();
            (pf.nSize, pf.nVersion, pf.cColorBits) = (size_of::<PIXELFORMATDESCRIPTOR>() as u16, 1, 24);
            pf.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
            if SetPixelFormat(s.dc, ChoosePixelFormat(s.dc, &pf), &pf) == 0 { return Err("The graphics card does not support OpenGL".into()); }
            s.gl = wglCreateContext(s.dc);
            if s.gl.is_null() || wglMakeCurrent(s.dc, s.gl) == 0 { return Err("Could not initialise OpenGL".into()); }
            // Keep time with the card's display ourselves; OpenGL vsync may follow another monitor
            if let Some(f) = wglGetProcAddress(c"wglSwapIntervalEXT".as_ptr() as _) {
                std::mem::transmute::<_, extern "system" fn(i32) -> i32>(f)(0);
            }
            let mut a: D3DKMT_OPENADAPTERFROMGDIDISPLAYNAME = zeroed();
            a.DeviceName = card.device;
            if D3DKMTOpenAdapterFromGdiDisplayName(&mut a) != 0 { return Err("Could not read the card's refresh timing".into()); }
            (s.vblank.hAdapter, s.vblank.VidPnSourceId) = (a.hAdapter, a.VidPnSourceId);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            glDisable(GL_DITHER);
            Ok(s)
        }
    }

    pub fn show(&self, px: &[u8]) -> Result<(), String> {
        assert_eq!(px.len(), W * H * 3);
        unsafe {
            let mut m: MSG = zeroed();
            while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&m);
            }
            glRasterPos2f(-1.0, 1.0);
            glPixelZoom(1.0, -1.0);
            glDrawPixels(W as i32, H as i32, GL_RGB, GL_UNSIGNED_BYTE, px.as_ptr() as _);
            glFinish();
            if D3DKMTWaitForVerticalBlankEvent(&self.vblank) != 0 { return Err("Lost the HDMI card's signal".into()); }
            let at = Instant::now() + SETTLE;
            std::thread::sleep(SETTLE - Duration::from_millis(2));
            while Instant::now() < at { std::hint::spin_loop(); }
            SwapBuffers(self.dc);
            glFinish();
        }
        Ok(())
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        unsafe {
            wglMakeCurrent(null_mut(), null_mut());
            if !self.gl.is_null() { wglDeleteContext(self.gl); }
            if self.vblank.hAdapter != 0 { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.vblank.hAdapter }); }
            ReleaseDC(self.hwnd, self.dc);
            DestroyWindow(self.hwnd);
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
}
