use super::*;

fn song() -> Presence {
    Presence {
        video_id: "v1".into(),
        title: "Believer".into(),
        artist: "Imagine Dragons".into(),
        artist_id: Some("UC1".into()),
        album: Some("Evolve".into()),
        album_id: None,
        art: Some("https://img/1".into()),
        artist_pic: Some(Badge {
            name: "Imagine Dragons".into(),
            url: "https://img/a".into(),
        }),
        start_ms: 1000,
        end_ms: Some(200_000),
        paused: false,
    }
}

const SONG_URL: &str = "https://music.youtube.com/watch?v=v1";
const ARTIST_URL: &str = "https://music.youtube.com/channel/UC1";

#[test]
fn defaults_keep_the_old_card() {
    let c = Card::new(&song(), &Prefs::default());
    assert_eq!(
        c.lines[0],
        Some(Line {
            text: "Believer".into(),
            url: Some(SONG_URL.into())
        })
    );
    assert_eq!(
        c.lines[1],
        Some(Line {
            text: "Imagine Dragons".into(),
            url: None
        })
    );
    assert_eq!(c.lines[2].as_ref().map(|l| l.text.as_str()), Some("Evolve"));
    assert_eq!(c.times, Some((1000, Some(200_000))));
    let listen = crate::tr!("discord-listen-on-youtube");
    assert_eq!(c.buttons, vec![(listen, SONG_URL.to_owned())]);
    assert_eq!(c.status_text(), "Believer");
    assert_eq!(c.member_text(), "Believer - Imagine Dragons");
    assert_eq!(c.name(), APP_NAME);
}

#[test]
fn hidden_details_leave_only_the_name() {
    let prefs = Prefs {
        hide_details: true,
        app_name: " Music ".into(),
        ..Prefs::default()
    };
    let c = Card::new(&song(), &prefs);
    assert_eq!(
        c,
        Card {
            name: Some("Music".into()),
            status: Status::Name,
            ..Default::default()
        }
    );
    assert_eq!(c.status_text(), "Music");
}

#[test]
fn line_three_and_badge_need_the_art() {
    let prefs = Prefs {
        art: false,
        badge: BadgeShows::Artist,
        ..Prefs::default()
    };
    let c = Card::new(&song(), &prefs);
    assert!(c.lines[2].is_none() && c.badge.is_none() && c.art.is_none());
}

#[test]
fn badge_is_the_artists_picture() {
    let prefs = Prefs {
        badge: BadgeShows::Artist,
        ..Prefs::default()
    };
    let c = Card::new(&song(), &prefs);
    let a = serde_json::to_value(activity(&c)).unwrap();
    assert_eq!(a["assets"]["small_image"], "https://img/a");
    assert_eq!(a["assets"]["small_text"], "Imagine Dragons");

    let c = Card::new(
        &Presence {
            artist_pic: None,
            ..song()
        },
        &prefs,
    );
    let a = serde_json::to_value(activity(&c)).unwrap();
    assert!(a["assets"]["small_image"].is_null() && a["assets"]["large_image"] == "https://img/1");
}

#[test]
fn the_activity_always_carries_the_app_name() {
    let a = serde_json::to_value(activity(&Card::new(&song(), &Prefs::default()))).unwrap();
    assert_eq!(a["name"], APP_NAME);
    let custom = Prefs {
        app_name: "Mine".into(),
        ..Prefs::default()
    };
    let a = serde_json::to_value(activity(&Card::new(&song(), &custom))).unwrap();
    assert_eq!(a["name"], "Mine");
}

#[test]
fn app_icon_badge_uses_a_public_url_and_the_app_name() {
    assert!(ICON.starts_with("https://") && !ICON.contains("://localhost"));
    assert_eq!(APP_NAME, "Joker Tool");
    let prefs = Prefs {
        badge: BadgeShows::AppIcon,
        ..Prefs::default()
    };
    let a = serde_json::to_value(activity(&Card::new(&song(), &prefs))).unwrap();
    assert_eq!(a["assets"]["small_image"], ICON);
    assert_eq!(a["assets"]["small_text"], APP_NAME);
    let saved = serde_json::to_string(&BadgeShows::AppIcon).unwrap();
    assert_eq!(saved, "\"app_icon\"");
}

#[test]
fn card_without_art_shows_the_app_icon() {
    let prefs = Prefs {
        art: false,
        ..Prefs::default()
    };
    let a = serde_json::to_value(activity(&Card::new(&song(), &prefs))).unwrap();
    assert_eq!(a["assets"]["large_image"], ICON);
}

#[test]
fn badge_switch_saved_before_it_had_choices_still_loads() {
    let p: Prefs = serde_json::from_str(r#"{"badge":true}"#).unwrap();
    assert_eq!(p.badge, BadgeShows::Nothing);
    let p: Prefs = serde_json::from_str(r#"{"badge":false,"when_paused":true}"#).unwrap();
    assert_eq!((p.badge, p.when_paused), (BadgeShows::Nothing, true));
    let p: Prefs = serde_json::from_str(
        &serde_json::to_string(&Prefs {
            badge: BadgeShows::Artist,
            ..Prefs::default()
        })
        .unwrap(),
    )
    .unwrap();
    assert_eq!(p.badge, BadgeShows::Artist);
}

#[test]
fn button_goes_out_within_discords_limits() {
    let a = serde_json::to_value(activity(&Card::new(&song(), &Prefs::default()))).unwrap();
    let listen = crate::tr!("discord-listen-on-youtube");
    assert_eq!(
        a["buttons"],
        serde_json::json!([{ "label": listen, "url": SONG_URL }])
    );
    for page in Page::ALL {
        assert!(page.button().chars().count() <= 32, "{page:?}");
    }

    let c = Card::new(
        &song(),
        &Prefs {
            show_buttons: false,
            ..Prefs::default()
        },
    );
    assert!(c.buttons.is_empty());
    assert!(serde_json::to_value(activity(&c)).unwrap()["buttons"].is_null());
}

#[test]
fn same_card_allows_clock_drift_not_seeks_or_edits() {
    let prefs = Prefs::default();
    let c = Card::new(&song(), &prefs);
    let at = |start_ms: i64| {
        Card::new(
            &Presence {
                start_ms,
                end_ms: song().end_ms.map(|e| e + start_ms - song().start_ms),
                ..song()
            },
            &prefs,
        )
    };
    assert!(c.same(&at(song().start_ms + 150)));
    assert!(!c.same(&at(song().start_ms + 5_000)));
    assert!(!c.same(&Card::new(
        &song(),
        &Prefs {
            app_name: "Mine".into(),
            ..Prefs::default()
        }
    )));

    let paused = |start_ms: i64| {
        Card::new(
            &Presence {
                paused: true,
                start_ms,
                ..song()
            },
            &prefs,
        )
    };
    assert!(paused(0).same(&paused(60_000)));
}

#[test]
fn paused_drops_the_progress_bar() {
    let c = Card::new(
        &Presence {
            paused: true,
            ..song()
        },
        &Prefs::default(),
    );
    assert_eq!(c.times, None);
    assert!(Card::new(&song(), &Prefs::default()).times.is_some());
}

#[test]
fn links_and_buttons_skip_missing_pages() {
    let prefs = Prefs {
        lines: [Show::Album, Show::Artist, Show::Title],
        links: [true, true],
        art_link: true,
        buttons: [Page::Album, Page::Artist],
        ..Prefs::default()
    };
    let c = Card::new(&song(), &prefs);

    assert_eq!(c.lines[0].as_ref().and_then(|l| l.url.clone()), None);
    assert_eq!(
        c.lines[1].as_ref().and_then(|l| l.url.as_deref()),
        Some(ARTIST_URL)
    );
    assert_eq!(c.art_url.as_deref(), Some(SONG_URL));
    let view = crate::tr!("discord-view-artist");
    assert_eq!(c.buttons, vec![(view, ARTIST_URL.to_owned())]);
}

#[test]
fn same_button_twice_shows_once() {
    let prefs = Prefs {
        buttons: [Page::Song, Page::Song],
        ..Prefs::default()
    };
    assert_eq!(Card::new(&song(), &prefs).buttons.len(), 1);
}

#[test]
fn empty_status_line_falls_back_to_the_name() {
    let prefs = Prefs {
        lines: [Show::Nothing, Show::Artist, Show::Album],
        ..Prefs::default()
    };
    let c = Card::new(&song(), &prefs);
    assert_eq!((c.status, c.status_text()), (Status::Name, APP_NAME));
}

#[test]
fn prefs_saved_before_a_field_existed_still_load() {
    let p: Prefs = serde_json::from_str(r#"{"when_paused":true}"#).unwrap();
    assert_eq!(
        p,
        Prefs {
            when_paused: true,
            ..Prefs::default()
        }
    );
}
