use std::path::Path;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Backdrop {
    #[default]
    None,
    Mica,
    MicaAlt,
    Acrylic,
}

impl Backdrop {
    pub const ALL: [Self; 4] = [Self::None, Self::Mica, Self::MicaAlt, Self::Acrylic];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => crate::tr!("ui-none"),
            Self::Mica => "Mica",
            Self::MicaAlt => "Mica Alt",
            Self::Acrylic => "Acrylic",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Mica => "mica",
            Self::MicaAlt => "mica_alt",
            Self::Acrylic => "acrylic",
        }
    }
}

static ACTIVE: OnceLock<Backdrop> = OnceLock::new();

pub fn load(data_dir: &Path) -> Backdrop {
    let saved = std::fs::read_to_string(data_dir.join("backdrop")).unwrap_or_default();
    Backdrop::ALL
        .into_iter()
        .find(|b| b.key() == saved.trim())
        .unwrap_or_default()
}

pub fn save(data_dir: &Path, b: Backdrop) -> std::io::Result<()> {
    std::fs::write(data_dir.join("backdrop"), b.key())
}

pub fn init(data_dir: &Path, renderer: crate::renderer::Renderer) -> bool {
    let b = if supported() && renderer == crate::renderer::Renderer::OpenGl {
        load(data_dir)
    } else {
        Backdrop::None
    };
    log::info!("backdrop: {b:?}");
    let _ = ACTIVE.set(b);
    b != Backdrop::None
}

pub fn active() -> Backdrop {
    *ACTIVE.get_or_init(Backdrop::default)
}

pub fn shows() -> bool {
    active() != Backdrop::None
}

pub fn supported() -> bool {
    windows_build().is_some_and(|build| build >= 22621)
}

#[path = "../platform/windows/backdrop.rs"]
mod system;
pub use system::{follow, prepare, windows_build};

#[cfg(test)]
mod tests {
    use super::Backdrop;

    #[test]
    fn a_saved_material_comes_back_and_nonsense_means_none() {
        let dir = std::env::temp_dir().join(format!("ytm-backdrop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for b in Backdrop::ALL {
            super::save(&dir, b).unwrap();
            assert_eq!(super::load(&dir), b);
        }
        std::fs::write(dir.join("backdrop"), "sparkles").unwrap();
        assert_eq!(super::load(&dir), Backdrop::None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
