use super::{is_portrait, lyrics_panel_wanted};
use egui::{Vec2, vec2};

fn content(w: f32, h: f32) -> Vec2 {
    vec2(w - 64.0, h - 154.0)
}

#[test]
fn half_a_landscape_screen_stays_side_by_side() {
    for (w, h) in [
        (960.0, 1032.0),
        (1280.0, 1392.0),
        (1920.0, 2112.0),
        (960.0, 1152.0),
        (1280.0, 1552.0),
        (1128.0, 1456.0),
        (1920.0, 2512.0),
        (1536.0, 2000.0),
        (1720.0, 1392.0),
        (1146.0, 1392.0),
    ] {
        assert!(
            !is_portrait(content(w, h), false) && !is_portrait(content(w, h), true),
            "{w}×{h}"
        );
    }
}

#[test]
fn portrait_monitors_and_tall_windows_stack() {
    for (w, h) in [
        (1080.0, 1872.0),
        (864.0, 1488.0),
        (1440.0, 2512.0),
        (1200.0, 1872.0),
        (960.0, 1392.0),
        (960.0, 1659.0),
        (853.0, 1392.0),
    ] {
        assert!(is_portrait(content(w, h), false), "{w}×{h}");
    }
}

#[test]
fn near_the_line_it_keeps_what_it_was() {
    let c = vec2(1000.0, 1320.0);
    assert!(is_portrait(c, true));
    assert!(!is_portrait(c, false));
}

#[test]
fn lyrics_panel_holds_state_while_loading_and_tracks_lyrics_availability() {
    assert!(!lyrics_panel_wanted(None, true, false));
    assert!(!lyrics_panel_wanted(Some(false), true, false));

    assert!(lyrics_panel_wanted(Some(true), true, false));

    assert!(lyrics_panel_wanted(None, true, true));
    assert!(lyrics_panel_wanted(Some(false), false, true));
    assert!(!lyrics_panel_wanted(Some(false), true, true));
}
