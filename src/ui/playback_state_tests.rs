use super::*;

#[test]
fn playback_state_saved_by_older_versions_still_loads() {
    let old = r#"{"queue":[{"id":"a","title":"A","artists":[],"album":null,"duration":null,"thumbs":[],"track_nr":null,"plays":null,"music_video":true,"video":true}],"index":0,"position_ms":5000,"duration_ms":0,"video":{"playing_as":{"id":"b","title":"B","artists":[],"album":null,"duration":null,"thumbs":[],"track_nr":null,"plays":null}}}"#;
    let s: PlaybackSession = serde_json::from_str(old).unwrap();
    assert!(!s.queue[0].explicit);

    let saved = serde_json::to_string(&s).unwrap();
    assert!(
        !saved.contains("music_video")
            && !saved.contains("video")
            && !saved.contains("explicit")
            && !saved.contains("playing_as"),
        "{saved}"
    );

    assert!(!saved.contains("stands_for"), "{saved}");
    let stand_in = Track {
        stands_for: Some("u6Pr452s_2s".into()),
        explicit: true,
        ..s.queue[0].clone()
    };
    let back: Track = serde_json::from_str(&serde_json::to_string(&stand_in).unwrap()).unwrap();
    assert_eq!(back.stands_for.as_deref(), Some("u6Pr452s_2s"));
    assert!(back.explicit);
}
