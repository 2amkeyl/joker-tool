use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::lyrics::LyricsSet;

const VERSION: u32 = 3;

const CAP: u64 = 50 * 1024 * 1024;

const SWEEP_EVERY: u32 = 25;

#[derive(Serialize, Deserialize)]
struct Entry {
    version: u32,
    saved: u64,
    video_id: String,
    set: LyricsSet,
}

pub struct DiskCache {
    dir: PathBuf,
    ttl_found: u64,
    ttl_none: u64,
    writes: AtomicU32,
}

pub fn cacheable(all_ok: bool, duration: Option<u32>) -> bool {
    all_ok && duration.is_some_and(|d| d > 0)
}

impl DiskCache {
    pub fn new(dir: PathBuf, ttl_found: u64, ttl_none: u64) -> Self {
        Self {
            dir,
            ttl_found,
            ttl_none,
            writes: AtomicU32::new(0),
        }
    }

    pub fn sweep_in_background(self: &std::sync::Arc<Self>) {
        let this = self.clone();
        std::thread::spawn(move || this.sweep(crate::unix_secs()));
    }

    fn file(&self, video_id: &str) -> Option<PathBuf> {
        let safe = !video_id.is_empty()
            && video_id.len() <= 32
            && video_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        safe.then(|| self.dir.join(format!("{video_id}.json")))
    }

    pub fn load(&self, video_id: &str, now: u64) -> Option<LyricsSet> {
        let path = self.file(video_id)?;
        let bytes = std::fs::read(&path).ok()?;
        let entry: Entry = match serde_json::from_slice(&bytes) {
            Ok(e) if valid(&e, video_id) => e,
            _ => {
                log::debug!("lyrics cache: {video_id} unreadable or old, dropped");
                let _ = std::fs::remove_file(&path);
                return None;
            }
        };
        let ttl = if entry.set.sources.is_empty() {
            self.ttl_none
        } else {
            self.ttl_found
        };
        if now.saturating_sub(entry.saved) >= ttl {
            log::debug!("lyrics cache: {video_id} expired");
            let _ = std::fs::remove_file(&path);
            return None;
        }
        if let Ok(f) = std::fs::File::options().write(true).open(&path) {
            let _ = f.set_modified(SystemTime::now());
        }
        Some(entry.set)
    }

    pub fn store(&self, video_id: &str, set: &LyricsSet, now: u64) {
        let Some(path) = self.file(video_id) else {
            return;
        };
        let entry = Entry {
            version: VERSION,
            saved: now,
            video_id: video_id.to_owned(),
            set: set.clone(),
        };
        let Ok(bytes) = serde_json::to_vec(&entry) else {
            return;
        };
        let result = std::fs::create_dir_all(&self.dir).and_then(|_| {
            static WRITES: AtomicU64 = AtomicU64::new(0);
            let tmp = path.with_extension(format!(
                "{}.{}.tmp",
                std::process::id(),
                WRITES.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&tmp, &bytes)?;
            std::fs::rename(&tmp, &path).inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })
        });
        if let Err(e) = result {
            log::warn!("lyrics cache: could not write {video_id}: {e}");
        }
        if self.writes.fetch_add(1, Ordering::Relaxed) % SWEEP_EVERY == SWEEP_EVERY - 1 {
            self.sweep(now);
        }
    }

    pub fn sweep(&self, now: u64) {
        self.sweep_to(now, CAP);
    }

    fn sweep_to(&self, now: u64, cap: u64) {
        let Ok(rd) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut kept = Vec::new();
        for e in rd.flatten() {
            let path = e.path();
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let name = e.file_name();
            let name = name.to_string_lossy();
            if !name.ends_with(".json") {
                if name.ends_with(".tmp") {
                    let _ = std::fs::remove_file(&path);
                }
                continue;
            }
            let id = name.trim_end_matches(".json").to_owned();
            if self.load_state(&path, &id, now) {
                kept.push((
                    meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    meta.len(),
                    path,
                ));
            }
        }
        let mut total: u64 = kept.iter().map(|k| k.1).sum();
        kept.sort_by_key(|k| k.0);
        for (_, len, path) in kept {
            if total <= cap {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }

    fn load_state(&self, path: &PathBuf, id: &str, now: u64) -> bool {
        let entry: Option<Entry> = std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        let live = entry.is_some_and(|e| {
            let ttl = if e.set.sources.is_empty() {
                self.ttl_none
            } else {
                self.ttl_found
            };
            valid(&e, id) && now.saturating_sub(e.saved) < ttl
        });
        if !live {
            let _ = std::fs::remove_file(path);
        }
        live
    }
}

fn valid(e: &Entry, video_id: &str) -> bool {
    e.version == VERSION && e.video_id == video_id
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{Line, Lyrics, Provider, Sync};

    fn set(n: usize) -> LyricsSet {
        let sources = (0..n)
            .map(|_| Lyrics {
                lines: vec![Line {
                    start: 1000,
                    dur: 1000,
                    text: "la".into(),
                    ..Default::default()
                }],
                sync: Sync::Line,
                provider: Provider::LrclibSynced,
                language: None,
                songwriters: vec![],
            })
            .collect();
        LyricsSet { sources }
    }

    fn dir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("joker-lyrics-cache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_stored_set_loads_until_it_expires() {
        let c = DiskCache::new(dir("ttl"), 100, 10);
        c.store("abc_DEF-123", &set(1), 1000);
        assert_eq!(c.load("abc_DEF-123", 1050).unwrap().sources.len(), 1);
        assert!(c.load("abc_DEF-123", 1100).is_none());
        assert!(
            c.load("abc_DEF-123", 1050).is_none(),
            "expired entry is gone"
        );
    }

    #[test]
    fn no_lyrics_is_believed_for_a_shorter_time() {
        let c = DiskCache::new(dir("none"), 100, 10);
        c.store("vid", &set(0), 1000);
        assert!(c.load("vid", 1005).is_some_and(|s| s.sources.is_empty()));
        assert!(c.load("vid", 1010).is_none());
    }

    #[test]
    fn an_id_that_is_not_a_file_name_is_never_stored() {
        let c = DiskCache::new(dir("ids"), 100, 10);
        c.store("../evil", &set(1), 1000);
        assert!(c.load("../evil", 1000).is_none());
        assert!(c.file("a/b").is_none() && c.file("").is_none());
    }

    #[test]
    fn unreadable_entries_are_misses_and_get_dropped() {
        let d = dir("junk");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("vid.json"), b"not json").unwrap();
        let c = DiskCache::new(d.clone(), 100, 10);
        assert!(c.load("vid", 0).is_none());
        assert!(!d.join("vid.json").exists());
    }

    #[test]
    fn only_fully_answered_results_with_a_duration_are_cacheable() {
        assert!(cacheable(true, Some(200)));
        assert!(!cacheable(false, Some(200)));
        assert!(!cacheable(true, None));
        assert!(!cacheable(true, Some(0)));
    }

    #[test]
    fn the_sweep_trims_the_oldest_entries_first() {
        let c = DiskCache::new(dir("sweep"), 1_000_000, 1_000_000);
        c.store("old", &set(3), 1);
        std::thread::sleep(std::time::Duration::from_millis(20));
        c.store("new", &set(3), 2);
        let size = std::fs::metadata(c.file("new").unwrap()).unwrap().len();
        c.sweep_to(3, size + 10);
        assert!(c.load("new", 3).is_some());
        assert!(c.load("old", 3).is_none());
    }
}
