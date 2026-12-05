use std::sync::atomic::{AtomicBool, Ordering};

static SHOW: AtomicBool = AtomicBool::new(false);

const SHOW_MSG: &str = "show";

const HERE_MSG: &str = "here";

const RELAUNCH_FLAG: &str = "--relaunch";

pub fn take_show() -> bool {
    SHOW.swap(false, Ordering::Relaxed)
}

pub fn forward_show() -> bool {
    if std::env::args_os().any(|a| a == RELAUNCH_FLAG) {
        return false;
    }

    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    forward_to_running(if crate::autostart::launched() {
        HERE_MSG
    } else {
        SHOW_MSG
    })
}

fn pipe_name() -> String {
    let user: String = std::env::var("USERNAME")
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!(r"\\.\pipe\Joker Tool-instance-{user}{}", profile_suffix())
}

fn profile_suffix() -> String {
    match std::env::var_os("YTM_DATA_DIR") {
        Some(dir) => {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            dir.hash(&mut h);
            format!("-{:016x}", h.finish())
        }
        None => String::new(),
    }
}

fn forward_to_running(message: &str) -> bool {
    use std::io::Write;

    let name = pipe_name();

    for _ in 0..20 {
        match std::fs::OpenOptions::new().write(true).open(&name) {
            Ok(mut pipe) => {
                return pipe
                    .write_all(format!("{message}\n").as_bytes())
                    .and_then(|_| pipe.flush())
                    .is_ok();
            }

            Err(e) if e.raw_os_error() == Some(231) => {
                std::thread::sleep(std::time::Duration::from_millis(50))
            }

            Err(_) => return false,
        }
    }
    false
}

struct Pipe(windows::Win32::Foundation::HANDLE);

unsafe impl Send for Pipe {}
impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

pub fn listen(wake: impl Fn() + Send + 'static) {
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
    use windows::Win32::System::Pipes::{
        CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    };
    use windows::core::HSTRING;

    let name = pipe_name();
    let handle = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(name.as_str()),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            512,
            0,
            None,
        )
    };
    if handle.is_invalid() {
        log::info!(
            "instance pipe not served by this instance: {}",
            windows::core::Error::from_thread()
        );
        return;
    }
    let pipe = Pipe(handle);
    let spawned = std::thread::Builder::new()
        .name("deeplink".into())
        .spawn(move || serve(pipe, wake));
    if let Err(e) = spawned {
        log::warn!("instance listener: {e}");
    }
}

fn serve(pipe: Pipe, wake: impl Fn()) {
    use windows::Win32::Foundation::ERROR_PIPE_CONNECTED;
    use windows::Win32::Storage::FileSystem::ReadFile;
    use windows::Win32::System::Pipes::{ConnectNamedPipe, DisconnectNamedPipe};

    loop {
        let connected = unsafe { ConnectNamedPipe(pipe.0, None) };
        if let Err(e) = connected
            && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
        {
            log::warn!("instance pipe: {e}");
            std::thread::sleep(std::time::Duration::from_millis(200));
            continue;
        }
        let mut msg = Vec::new();
        let mut buf = [0u8; 64];
        loop {
            let mut n = 0u32;
            let ok = unsafe { ReadFile(pipe.0, Some(&mut buf), Some(&mut n), None) };
            if ok.is_err() || n == 0 {
                break;
            }
            msg.extend_from_slice(&buf[..n as usize]);
            if msg.len() > 256 {
                break;
            }
        }
        unsafe {
            let _ = DisconnectNamedPipe(pipe.0);
        }
        let msg = String::from_utf8_lossy(&msg);
        if msg.trim() == SHOW_MSG {
            log::info!("another launch asked for the window");
            SHOW.store(true, Ordering::Relaxed);
            wake();
        }
    }
}
