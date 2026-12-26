//! Windows 11 window backdrops.

use super::*;

pub fn windows_build() -> Option<u32> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::w;
    let mut buf = [0u16; 16];
    let mut size = std::mem::size_of_val(&buf) as u32;

    let read = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    if read.is_err() {
        return None;
    }
    String::from_utf16_lossy(&buf[..len]).parse().ok()
}

pub fn prepare(hwnd: *mut std::ffi::c_void) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::SetWindowSubclass;
    if active() != Backdrop::None {
        WINDOW.store(hwnd, std::sync::atomic::Ordering::Relaxed);

        if !unsafe { SetWindowSubclass(HWND(hwnd), Some(settings_changed), 0, 0) }.as_bool() {
            log::warn!("backdrop: couldn't subclass the window");
        }
    }
}

pub(super) static WINDOW: std::sync::atomic::AtomicPtr<std::ffi::c_void> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

pub(super) static LAST: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(u8::MAX);

pub fn follow(show: bool, light: bool) {
    use std::sync::atomic::Ordering;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmGetWindowAttribute};
    let hwnd = HWND(WINDOW.load(Ordering::Relaxed));
    if hwnd.0.is_null() {
        return;
    }

    let mut now = windows::core::BOOL::default();

    let read = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &mut now as *mut _ as *mut _,
            std::mem::size_of_val(&now) as u32,
        )
    };
    let kept = read.is_err() || now.as_bool() != light;
    let state = show as u8 | (light as u8) << 1;
    if LAST.swap(state, Ordering::Relaxed) != state || !kept {
        apply(hwnd, state);
    }
}

pub(super) unsafe extern "system" fn settings_changed(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _: usize,
    _: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::WM_SETTINGCHANGE;

    let result = unsafe { windows::Win32::UI::Shell::DefSubclassProc(hwnd, msg, wparam, lparam) };
    let last = LAST.load(std::sync::atomic::Ordering::Relaxed);
    if msg == WM_SETTINGCHANGE && last != u8::MAX {
        apply(hwnd, last);
    }
    result
}

pub(super) fn apply(hwnd: windows::Win32::Foundation::HWND, state: u8) {
    use windows::Win32::Graphics::Dwm::{
        DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW,
        DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DwmSetWindowAttribute,
    };
    let (show, light) = (state & 1 != 0, state & 2 != 0);
    let kind: DWM_SYSTEMBACKDROP_TYPE = match active() {
        _ if !show => DWMSBT_NONE,
        Backdrop::None => return,
        Backdrop::Mica => DWMSBT_MAINWINDOW,
        Backdrop::MicaAlt => DWMSBT_TABBEDWINDOW,
        Backdrop::Acrylic => DWMSBT_TRANSIENTWINDOW,
    };
    let dark = windows::core::BOOL::from(!light);

    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const _,
            std::mem::size_of_val(&dark) as u32,
        );
        if let Err(e) = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &kind as *const _ as *const _,
            std::mem::size_of_val(&kind) as u32,
        ) {
            log::warn!("backdrop: {e}");
        }
    }
}
