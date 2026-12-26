pub const FLAG: &str = "--autostart";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Start {
    #[default]
    Off,
    Window,
    Minimized,
}

impl Start {
    pub const ALL: [Self; 3] = [Self::Off, Self::Window, Self::Minimized];
    pub fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Window => "window",
            Self::Minimized => "minimized",
        }
    }
    pub fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.key() == key)
            .unwrap_or_default()
    }
}

pub fn launched() -> bool {
    std::env::args_os().skip(1).any(|a| a == FLAG)
}
pub fn supported() -> bool {
    true
}

pub fn set(on: bool) -> anyhow::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW,
    };
    use windows::core::{HSTRING, PCWSTR};
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "Joker Tool";
    let (key, name) = (HSTRING::from(KEY), HSTRING::from(NAME));
    let legacy_name = HSTRING::from("Keyl Music");
    let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &legacy_name) };
    if !on {
        let res = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &name) };
        if res.is_err() && res != ERROR_FILE_NOT_FOUND {
            res.ok()?;
        }
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    let mut line = std::ffi::OsString::from("\"");
    line.push(exe);
    line.push(format!("\" {FLAG}"));
    let data: Vec<u16> = line.encode_wide().chain(Some(0)).collect();
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &key,
            PCWSTR(name.as_ptr()),
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            (data.len() * 2) as u32,
        )
    }
    .ok()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn start_round_trip() {
        for s in Start::ALL {
            assert_eq!(Start::from_key(s.key()), s);
        }
    }
}
