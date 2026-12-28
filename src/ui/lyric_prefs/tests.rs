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
    assert!(p.weight.is_none());
    let get = |k: &str| (k == "lyric_weight").then(|| "extra_bold".to_owned());
    let p = Prefs::load(&get);
    assert!(p.weight == Some(Weight::ExtraBold));
    let bad = |_k: &str| Some("NaN".to_owned());
    let p = Prefs::load(&bad);
    assert!(p.weight.is_none());
}

#[test]
fn lyrics_sources_are_fixed_to_lrclib_line_then_plain() {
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
    use crate::lyrics::{Line, Lyrics, Sync};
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
