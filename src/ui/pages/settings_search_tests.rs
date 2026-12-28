use super::*;

fn words(q: &str) -> Vec<String> {
    q.to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

#[test]
fn every_word_has_to_be_there_in_any_case() {
    assert!(words_match(&words("Always TOP"), "Window", "Always on top"));
    assert!(!words_match(
        &words("always discord"),
        "Window",
        "Always on top"
    ));
}

#[test]
fn a_section_s_name_counts_for_its_rows() {
    assert!(words_match(&words("network"), "Network", "Test connection"));
    assert!(words_match(
        &words("network test"),
        "Network",
        "Test connection"
    ));
}

fn section_with_a_row(q: &str) -> (bool, f32) {
    let ctx = egui::Context::default();
    let (mut ran, mut height) = (false, 0.0);
    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))),
        ..Default::default()
    };
    let mut output = ctx.run_ui(raw, |ui| {
        FILTER.set(SettingsFilter {
            words: words(q),
            ..Default::default()
        });
        let top = ui.cursor().top();
        settings_section(ui, "Window", None, None, |ui| {
            setting_row(
                ui,
                "Always on top",
                Some("Keeps the window above others."),
                |_| ran = true,
            );
        });
        height = ui.cursor().top() - top;
        FILTER.take();
    });
    output.textures_delta.clear();
    (ran, height)
}

#[test]
fn a_section_with_nothing_found_takes_no_room() {
    let (ran, height) = section_with_a_row("discord");
    assert!(!ran);
    assert_eq!(height, 0.0);
}

#[test]
fn a_section_with_a_match_shows_it() {
    let (ran, height) = section_with_a_row("window");
    assert!(ran);
    assert!(
        height > 60.0,
        "the heading and the row need room, got {height}"
    );
}

#[test]
fn rows_elsewhere_are_never_filtered() {
    assert!(!filtering());
    assert!(filter_hit("anything at all"));
}
