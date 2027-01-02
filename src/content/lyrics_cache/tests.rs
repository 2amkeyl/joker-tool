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
    let d = std::env::temp_dir().join(format!("joker-lyrics-cache-{name}-{}", std::process::id()));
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
