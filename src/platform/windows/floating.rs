//! Screens and frames for the floating windows.

use super::*;

/// Whether the point, in egui points, is on any connected screen.
pub(super) fn on_a_monitor(point: Pos2, scale: f32) -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint};

    let point = POINT {
        x: (point.x * scale) as i32,
        y: (point.y * scale) as i32,
    };
    !unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONULL) }.is_invalid()
}

/// Whether the point is in the lower half of the screen it is on, which need not be
/// the main one.
pub(super) fn low_on_its_screen(point: Pos2, scale: f32) -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };

    let y = (point.y * scale) as i32;
    let point = POINT {
        x: (point.x * scale) as i32,
        y,
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
    unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool()
        && y > i32::midpoint(info.rcWork.top, info.rcWork.bottom)
}

/// Windows 11 draws a light border and rounded corners around every window, which shows
/// as a rectangle around the pill. Returns false while the window does not exist yet.
pub(crate) fn remove_frame(title: &str) -> bool {
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        DwmSetWindowAttribute,
    };
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};
    use windows::core::{HSTRING, PCWSTR};

    let title = HSTRING::from(title);
    let mut after = None;
    // Another program may have a window of the same name, so match the process too.
    while let Ok(hwnd) = unsafe { FindWindowExW(None, after, PCWSTR::null(), &title) } {
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process)) };
        if process == std::process::id() {
            let color = DWMWA_COLOR_NONE;
            let corners = DWMWCP_DONOTROUND;
            // Older Windows has neither attribute and draws no such border, so errors
            // are ignored.
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_BORDER_COLOR,
                    std::ptr::from_ref(&color).cast(),
                    size_of_val(&color) as u32,
                );
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    std::ptr::from_ref(&corners).cast(),
                    size_of_val(&corners) as u32,
                );
            }
            return true;
        }
        after = Some(hwnd);
    }
    false
}
