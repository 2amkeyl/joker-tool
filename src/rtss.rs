use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

#[unsafe(no_mangle)]
#[used]
pub static RTSSHooksCompatibility: AtomicU32 = AtomicU32::new(0);

static ACTIVE_DISABLED: OnceLock<bool> = OnceLock::new();

pub fn load(data_dir: &Path) -> bool {
    !matches!(
        std::fs::read_to_string(data_dir.join("disable_rtss"))
            .unwrap_or_default()
            .trim(),
        "0" | "false"
    )
}

pub fn save(data_dir: &Path, disabled: bool) -> std::io::Result<()> {
    std::fs::write(
        data_dir.join("disable_rtss"),
        if disabled { "1" } else { "0" },
    )
}

pub fn init(data_dir: &Path) {
    let disabled = load(data_dir);
    let _ = ACTIVE_DISABLED.set(disabled);
    {
        RTSSHooksCompatibility.store(if disabled { 0 } else { 1 }, Ordering::Release);
    }
}

pub fn active() -> bool {
    *ACTIVE_DISABLED.get_or_init(|| true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_disabled_and_roundtrips() {
        let dir = std::env::temp_dir().join(format!("Joker Tool-rtss-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        assert!(load(&dir));
        save(&dir, false).unwrap();
        assert!(!load(&dir));
        save(&dir, true).unwrap();
        assert!(load(&dir));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
