pub(crate) mod autostart;
pub(crate) mod awake;
pub(crate) mod crash;
pub(crate) mod deeplink;
pub(crate) mod fullscreen;
pub(crate) mod legacy_media;
pub(crate) mod media;
pub(crate) mod restart;
pub(crate) mod rtss;
pub(crate) mod tray;
pub(crate) mod vault;

/// The Windows calls live under `platform/`, so that another system only has to
/// replace what is there.
#[cfg(test)]
mod tests {
    #[test]
    fn windows_is_only_called_from_platform() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut dirs = vec![root.clone()];
        let mut found = Vec::new();
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if path != root.join("platform") {
                        dirs.push(path);
                    }
                } else if path.extension().is_some_and(|e| e == "rs")
                    && std::fs::read_to_string(&path)
                        .unwrap()
                        .contains("windows::Win32")
                {
                    found.push(path);
                }
            }
        }
        assert!(
            found.is_empty(),
            "Windows calls outside platform: {found:?}"
        );
    }
}
