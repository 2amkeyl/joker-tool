use std::collections::HashMap;

use crate::lyrics::{Line, LyricsSet, Provider};
use crate::preset::{LyricStyle, Preset, Weight};

pub struct Prefs {
    pub order: Vec<(Provider, bool)>,
    pub target: String,
    pub global_offset: f32,

    pub song_offsets: HashMap<String, f32>,

    pub pins: HashMap<String, Provider>,

    pub text_scale: f32,

    pub weight: Option<Weight>,

    pub deco_scale: f32,

    pub look: Option<String>,
}

pub const TEXT_SCALE: (f32, f32, f32) = (0.6, 1.8, 0.1);

pub const DECO_SCALE: (f32, f32, f32) = (0.6, 2.0, 0.1);

impl Prefs {
    pub fn load(get: &dyn Fn(&str) -> Option<String>) -> Self {
        let order = Provider::ALL
            .into_iter()
            .map(|provider| (provider, true))
            .collect();
        let num = |k: &str| get(k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        Self {
            order,
            target: crate::lyrics::TRANSLATION_LANGUAGE.to_owned(),
            global_offset: num("lyric_offset"),
            text_scale: get("lyric_scale")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(1.0)
                .clamp(TEXT_SCALE.0, TEXT_SCALE.1),
            weight: get("lyric_weight").and_then(|v| Weight::from_key(&v)),
            deco_scale: super::shell::load_factor(get("lyric_deco_scale"), DECO_SCALE),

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
        storage.set_string("lyric_deco_scale", format!("{:.2}", self.deco_scale));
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

pub fn shipped_translation<'a>(l: &'a Line, target: &str) -> Option<&'a str> {
    let base = |s: &str| {
        s.split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    l.translations
        .iter()
        .find(|(lang, _)| lang.eq_ignore_ascii_case(target))
        .or_else(|| {
            l.translations
                .iter()
                .find(|(lang, _)| base(lang) == base(target))
        })
        .map(|(_, t)| t.as_str())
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
mod tests {
    use super::*;

    #[test]
    fn lyric_style_uses_the_only_shipped_theme() {
        let theme = crate::preset::active();
        assert_eq!(theme.id, crate::preset::DEFAULT_ID);
        let p = Prefs::load(&|_| None);
        assert!(p.look.is_none() && std::ptr::eq(p.style(theme), &theme.lyrics));
        let p = Prefs::load(&|k| (k == "lyric_look").then(|| "spicy-for-ytm".to_owned()));
        assert!(p.look.is_none() && std::ptr::eq(p.style(theme), &theme.lyrics));
    }

    #[test]
    fn theme_overrides_default_to_the_theme() {
        let p = Prefs::load(&|_| None);
        assert!(p.weight.is_none() && p.deco_scale == 1.0);
        let get = |k: &str| match k {
            "lyric_weight" => Some("extra_bold".to_owned()),
            "lyric_deco_scale" => Some("1.40".to_owned()),
            _ => None,
        };
        let p = Prefs::load(&get);
        assert!(p.weight == Some(Weight::ExtraBold) && p.deco_scale == 1.4);
        let bad = |_k: &str| Some("NaN".to_owned());
        let p = Prefs::load(&bad);
        assert!(p.weight.is_none() && p.deco_scale == 1.0);
    }

    #[test]
    fn lyric_sources_include_unison_lrclib_and_youtube_fallbacks() {
        let get = |k: &str| (k == "lyric_providers").then(|| "d_lrclib-synced".to_owned());
        let p = Prefs::load(&get);
        assert_eq!(
            p.order,
            Provider::ALL
                .into_iter()
                .map(|provider| (provider, true))
                .collect::<Vec<_>>()
        );
    }

    fn set(of: &[Provider]) -> LyricsSet {
        use crate::lyrics::{Lyrics, Sync};
        let line = Line {
            start: 1000,
            dur: 1000,
            text: "la".into(),
            ..Default::default()
        };
        LyricsSet {
            sources: of
                .iter()
                .map(|p| Lyrics {
                    lines: vec![line.clone()],
                    sync: Sync::Line,
                    provider: *p,
                    language: None,
                    songwriters: vec![],
                })
                .collect(),
        }
    }

    #[test]
    fn falls_back_through_the_order() {
        let p = Prefs::load(&|_| None);

        let s = set(&[Provider::LrclibSynced, Provider::LrclibPlain]);
        assert_eq!(p.choose("v", &s), Some(Provider::LrclibSynced));

        let mut p2 = Prefs::load(&|_| None);
        p2.order
            .iter_mut()
            .find(|(x, _)| *x == Provider::LrclibSynced)
            .unwrap()
            .1 = false;
        assert_eq!(p2.choose("v", &s), Some(Provider::LrclibPlain));

        let mut s2 = set(&[Provider::LrclibSynced, Provider::LrclibPlain]);
        s2.sources[0].lines[0].instrumental = true;
        assert_eq!(p.choose("v", &s2), Some(Provider::LrclibPlain));
        assert_eq!(p.choose("v", &LyricsSet::default()), None);
    }

    #[test]
    fn line_synced_lyrics_are_preferred_then_plain_is_used_as_fallback() {
        let p = Prefs::load(&|_| None);
        let both = set(&[Provider::LrclibPlain, Provider::LrclibSynced]);
        assert_eq!(p.choose("v", &both), Some(Provider::LrclibSynced));
        let plain_only = set(&[Provider::LrclibPlain]);
        assert_eq!(p.choose("v", &plain_only), Some(Provider::LrclibPlain));
    }

    #[test]
    fn clock_never_steps_back_while_playing() {
        let mut c = Clock::default();
        let a = c.tick(10.0, true, 100.0, 1.0);
        let b = c.tick(10.0, true, 100.016, 1.0);
        let d = c.tick(9.99, true, 100.032, 1.0);
        assert!(b >= a && d >= b);

        assert_eq!(c.tick(50.0, true, 100.05, 1.0), 50.0);
    }

    #[test]
    fn clock_keeps_up_when_sped_up() {
        let mut c = Clock::default();
        let dt = 1.0 / 60.0;
        let mut shown = 0.0;
        for i in 0..600 {
            let t = i as f64 * dt;
            shown = c.tick(10.0 + t * 2.0, true, 100.0 + t, 2.0);
        }
        let pos = 10.0 + 599.0 * dt * 2.0;
        assert!((pos - shown).abs() < 0.005, "{}", pos - shown);
    }
}
