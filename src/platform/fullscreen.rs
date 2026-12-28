pub fn set_hwnd(hwnd: *mut std::ffi::c_void) {
    imp::init(hwnd as usize);
}

pub fn set(on: bool) -> bool {
    imp::set(on)
}

pub fn work_area() -> Option<egui::Rect> {
    imp::work_area()
}

pub fn refresh_rate() -> Option<f64> {
    imp::refresh_rate()
}

pub fn set_drag(start: impl Fn() -> bool + Send + Sync + 'static) {
    imp::set_drag(Box::new(start));
}

pub fn start_drag(from: (i32, i32)) -> bool {
    imp::start_drag(from)
}

mod imp {
    use std::sync::{Mutex, OnceLock};

    use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW,
        MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromWindow, RDW_ALLCHILDREN,
        RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWL_STYLE, GetWindowLongW, GetWindowPlacement, IsZoomed, SW_RESTORE,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        SendMessageW, SetWindowLongW, SetWindowPlacement, SetWindowPos, ShowWindow,
        WINDOWPLACEMENT, WM_SETREDRAW, WS_CAPTION, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME,
        WS_EX_STATICEDGE, WS_EX_WINDOWEDGE, WS_MAXIMIZE, WS_THICKFRAME,
    };
    use windows::core::PCWSTR;

    static WINDOW: OnceLock<usize> = OnceLock::new();

    struct Saved {
        style: i32,
        ex_style: i32,
        placement: WINDOWPLACEMENT,
    }

    unsafe impl Send for Saved {}

    static SAVED: Mutex<Option<Saved>> = Mutex::new(None);

    pub fn init(hwnd: usize) {
        let _ = WINDOW.set(hwnd);
    }

    pub fn work_area() -> Option<egui::Rect> {
        let &h = WINDOW.get()?;
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };

        unsafe {
            GetMonitorInfoW(
                MonitorFromWindow(HWND(h as *mut _), MONITOR_DEFAULTTONEAREST),
                &mut info,
            )
        }
        .as_bool()
        .then(|| {
            let r = info.rcWork;
            egui::Rect::from_min_max(
                egui::pos2(r.left as f32, r.top as f32),
                egui::pos2(r.right as f32, r.bottom as f32),
            )
        })
    }

    static DRAG: OnceLock<Box<dyn Fn() -> bool + Send + Sync>> = OnceLock::new();

    pub fn set_drag(start: Box<dyn Fn() -> bool + Send + Sync>) {
        let _ = DRAG.set(start);
    }

    pub fn start_drag((x, y): (i32, i32)) -> bool {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::Graphics::Gdi::ClientToScreen;
        use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};
        let (Some(&h), Some(start)) = (WINDOW.get(), DRAG.get()) else {
            return false;
        };
        let hwnd = HWND(h as *mut _);
        let (mut pressed, mut cursor, mut r) = (POINT { x, y }, POINT::default(), RECT::default());

        unsafe {
            if !ClientToScreen(hwnd, &mut pressed).as_bool()
                || GetCursorPos(&mut cursor).is_err()
                || GetWindowRect(hwnd, &mut r).is_err()
            {
                return false;
            }

            if !start() {
                return false;
            }
            if !IsZoomed(hwnd).as_bool() {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left + cursor.x - pressed.x,
                    r.top + cursor.y - pressed.y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        true
    }

    pub fn refresh_rate() -> Option<f64> {
        let &h = WINDOW.get()?;
        let mut info = MONITORINFOEXW {
            monitorInfo: MONITORINFO {
                cbSize: size_of::<MONITORINFOEXW>() as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };

        unsafe {
            GetMonitorInfoW(
                MonitorFromWindow(HWND(h as *mut _), MONITOR_DEFAULTTONEAREST),
                (&raw mut info).cast(),
            )
            .ok()
            .ok()?;
            EnumDisplaySettingsW(
                PCWSTR(info.szDevice.as_ptr()),
                ENUM_CURRENT_SETTINGS,
                &mut mode,
            )
            .ok()
            .ok()?;
        }

        (mode.dmDisplayFrequency > 1).then_some(mode.dmDisplayFrequency as f64)
    }

    pub fn set(on: bool) -> bool {
        let Some(&h) = WINDOW.get() else { return false };
        let hwnd = HWND(h as *mut _);
        let mut saved = SAVED.lock().unwrap();
        if on == saved.is_some() {
            return true;
        }

        unsafe {
            SendMessageW(hwnd, WM_SETREDRAW, Some(WPARAM(0)), None);
            if on {
                let style = GetWindowLongW(hwnd, GWL_STYLE);
                let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
                let mut placement = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                let _ = GetWindowPlacement(hwnd, &mut placement);
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let _ =
                    GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info);
                let r = info.rcMonitor;

                if IsZoomed(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                SetWindowLongW(
                    hwnd,
                    GWL_STYLE,
                    style & !((WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZE).0 as i32),
                );
                let edges =
                    WS_EX_DLGMODALFRAME | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_STATICEDGE;
                SetWindowLongW(hwnd, GWL_EXSTYLE, ex_style & !(edges.0 as i32));

                let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOCOPYBITS;
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top + 1,
                    flags,
                );
                *saved = Some(Saved {
                    style,
                    ex_style,
                    placement,
                });
            } else if let Some(s) = saved.take() {
                SetWindowLongW(hwnd, GWL_STYLE, s.style);
                SetWindowLongW(hwnd, GWL_EXSTYLE, s.ex_style);
                let _ = SetWindowPlacement(hwnd, &s.placement);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            SendMessageW(hwnd, WM_SETREDRAW, Some(WPARAM(1)), Some(LPARAM(0)));
            let _ = RedrawWindow(
                Some(hwnd),
                None,
                None,
                RDW_ERASE | RDW_FRAME | RDW_INVALIDATE | RDW_ALLCHILDREN,
            );
        }
        true
    }
}
