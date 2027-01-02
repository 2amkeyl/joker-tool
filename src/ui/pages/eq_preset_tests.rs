#[test]
fn every_equalizer_preset_has_a_message() {
    for (name, _) in &crate::audio::eq::PRESETS {
        assert!(super::eq_preset_message(name).is_some(), "{name}");
    }
}
