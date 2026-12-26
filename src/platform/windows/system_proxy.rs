//! The proxy set in Windows.

pub(super) fn windows_proxy() -> Option<(bool, String)> {
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
    };
    use windows::core::w;
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings");

    unsafe {
        let mut enabled = 0u32;
        let mut size = 4u32;
        let ok = RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            w!("ProxyEnable"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut enabled as *mut u32 as *mut _),
            Some(&mut size),
        );
        if ok.is_err() {
            return Some((false, String::new()));
        }
        let mut buf = [0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        let ok = RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            w!("ProxyServer"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        );
        let server = if ok.is_ok() {
            String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)])
        } else {
            String::new()
        };
        Some((enabled != 0, server))
    }
}
