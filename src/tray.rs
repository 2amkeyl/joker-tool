use std::ffi::c_void;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    GetCursorPos, GetMessageW, GetSystemMetrics, HICON, HWND_MESSAGE, IMAGE_ICON, LR_DEFAULTCOLOR,
    LoadImageW, MF_STRING, MSG, PostMessageW, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON,
    SM_CYSMICON, SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow, TPM_BOTTOMALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
};
use windows::core::{PCWSTR, w};

const WM_TRAY: u32 = WM_APP + 1;
const WM_SYNC: u32 = WM_APP + 2;
const ICON_ID: u32 = 1;
const CMD_OPEN: usize = 1;
const CMD_QUIT: usize = 2;

static ENABLED: AtomicBool = AtomicBool::new(false);
static HIDDEN: AtomicBool = AtomicBool::new(false);
static ADDED: AtomicBool = AtomicBool::new(false);
static MAIN: AtomicIsize = AtomicIsize::new(0);
static MESSAGES: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static QUITTING: AtomicBool = AtomicBool::new(false);

fn handle(slot: &AtomicIsize) -> Option<HWND> {
    let value = slot.load(Ordering::SeqCst);
    (value != 0).then_some(HWND(value as *mut c_void))
}

pub fn set_window(hwnd: *mut c_void) {
    MAIN.store(hwnd as isize, Ordering::SeqCst);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::SeqCst)
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::SeqCst);
    if on {
        static THREAD: Once = Once::new();
        THREAD.call_once(|| {
            let _ = std::thread::Builder::new().name("tray".into()).spawn(run);
        });
    }
    if let Some(hwnd) = handle(&MESSAGES) {
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_SYNC, WPARAM(0), LPARAM(0));
        }
    }
    if !on {
        show();
    }
}

pub fn hide() -> bool {
    if !enabled() || !ADDED.load(Ordering::SeqCst) {
        return false;
    }
    let Some(hwnd) = handle(&MAIN) else {
        return false;
    };
    HIDDEN.store(true, Ordering::SeqCst);
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
    true
}

pub fn hidden() -> bool {
    HIDDEN.load(Ordering::SeqCst)
}

pub fn quitting() -> bool {
    QUITTING.load(Ordering::SeqCst)
}

pub fn bring_to_front() {
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    };
    let Some(hwnd) = handle(&MAIN) else {
        return;
    };
    HIDDEN.store(false, Ordering::SeqCst);
    unsafe {
        let show = if IsIconic(hwnd).as_bool() {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        let _ = ShowWindow(hwnd, show);
        let flags = SWP_NOMOVE | SWP_NOSIZE;
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
        let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
        let _ = SetForegroundWindow(hwnd);
    }
}

pub fn show() {
    if HIDDEN.load(Ordering::SeqCst) {
        raise();
    }
}

fn raise() {
    HIDDEN.store(false, Ordering::SeqCst);
    if let Some(hwnd) = handle(&MAIN) {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

fn quit() {
    QUITTING.store(true, Ordering::SeqCst);
    if let Some(hwnd) = handle(&MAIN) {
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn remove() {
    if let Some(hwnd) = handle(&MESSAGES)
        && ADDED.swap(false, Ordering::SeqCst)
    {
        unsafe {
            let data = icon_data(hwnd);
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

unsafe fn small_icon(module: HINSTANCE) -> HICON {
    let (cx, cy) = unsafe { (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON)) };
    unsafe {
        LoadImageW(
            Some(module),
            PCWSTR(std::ptr::without_provenance::<u16>(1)),
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR,
        )
    }
    .map(|image| HICON(image.0))
    .unwrap_or_default()
}

unsafe fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let module = unsafe { GetModuleHandleW(None) }
        .map(|m| HINSTANCE(m.0))
        .unwrap_or_default();
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: unsafe { small_icon(module) },
        ..Default::default()
    };
    for (slot, unit) in data.szTip.iter_mut().zip(wide("Joker Tool")) {
        *slot = unit;
    }
    data
}

unsafe fn sync(hwnd: HWND) {
    let want = ENABLED.load(Ordering::SeqCst);
    let have = ADDED.load(Ordering::SeqCst);
    let data = unsafe { icon_data(hwnd) };
    if want && !have {
        if unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
            ADDED.store(true, Ordering::SeqCst);
        }
    } else if !want && have {
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
        ADDED.store(false, Ordering::SeqCst);
    }
}

unsafe fn context_menu(hwnd: HWND) {
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };
    let open = wide(crate::tr!("tray-open"));
    let quit_label = wide(crate::tr!("tray-quit"));
    unsafe {
        let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN, PCWSTR(open.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, PCWSTR(quit_label.as_ptr()));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);

        let _ = SetForegroundWindow(hwnd);
        let picked = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            at.x,
            at.y,
            None,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        match picked.0 as usize {
            CMD_OPEN => raise(),
            CMD_QUIT => quit(),
            _ => {}
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar = TASKBAR_CREATED.load(Ordering::SeqCst);
    if taskbar != 0 && message == taskbar {
        ADDED.store(false, Ordering::SeqCst);
        unsafe { sync(hwnd) };
        return LRESULT(0);
    }
    match message {
        WM_TRAY => {
            match (lparam.0 as u32) & 0xFFFF {
                WM_LBUTTONUP => raise(),
                WM_RBUTTONUP | WM_CONTEXTMENU => unsafe { context_menu(hwnd) },
                _ => {}
            }
            LRESULT(0)
        }
        WM_SYNC => {
            unsafe { sync(hwnd) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn run() {
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return;
        };
        let instance = HINSTANCE(module.0);
        let class = w!("JokerToolTray");
        let window_class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&window_class) == 0 {
            return;
        }
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::SeqCst,
        );
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            w!("Joker Tool tray"),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance),
            None,
        ) else {
            return;
        };
        MESSAGES.store(hwnd.0 as isize, Ordering::SeqCst);
        sync(hwnd);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
