use super::*;

#[test]
fn bindings_round_trip_through_disk() {
    let dir = std::env::temp_dir().join(format!("ytm-rs-hotkeys-{}", std::process::id()));
    let mut bindings = Bindings::default();
    bindings.set(
        Cmd::Next,
        HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyJ).into_string(),
    );
    bindings.save(&dir).unwrap();
    assert_eq!(Bindings::load(&dir), bindings);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_file_gives_the_defaults() {
    assert_eq!(
        Bindings::load(Path::new("no-such-folder-for-ytm-rs")),
        Bindings::default()
    );
}

#[test]
fn a_partial_file_keeps_the_defaults_for_the_rest() {
    let bindings: Bindings = serde_json::from_str(r#"{ "next": "control+alt+KeyJ" }"#).unwrap();
    assert_eq!(bindings.get(Cmd::Next), "control+alt+KeyJ");
    assert_eq!(bindings.get(Cmd::Prev), Bindings::default().get(Cmd::Prev));
}

#[test]
fn every_default_is_a_distinct_valid_combination() {
    let d = Bindings::default();

    let unassigned = [
        Cmd::Recognize,
        Cmd::MiniPlayer,
        Cmd::Shuffle,
        Cmd::Repeat,
        Cmd::Mute,
    ];
    for cmd in unassigned {
        assert_eq!(d.get(cmd), "");
        assert!(keycaps(d.get(cmd)).is_empty());
    }
    for cmd in Cmd::ALL.into_iter().filter(|c| !unassigned.contains(c)) {
        let hotkey: HotKey = d.get(cmd).parse().unwrap();
        assert!(safe_to_grab(hotkey.mods));
        assert_eq!(d.used_by(hotkey, cmd), None);
    }
}

#[test]
fn a_saved_combination_survives_its_own_string() {
    let hotkey = HotKey::new(Some(Modifiers::SHIFT | Modifiers::ALT), Code::Equal);
    assert_eq!(
        hotkey.into_string().parse::<HotKey>().unwrap().id(),
        hotkey.id()
    );
}

#[test]
fn used_by_finds_the_other_command_only() {
    let d = Bindings::default();
    let next: HotKey = d.get(Cmd::Next).parse().unwrap();
    assert_eq!(d.used_by(next, Cmd::Prev), Some(Cmd::Next));
    assert_eq!(d.used_by(next, Cmd::Next), None);
}

#[test]
fn typing_keys_are_not_safe_to_grab() {
    assert!(!safe_to_grab(Modifiers::empty()));
    assert!(!safe_to_grab(Modifiers::SHIFT));
    assert!(safe_to_grab(Modifiers::SHIFT | Modifiers::ALT));
    assert!(safe_to_grab(Modifiers::CONTROL));
}

#[test]
fn keycaps_read_like_the_keyboard() {
    let alt = { "Alt" };
    assert_eq!(keycaps("shift+alt+KeyP"), [alt, "Shift", "P"]);
    assert_eq!(keycaps("control+Digit7"), ["Ctrl", "7"]);
    assert_eq!(keycaps("alt+Equal"), [alt, "="]);
    assert_eq!(keycaps("alt+F9"), [alt, "F9"]);
    assert_eq!(keycaps("not a key"), ["not a key"]);
}
