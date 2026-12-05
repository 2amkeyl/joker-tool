use std::path::Path;
use std::sync::{Arc, Mutex};

const DIRS: &[&str] = &["thumbs", "translations"];

pub fn size(data_dir: &Path) -> u64 {
    DIRS.iter().map(|d| dir_size(&data_dir.join(d))).sum()
}

pub fn clear(data_dir: &Path) -> u64 {
    DIRS.iter().map(|d| clear_dir(&data_dir.join(d))).sum()
}

fn dir_size(dir: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

fn clear_dir(dir: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut freed = 0;
    for e in rd.flatten() {
        let path = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => {
                freed += clear_dir(&path);
                let _ = std::fs::remove_dir(&path);
            }
            Ok(_) => {
                let len = e.metadata().map_or(0, |m| m.len());
                if std::fs::remove_file(&path).is_ok() {
                    freed += len;
                }
            }
            Err(_) => {}
        }
    }
    freed
}

#[derive(Default)]
pub struct Storage {
    inner: Arc<Mutex<Inner>>,

    measured: Option<f64>,
}

#[derive(Default)]
struct Inner {
    size: Option<u64>,
    clearing: bool,

    freed: Option<u64>,
}

const REMEASURE: f64 = 10.0;

impl Storage {
    pub fn size(&mut self, ctx: &egui::Context, data_dir: &Path, now: f64) -> Option<u64> {
        let stale = self.measured.is_none_or(|at| now - at > REMEASURE);
        if stale && !self.clearing() {
            self.measured = Some(now);
            let (inner, dir, ctx) = (self.inner.clone(), data_dir.to_owned(), ctx.clone());
            std::thread::spawn(move || {
                let n = size(&dir);
                inner.lock().unwrap().size = Some(n);
                ctx.request_repaint();
            });
        }
        self.inner.lock().unwrap().size
    }

    pub fn known(&self) -> Option<u64> {
        self.inner.lock().unwrap().size
    }

    pub fn clearing(&self) -> bool {
        self.inner.lock().unwrap().clearing
    }

    pub fn clear(&mut self, ctx: &egui::Context, data_dir: &Path) {
        let mut g = self.inner.lock().unwrap();
        if g.clearing {
            return;
        }
        g.clearing = true;
        drop(g);
        let (inner, dir, ctx) = (self.inner.clone(), data_dir.to_owned(), ctx.clone());
        std::thread::spawn(move || {
            let freed = clear(&dir);
            let left = size(&dir);
            log::info!("storage: cleared the cache, {freed} bytes freed, {left} left");
            let mut g = inner.lock().unwrap();
            (g.size, g.freed, g.clearing) = (Some(left), Some(freed), false);
            drop(g);
            ctx.request_repaint();
        });
    }

    pub fn take_freed(&self) -> Option<u64> {
        self.inner.lock().unwrap().freed.take()
    }
}

pub fn size_text(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 {
        crate::tr!(
            "settings-size-gb",
            size = crate::i18n::decimal(&format!("{:.1}", mb / 1024.0))
        )
    } else if bytes > 0 && mb < 1.0 {
        crate::tr!("settings-size-under-mb").to_owned()
    } else {
        crate::tr!("settings-size-mb", size = (mb.round() as u64).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clears_the_cache_and_keeps_the_rest() {
        let dir = std::env::temp_dir().join("Joker Tool-cache-test");
        let _ = std::fs::remove_dir_all(&dir);
        for (path, len) in [("thumbs/a", 100), ("lyrics/song.lrc", 7), ("app.ron", 3)] {
            let p = dir.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, vec![0u8; len]).unwrap();
        }
        assert_eq!(size(&dir), 100);
        assert_eq!(clear(&dir), 100);
        assert!(dir.join("thumbs").is_dir() && !dir.join("thumbs/a").exists());
        assert_eq!(size(&dir), 0);
        for kept in ["lyrics/song.lrc", "app.ron"] {
            assert!(dir.join(kept).exists(), "{kept}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sizes_read_plainly() {
        assert_eq!(size_text(0), crate::tr!("settings-size-mb", size = "0"));
        assert_eq!(size_text(1000), crate::tr!("settings-size-under-mb"));
        assert_eq!(
            size_text(98 * 1024 * 1024 + 300_000),
            crate::tr!("settings-size-mb", size = "98")
        );
        assert_eq!(
            size_text(1536 * 1024 * 1024),
            crate::tr!("settings-size-gb", size = crate::i18n::decimal("1.5"))
        );
    }
}
