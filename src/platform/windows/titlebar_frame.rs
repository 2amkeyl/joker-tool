//! Window frame handling behind the custom title bar.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
use windows::Win32::Graphics::Gdi::{
    BLACK_BRUSH, ClientToScreen, FillRect, GetMonitorInfoW, GetStockObject, GetWindowDC, HBRUSH,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, MonitorFromWindow, ReleaseDC,
    ScreenToClient,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetClientRect, GetWindowLongW, GetWindowRect, HTMAXBUTTON, IsZoomed, MINMAXINFO,
    NCCALCSIZE_PARAMS, STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SetWindowLongW, SetWindowPos, WINDOWPOS, WM_CANCELMODE, WM_CAPTURECHANGED,
    WM_DPICHANGED, WM_GETMINMAXINFO, WM_MOUSEMOVE, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCHITTEST,
    WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE,
    WM_NCPAINT, WM_SIZE, WM_STYLECHANGING, WM_WINDOWPOSCHANGING, WS_CAPTION,
};

static NO_CAPTION: AtomicBool = AtomicBool::new(false);

static SNAP_LAYOUTS: AtomicBool = AtomicBool::new(false);

struct SnapButton {
    rect: Option<RECT>,

    drawn: bool,
    hovered: bool,
    down: bool,
    clicked: bool,
    ctx: Option<egui::Context>,
}

static SNAP: Mutex<SnapButton> = Mutex::new(SnapButton {
    rect: None,
    drawn: false,
    hovered: false,
    down: false,
    clicked: false,
    ctx: None,
});

pub fn init(hwnd: *mut std::ffi::c_void, no_caption: bool) {
    let hwnd = HWND(hwnd);
    NO_CAPTION.store(no_caption, Ordering::Relaxed);
    SNAP_LAYOUTS.store(
        crate::backdrop::windows_build().is_some_and(|build| build >= 22000),
        Ordering::Relaxed,
    );

    unsafe {
        if !SetWindowSubclass(hwnd, Some(proc), 1, 0).as_bool() {
            log::warn!("title bar: couldn't subclass the window");
            return;
        }
        let _ = DwmExtendFrameIntoClientArea(
            hwnd,
            &MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 0,
                cyBottomHeight: 1,
            },
        );
        if no_caption {
            log::info!("title bar: window without the caption style");
            SetWindowLongW(
                hwnd,
                GWL_STYLE,
                GetWindowLongW(hwnd, GWL_STYLE) & !(WS_CAPTION.0 as i32),
            );
        }

        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

pub fn snap_forget() {
    let mut s = SNAP.lock().unwrap();
    s.rect = None;
    if !std::mem::take(&mut s.drawn) {
        (s.hovered, s.down, s.clicked) = (false, false, false);
    }
}

pub fn snap(ui: &egui::Ui, hit: egui::Rect) -> super::Snap {
    if !SNAP_LAYOUTS.load(Ordering::Relaxed) {
        return super::Snap::default();
    }
    let ctx = ui.ctx();
    let ppp = ctx.pixels_per_point();

    let px = |v: f32| (v * ppp).ceil() as i32;
    let mut s = SNAP.lock().unwrap();
    s.ctx.get_or_insert_with(|| ctx.clone());

    if !ctx.memory(|m| m.allows_interaction(ui.layer_id())) {
        s.clicked = false;
        return super::Snap::default();
    }
    s.rect = Some(RECT {
        left: px(hit.left()),
        top: px(hit.top()),
        right: px(hit.right()),
        bottom: px(hit.bottom()),
    });
    s.drawn = true;
    super::Snap {
        hovered: s.hovered,
        down: s.down,
        clicked: std::mem::take(&mut s.clicked),
    }
}

fn snap_message(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    let on_button = wparam.0 == HTMAXBUTTON as usize;
    let mut s = SNAP.lock().unwrap();
    let before = (s.hovered, s.down);
    let result = match msg {
        WM_NCHITTEST => {
            let r = s.rect?;

            let mut p = POINT {
                x: lparam.0 as i16 as i32,
                y: (lparam.0 >> 16) as i16 as i32,
            };

            let inside = unsafe { ScreenToClient(hwnd, &mut p) }.as_bool()
                && p.x >= r.left
                && p.x < r.right
                && p.y >= r.top
                && p.y < r.bottom;
            return inside.then_some(LRESULT(HTMAXBUTTON as isize));
        }
        WM_NCMOUSEMOVE if on_button => {
            if !s.hovered {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE | TME_NONCLIENT,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };

                let _ = unsafe { TrackMouseEvent(&mut track) };
            }
            s.hovered = true;

            None
        }

        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if on_button => {
            (s.hovered, s.down) = (true, true);
            Some(LRESULT(0))
        }
        WM_NCLBUTTONUP if on_button => {
            s.clicked |= std::mem::take(&mut s.down);
            Some(LRESULT(0))
        }

        WM_SIZE | WM_DPICHANGED => {
            s.rect = None;
            return None;
        }

        WM_NCMOUSEMOVE | WM_NCMOUSELEAVE | WM_MOUSEMOVE | WM_CANCELMODE | WM_CAPTURECHANGED => {
            (s.hovered, s.down) = (false, false);
            None
        }
        _ => return None,
    };
    if ((s.hovered, s.down) != before || s.clicked)
        && let Some(ctx) = &s.ctx
    {
        ctx.request_repaint();
    }
    result
}

fn clear_edge(hwnd: HWND) {
    if !crate::backdrop::shows() {
        return;
    }

    unsafe {
        if !IsZoomed(hwnd).as_bool() {
            return;
        }
        let (mut outer, mut client, mut origin) =
            (RECT::default(), RECT::default(), POINT::default());
        if GetWindowRect(hwnd, &mut outer).is_err()
            || GetClientRect(hwnd, &mut client).is_err()
            || !ClientToScreen(hwnd, &mut origin).as_bool()
        {
            return;
        }
        let dc = GetWindowDC(Some(hwnd));
        if dc.is_invalid() {
            return;
        }
        let x = origin.x - outer.left;
        let y = origin.y - outer.top + client.bottom;
        let line = RECT {
            left: x,
            top: y,
            right: x + client.right,
            bottom: y + 1,
        };
        FillRect(dc, &line, HBRUSH(GetStockObject(BLACK_BRUSH).0));
        ReleaseDC(Some(hwnd), dc);
    }
}

unsafe extern "system" fn proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        if SNAP_LAYOUTS.load(Ordering::Relaxed)
            && let Some(result) = snap_message(hwnd, msg, wparam, lparam)
        {
            return result;
        }
        if msg == WM_STYLECHANGING
            && wparam.0 as i32 == GWL_STYLE.0
            && NO_CAPTION.load(Ordering::Relaxed)
        {
            (*(lparam.0 as *mut STYLESTRUCT)).styleNew &= !WS_CAPTION.0;
        }

        if NO_CAPTION.load(Ordering::Relaxed) {
            if msg == WM_GETMINMAXINFO {
                let result = DefSubclassProc(hwnd, msg, wparam, lparam);
                to_work_area(hwnd, &mut *(lparam.0 as *mut MINMAXINFO));
                return result;
            }
            if msg == WM_WINDOWPOSCHANGING {
                let result = DefSubclassProc(hwnd, msg, wparam, lparam);
                let pos = &mut *(lparam.0 as *mut WINDOWPOS);
                if IsZoomed(hwnd).as_bool() && !pos.flags.contains(SWP_NOSIZE) {
                    keep_to_work_area(hwnd, pos);
                }
                return result;
            }

            if msg == WM_NCACTIVATE {
                DefSubclassProc(hwnd, msg, wparam, LPARAM(-1));
                return LRESULT(1);
            }
            if msg == WM_NCPAINT {
                clear_edge(hwnd);
                return LRESULT(1);
            }
        }
        if msg != WM_NCCALCSIZE || wparam.0 == 0 {
            let result = DefSubclassProc(hwnd, msg, wparam, lparam);
            if msg == WM_NCPAINT {
                clear_edge(hwnd);
            }
            return result;
        }
        let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
        let proposed = params.rgrc[0];
        let result = DefSubclassProc(hwnd, msg, wparam, lparam);

        let r = params.rgrc[0];
        if (r.left, r.right, r.top, r.bottom)
            == (
                proposed.left,
                proposed.right,
                proposed.top + 1,
                proposed.bottom + 1,
            )
        {
            params.rgrc[0] = proposed;
        }

        if IsZoomed(hwnd).as_bool() {
            if crate::backdrop::active() != crate::backdrop::Backdrop::None {
                params.rgrc[0].bottom -= 1;
            } else if fills_monitor(&params.rgrc[0]) {
                params.rgrc[0].bottom += 1;
            }
        }
        result
    }
}

fn to_work_area(hwnd: HWND, mm: &mut MINMAXINFO) {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };

    if !unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) }
        .as_bool()
    {
        return;
    }
    let (m, w) = (info.rcMonitor, info.rcWork);
    mm.ptMaxPosition = POINT {
        x: w.left - m.left,
        y: w.top - m.top,
    };
    mm.ptMaxSize = POINT {
        x: w.right - w.left,
        y: w.bottom - w.top,
    };
}

fn keep_to_work_area(hwnd: HWND, pos: &mut WINDOWPOS) {
    let r = RECT {
        left: pos.x,
        top: pos.y,
        right: pos.x + pos.cx,
        bottom: pos.y + pos.cy,
    };

    let monitor = unsafe {
        if pos.flags.contains(SWP_NOMOVE) {
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST)
        }
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };

    if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        fit(pos, info.rcWork);
    }
}

fn fit(pos: &mut WINDOWPOS, w: RECT) {
    let (cx, cy) = (w.right - w.left, w.bottom - w.top);
    if pos.cx <= cx && pos.cy <= cy {
        return;
    }
    if pos.flags.contains(SWP_NOMOVE) {
        (pos.cx, pos.cy) = (pos.cx.min(cx), pos.cy.min(cy));
    } else {
        (pos.x, pos.y, pos.cx, pos.cy) = (w.left, w.top, cx, cy);
    }
}

fn fills_monitor(r: &RECT) -> bool {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };

    if !unsafe { GetMonitorInfoW(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST), &mut info) }
        .as_bool()
    {
        return false;
    }
    let m = info.rcMonitor;
    r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
}

#[cfg(test)]
mod tests {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{SWP_NOMOVE, SWP_NOZORDER, WINDOWPOS};

    use super::fit;

    const WORK: RECT = RECT {
        left: 0,
        top: -1440,
        right: 2560,
        bottom: -48,
    };

    #[test]
    fn maximized_on_a_bigger_monitor_stays_on_its_work_area() {
        let mut pos = WINDOWPOS {
            x: 0,
            y: -1440,
            cx: 3200,
            cy: 1752,
            flags: SWP_NOZORDER,
            ..Default::default()
        };
        fit(&mut pos, WORK);
        assert_eq!((pos.x, pos.y, pos.cx, pos.cy), (0, -1440, 2560, 1392));
        assert_eq!(pos.flags, SWP_NOZORDER);
    }

    #[test]
    fn a_resize_alone_stays_where_it_is() {
        let mut pos = WINDOWPOS {
            x: 0,
            y: 0,
            cx: 4000,
            cy: 1000,
            flags: SWP_NOZORDER | SWP_NOMOVE,
            ..Default::default()
        };
        fit(&mut pos, WORK);
        assert_eq!((pos.x, pos.y, pos.cx, pos.cy), (0, 0, 2560, 1000));
        assert_eq!(pos.flags, SWP_NOZORDER | SWP_NOMOVE);
    }

    #[test]
    fn within_the_work_area_is_left_alone() {
        let mut pos = WINDOWPOS {
            x: 0,
            y: -1440,
            cx: 2560,
            cy: 1392,
            flags: SWP_NOZORDER,
            ..Default::default()
        };
        fit(&mut pos, WORK);
        assert_eq!((pos.x, pos.y, pos.cx, pos.cy), (0, -1440, 2560, 1392));
    }
}
