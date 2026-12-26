//! Writes crashes that are not Rust panics, such as a bad memory access in a driver or
//! a stack overflow, to the log. Without this the app just disappears.

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, SetUnhandledExceptionFilter};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows::Win32::System::Threading::SetThreadStackGuarantee;
use windows::core::PCWSTR;

/// Lets Windows carry on as it would have, so its own crash report is still made.
const CONTINUE_SEARCH: i32 = 0;

pub fn install() {
    let mut reserve = 64 * 1024;
    // SAFETY: both calls only set how this process handles a crash.
    unsafe {
        // Leaves the main thread room to report its own stack overflow.
        let _ = SetThreadStackGuarantee(&mut reserve);
        SetUnhandledExceptionFilter(Some(report));
    }
}

unsafe extern "system" fn report(info: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows passes pointers that are valid for the length of this call.
    let Some(record) = (unsafe { info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) }) else {
        return CONTINUE_SEARCH;
    };
    let address = record.ExceptionAddress;
    let mut module = HMODULE::default();
    let mut name = [0u16; 260];
    let flags =
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    // SAFETY: with these flags the "name" is read as an address, and no reference to
    // the module is taken.
    let length = unsafe {
        if GetModuleHandleExW(flags, PCWSTR(address.cast()), &mut module).is_ok() {
            GetModuleFileNameW(Some(module), &mut name) as usize
        } else {
            0
        }
    };
    log::error!(
        "crash: code {:#010x} at offset {:#x} in {}",
        record.ExceptionCode.0,
        (address as usize).wrapping_sub(module.0 as usize),
        String::from_utf16_lossy(&name[..length.min(name.len())])
    );
    log::logger().flush();
    CONTINUE_SEARCH
}
