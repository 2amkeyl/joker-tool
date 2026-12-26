use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};

use crate::model::{Card, Target, Track};

pub const FILE_NAME: &str = "library.json";
pub const PLAYLIST_PREFIX: &str = "local:";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalLibrary {
    version: u32,
    pub playlists: Vec<LocalPlaylist>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LocalPlaylist {
    pub id: String,
    pub name: String,
    pub tracks: Vec<Track>,
}

impl LocalLibrary {
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join(FILE_NAME)
    }

    pub fn load(data_dir: &Path) -> Self {
        let path = Self::path(data_dir);
        let contents = match std::fs::read_to_string(&path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(error) => {
                log::warn!("couldn't read local library {}: {error}", path.display());
                return Self::default();
            }
        };
        match serde_json::from_str::<Self>(&contents) {
            Ok(mut library) => {
                library.normalize();
                library
                    .playlists
                    .retain(|playlist| !playlist.tracks.is_empty());
                library
            }
            Err(error) => {
                log::warn!("couldn't parse local library {}: {error}", path.display());
                Self::default()
            }
        }
    }

    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        std::fs::create_dir_all(data_dir)
            .with_context(|| format!("creating {}", data_dir.display()))?;
        let path = Self::path(data_dir);
        let temp = path.with_extension("json.tmp");
        let mut normalized = self.clone();
        normalized.normalize();
        let contents = serde_json::to_vec_pretty(&normalized)?;
        std::fs::write(&temp, contents).with_context(|| format!("writing {}", temp.display()))?;
        if path.exists() {
            std::fs::remove_file(&path).with_context(|| format!("replacing {}", path.display()))?;
        }
        std::fs::rename(&temp, &path).with_context(|| format!("installing {}", path.display()))?;
        Ok(())
    }

    pub fn export_to(&self, path: &Path) -> anyhow::Result<()> {
        let mut normalized = self.clone();
        normalized.normalize();
        let contents = serde_json::to_vec_pretty(&normalized)?;
        std::fs::write(path, contents)
            .with_context(|| format!("exporting local library to {}", path.display()))
    }

    pub fn import_from(path: &Path) -> anyhow::Result<Self> {
        let contents =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let mut library: Self = serde_json::from_str(&contents).context("invalid library JSON")?;
        library.normalize();
        Ok(library)
    }

    pub fn create_playlist(&mut self, name: &str, tracks: Vec<Track>) -> String {
        let id = uuid::Uuid::new_v4().simple().to_string();
        self.playlists.insert(
            0,
            LocalPlaylist {
                id: id.clone(),
                name: name.trim().to_owned(),
                tracks: deduplicate(tracks),
            },
        );
        id
    }

    pub fn playlist(&self, id: &str) -> Option<&LocalPlaylist> {
        self.playlists.iter().find(|playlist| playlist.id == id)
    }

    pub fn playlist_mut(&mut self, id: &str) -> Option<&mut LocalPlaylist> {
        self.playlists.iter_mut().find(|playlist| playlist.id == id)
    }

    pub fn add_to_playlist(&mut self, id: &str, tracks: &[Track]) -> anyhow::Result<usize> {
        let playlist = self
            .playlist_mut(id)
            .with_context(|| format!("local playlist {id} not found"))?;
        let mut added = 0;
        for track in tracks {
            if !playlist.tracks.iter().any(|saved| saved.id == track.id) {
                playlist.tracks.push(track.clone());
                added += 1;
            }
        }
        Ok(added)
    }

    pub fn remove_from_playlist(&mut self, id: &str, track_ids: &[String]) -> anyhow::Result<bool> {
        let playlist = self
            .playlist_mut(id)
            .with_context(|| format!("local playlist {id} not found"))?;
        playlist
            .tracks
            .retain(|track| !track_ids.iter().any(|id| id == &track.id));
        let emptied = playlist.tracks.is_empty();
        if emptied {
            self.delete_playlist(id);
        }
        Ok(emptied)
    }

    pub fn move_in_playlist(&mut self, id: &str, from: usize, gap: usize) -> anyhow::Result<()> {
        let playlist = self
            .playlist_mut(id)
            .with_context(|| format!("local playlist {id} not found"))?;
        if from >= playlist.tracks.len() || gap > playlist.tracks.len() {
            bail!("playlist position is out of range");
        }
        let to = if gap > from { gap - 1 } else { gap };
        let track = playlist.tracks.remove(from);
        playlist.tracks.insert(to, track);
        Ok(())
    }

    pub fn rename_playlist(&mut self, id: &str, name: &str) -> anyhow::Result<()> {
        let name = name.trim();
        if name.is_empty() {
            bail!("playlist name cannot be empty");
        }
        self.playlist_mut(id)
            .with_context(|| format!("local playlist {id} not found"))?
            .name = name.to_owned();
        Ok(())
    }

    pub fn delete_playlist(&mut self, id: &str) -> bool {
        let before = self.playlists.len();
        self.playlists.retain(|playlist| playlist.id != id);
        self.playlists.len() != before
    }

    pub fn playlist_cards(&self) -> Vec<Card> {
        self.playlists
            .iter()
            .map(|playlist| Card {
                title: playlist.name.clone(),
                subtitle: format!("{} bài hát", playlist.tracks.len()),
                thumbs: playlist
                    .tracks
                    .first()
                    .map_or_default(|track| track.thumbs.clone()),
                target: Target::Playlist(format!("{PLAYLIST_PREFIX}{}", playlist.id)),
                round: false,
                links: Vec::new(),
            })
            .collect()
    }

    fn normalize(&mut self) {
        self.version = 1;
        let mut ids = std::collections::HashSet::new();
        self.playlists.retain_mut(|playlist| {
            if playlist.id.trim().is_empty() || !ids.insert(playlist.id.clone()) {
                return false;
            }
            playlist.name = playlist.name.trim().to_owned();
            playlist.tracks = deduplicate(std::mem::take(&mut playlist.tracks));
            !playlist.name.is_empty()
        });
    }
}

fn deduplicate(tracks: Vec<Track>) -> Vec<Track> {
    let mut seen = std::collections::HashSet::new();
    tracks
        .into_iter()
        .filter(|track| !track.id.is_empty() && seen.insert(track.id.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> Track {
        Track {
            id: id.to_owned(),
            title: id.to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn playlists_deduplicate_and_keep_order() {
        let mut library = LocalLibrary::default();
        let id = library.create_playlist("  Mixtape  ", vec![track("a"), track("a")]);
        assert_eq!(library.playlist(&id).unwrap().name, "Mixtape");
        assert_eq!(library.playlist(&id).unwrap().tracks.len(), 1);
        assert_eq!(
            library
                .add_to_playlist(&id, &[track("a"), track("b")])
                .unwrap(),
            1
        );
        library.move_in_playlist(&id, 1, 0).unwrap();
        assert_eq!(library.playlist(&id).unwrap().tracks[0].id, "b");
    }

    #[test]
    fn library_file_round_trips_playlists() {
        let dir = std::env::temp_dir().join(format!("joker-tool-test-{}", uuid::Uuid::new_v4()));
        let mut library = LocalLibrary::default();
        library.create_playlist("Mix", vec![track("one"), track("two")]);
        library.save(&dir).unwrap();
        let loaded = LocalLibrary::load(&dir);
        assert_eq!(loaded.playlists.len(), 1);
        assert_eq!(loaded.playlists[0].tracks.len(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_playlist_is_deleted_when_its_last_song_is_removed() {
        let mut library = LocalLibrary::default();
        let id = library.create_playlist("Mix", vec![track("a"), track("b")]);
        assert!(
            !library
                .remove_from_playlist(&id, &["a".to_owned()])
                .unwrap()
        );
        assert!(
            library
                .remove_from_playlist(&id, &["b".to_owned()])
                .unwrap()
        );
        assert!(library.playlist(&id).is_none());
    }

    #[test]
    fn empty_playlists_are_dropped_when_the_library_loads() {
        let dir = std::env::temp_dir().join(format!("joker-tool-test-{}", uuid::Uuid::new_v4()));
        let mut library = LocalLibrary::default();
        library.create_playlist("Empty", vec![]);
        library.create_playlist("Kept", vec![track("one")]);
        library.save(&dir).unwrap();
        let loaded = LocalLibrary::load(&dir);
        assert_eq!(loaded.playlists.len(), 1);
        assert_eq!(loaded.playlists[0].name, "Kept");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
