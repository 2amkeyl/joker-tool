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
