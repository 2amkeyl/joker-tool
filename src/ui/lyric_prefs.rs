use std::collections::HashMap;

use crate::lyrics::{LyricsSet, Provider};
use crate::preset::{LyricStyle, Preset, Weight};

pub struct Prefs {
    pub order: Vec<(Provider, bool)>,
    pub global_offset: f32,
    pub song_offsets: HashMap<String, f32>,
    pub pins: HashMap<String, Provider>,
    pub text_scale: f32,
    pub weight: Option<Weight>,
    pub look: Option<String>,
}

pub const TEXT_SCALE: (f32, f32, f32) = (0.6, 1.8, 0.1);

impl Prefs {
    pub fn load(get: &dyn Fn(&str) -> Option<String>) -> Self {
        let order = Provider::ALL
            .into_iter()
            .map(|provider| (provider, true))
            .collect();
        let num = |k: &str| get(k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        Self {
            order,
            global_offset: num("lyric_offset"),
            text_scale: get("lyric_scale")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(1.0)
                .clamp(TEXT_SCALE.0, TEXT_SCALE.1),
            weight: get("lyric_weight").and_then(|v| Weight::from_key(&v)),

            look: get("lyric_look").filter(|id| crate::preset::all().iter().any(|p| p.id == *id)),
            song_offsets: get("lyric_song_offsets")
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default(),
            pins: HashMap::new(),
        }
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        storage.set_string("lyric_offset", format!("{:.1}", self.global_offset));
        storage.set_string("lyric_scale", format!("{:.2}", self.text_scale));
        storage.set_string(
            "lyric_weight",
            self.weight.map_or("", Weight::key).to_owned(),
        );
        storage.set_string("lyric_look", self.look.clone().unwrap_or_default());
        storage.set_string(
            "lyric_song_offsets",
            serde_json::to_string(&self.song_offsets).unwrap_or_default(),
        );
    }

    pub fn style(&self, theme: &'static Preset) -> &'static LyricStyle {
        self.look
            .as_deref()
            .map_or(&theme.lyrics, |id| &crate::preset::get(id).lyrics)
    }

    pub fn available(&self, set: &LyricsSet) -> Vec<Provider> {
        crate::lyrics::available(&self.order, set)
    }

    pub fn choose(&self, video_id: &str, set: &LyricsSet) -> Option<Provider> {
        crate::lyrics::choose(&self.order, &self.pins, video_id, set)
    }

    pub fn song_offset(&self, video_id: &str, source: Provider) -> f32 {
        self.song_offsets
            .get(&format!("{video_id}|{}", source.key()))
            .copied()
            .unwrap_or(0.0)
    }

    pub fn set_song_offset(&mut self, video_id: &str, source: Provider, v: f32) {
        let k = format!("{video_id}|{}", source.key());
        let v = (v * 10.0).round() / 10.0;
        if v == 0.0 {
            self.song_offsets.remove(&k);
        } else {
            self.song_offsets.insert(k, v);
        }
    }

    pub fn offset(&self, video_id: &str, source: Provider) -> f64 {
        (self.global_offset + self.song_offset(video_id, source)) as f64
    }
}

#[derive(Default)]
pub struct Clock {
    shown: f64,
    wall: f64,
    playing: bool,
}

impl Clock {
    pub fn tick(&mut self, pos: f64, playing: bool, now: f64, speed: f64) -> f64 {
        if !playing || !self.playing || self.wall == 0.0 {
            self.shown = pos;
        } else {
            let dt = (now - self.wall).max(0.0);
            let predicted = self.shown + dt * speed;
            let err = pos - predicted;
            if err.abs() > 0.25 {
                self.shown = pos;
            } else {
                self.shown = (predicted + err * (dt * 6.0).min(1.0)).max(self.shown);
            }
        }
        self.wall = now;
        self.playing = playing;
        self.shown
    }
}

#[cfg(test)]
mod tests;
