use std::path::Path;
use std::process::Command;

const AFTER_FLAG: &str = "--after=";

pub fn wait_for_predecessor() {
    let pid = std::env::args_os()
        .skip(1)
        .find_map(|a| a.to_str()?.strip_prefix(AFTER_FLAG)?.parse().ok());
    if let Some(pid) = pid {
        wait_for_exit(pid);
    }
}

pub fn start_after_exit(exe: &Path) -> bool {
    start_after_exit_with_args(exe, &[])
}

pub fn start_after_exit_with_args(exe: &Path, args: &[&str]) -> bool {
    let after = format!("{AFTER_FLAG}{}", std::process::id());
    spawn(Command::new(exe).arg(after).args(args))
}

fn wait_for_exit(pid: u32) {
    use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetProcessTimes, INFINITE, OpenProcess,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };

    unsafe {
        let started = |h: HANDLE| {
            let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
            let _ = GetProcessTimes(h, &mut created, &mut exited, &mut kernel, &mut user);
            (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime)
        };
        if let Ok(h) = OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            pid,
        ) {
            if started(h) <= started(GetCurrentProcess()) {
                let _ = WaitForSingleObject(h, INFINITE);
            }
            let _ = CloseHandle(h);
        }
    }
}

fn spawn(cmd: &mut Command) -> bool {
    cmd.stdin(std::process::Stdio::null());
    cmd.spawn()
        .inspect_err(|e| {
            log::warn!(
                "restart: couldn't start {}: {e}",
                cmd.get_program().display()
            )
        })
        .is_ok()
}
