use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::lyrics::LyricsSet;
use crate::model::Track;

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    path: PathBuf,
    #[serde(default)]
    duration_ms: u64,
    #[serde(default)]
    loudness_db: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stands_for: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    videos: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    song: Option<Track>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    track: Option<Track>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    list: Option<String>,
}

impl Entry {
    fn stands_for(&self, video_id: &str) -> bool {
        self.stands_for.as_deref() == Some(video_id) || self.videos.iter().any(|v| v == video_id)
    }
}

#[derive(Default)]
struct State {
    index: HashMap<String, Entry>,
    file: PathBuf,
}

static STATE: LazyLock<RwLock<State>> = LazyLock::new(|| RwLock::new(State::default()));

pub fn init(data_dir: &Path) {
    let file = data_dir.join("downloads.json");
    let index = match std::fs::read(&file) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            log::warn!("legacy media index unreadable; ignoring it: {e}");
            HashMap::new()
        }),
        Err(_) => HashMap::new(),
    };
    let mut state = STATE.write().unwrap();
    state.index = index;
    state.file = file;
}

fn write_index() {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (json, file) = {
        let state = STATE.read().unwrap();
        (serde_json::to_vec(&state.index), state.file.clone())
    };
    let Ok(json) = json else { return };
    let tmp = file.with_extension("json.tmp");
    if let Err(e) = std::fs::write(&tmp, json).and_then(|_| std::fs::rename(&tmp, &file)) {
        log::warn!("couldn't update cached legacy metadata: {e}");
    }
}

fn existing_path(video_id: &str) -> Option<PathBuf> {
    STATE
        .read()
        .unwrap()
        .index
        .get(video_id)
        .map(|entry| entry.path.clone())
        .filter(|path| path.is_file())
}

pub fn open_dir(dir: &Path) {
    {
        use std::os::windows::process::CommandExt;
        let dir: PathBuf = dir.components().collect();
        let _ = std::process::Command::new("explorer")
            .raw_arg(format!("\"{}\"", dir.display()))
            .spawn();
    }
}

fn read_cover(path: &Path) -> anyhow::Result<Option<Vec<u8>>> {
    if path
        .extension()
        .is_some_and(|extension| extension == "opus")
    {
        use lofty::file::TaggedFileExt;
        let file = lofty::read_from_path(path)?;
        let pictures = file
            .primary_tag()
            .or_else(|| file.first_tag())
            .map(|tag| tag.pictures())
            .unwrap_or_default();
        let picture = pictures
            .iter()
            .find(|picture| picture.pic_type() == lofty::picture::PictureType::CoverFront)
            .or_else(|| pictures.first());
        return Ok(picture.map(|picture| picture.data().to_vec()));
    }

    let tag = mp4ameta::Tag::read_from_path(path)?;
    Ok(tag.artwork().map(|image| image.data.to_vec()))
}

pub fn cover(video_id: &str) -> Option<Vec<u8>> {
    let path = existing_path(video_id)?;
    read_cover(&path)
        .inspect_err(|e| log::debug!("no legacy cover from {}: {e:#}", path.display()))
        .ok()
        .flatten()
}

pub fn lacks_plays(video_id: &str) -> bool {
    STATE
        .read()
        .unwrap()
        .index
        .get(video_id)
        .and_then(|entry| entry.track.as_ref())
        .is_some_and(|track| track.plays.is_none())
}

pub fn set_plays(video_id: &str, plays: u64) {
    {
        let mut state = STATE.write().unwrap();
        let Some(track) = state
            .index
            .get_mut(video_id)
            .and_then(|entry| entry.track.as_mut())
        else {
            return;
        };
        track.plays = Some(plays);
    }
    write_index();
}

pub fn duration(video_id: &str) -> Option<u32> {
    let millis = STATE
        .read()
        .unwrap()
        .index
        .get(video_id)
        .map(|entry| entry.duration_ms)?;
    (millis > 0).then_some((millis / 1000) as u32)
}

fn lyrics_file(video_id: &str) -> Option<PathBuf> {
    let id: String = video_id
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || *character == '-' || *character == '_'
        })
        .collect();
    let dir = STATE.read().unwrap().file.parent()?.join("lyrics");
    (!id.is_empty()).then(|| dir.join(format!("{id}.json")))
}

pub fn saved_lyrics(video_id: &str) -> Option<LyricsSet> {
    existing_path(video_id)?;
    let set: LyricsSet =
        serde_json::from_slice(&std::fs::read(lyrics_file(video_id)?).ok()?).ok()?;
    (!set.sources.is_empty()).then_some(set)
}

pub fn save_lyrics(video_id: &str, set: &LyricsSet) {
    if existing_path(video_id).is_none() || set.sources.is_empty() {
        return;
    }
    let Some(file) = lyrics_file(video_id) else {
        return;
    };
    let saved = file
        .parent()
        .map(std::fs::create_dir_all)
        .transpose()
        .and_then(|_| std::fs::write(&file, serde_json::to_vec(set).unwrap_or_default()));
    if let Err(error) = saved {
        log::warn!("couldn't save cached lyrics for {video_id}: {error}");
    }
}

pub fn song_for(video_id: &str) -> Option<Track> {
    let state = STATE.read().unwrap();
    state
        .index
        .values()
        .find(|entry| entry.stands_for(video_id) && entry.path.is_file())
        .and_then(|entry| entry.song.clone().or_else(|| entry.track.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_download_index_entries_remain_readable() {
        let entry = serde_json::json!({
            "path": "legacy/song.m4a",
            "duration_ms": 123_000,
            "loudness_db": -8.5,
            "stands_for": "video-id",
            "videos": ["other-video"],
            "song": null,
            "track": null,
            "list": "playlist-id"
        });
        let parsed: Entry = serde_json::from_value(entry).unwrap();
        assert_eq!(parsed.duration_ms, 123_000);
        assert!(parsed.stands_for("video-id"));
        assert!(parsed.stands_for("other-video"));
        assert_eq!(parsed.list.as_deref(), Some("playlist-id"));
    }
}
