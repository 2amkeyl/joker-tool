use super::*;

#[test]
fn own_playlist_sorts_come_from_the_menu() {
    let item = |title: &str, on: bool, action: Value| json!({"title": title, "selected": on, "serviceEndpoint": {"playlistEditEndpoint": {"playlistId": "PL1", "actions": [action]}}});
    let shelf = json!({"header": {"musicSideAlignedItemRenderer": {"startItems": [{"sortFilterSubMenuRenderer": {"subMenuItems": [
        item("Manual ordering", false, json!({"action": "ACTION_SET_PLAYLIST_VIDEO_ORDER", "playlistVideoOrder": 0})),
        item("Newest first", true, json!({"action": "ACTION_SET_PLAYLIST_VIDEO_ORDER", "playlistVideoOrder": 1})),
        item("Title", false, json!({"action": "ACTION_SET_PLAYLIST_DYNAMIC_SORT_PREFERENCE", "playlistDynamicSortPreference": 1})),
    ]}}]}}});
    let s = sorts(&shelf);
    let got: Vec<(&str, bool, bool)> = s
        .iter()
        .map(|s| (s.name.as_str(), s.on, s.manual))
        .collect();
    assert_eq!(
        got,
        [
            ("Manual ordering", false, true),
            ("Newest first", true, false),
            ("Title", false, false)
        ]
    );
    assert_eq!(s[1].actions[0]["playlistVideoOrder"], 1);

    let liked = json!({"header": {"musicSideAlignedItemRenderer": {"startItems": [{"sortFilterSubMenuRenderer": {"subMenuItems": [{"title": "Newest first", "selected": true}]}}]}}});
    assert!(sorts(&liked).is_empty());
}

#[test]
fn moods_and_genres_are_read_with_their_categories() {
    let button = |name: &str, params: &str| {
        json!({"musicNavigationButtonRenderer": {"buttonText": {"runs": [{"text": name}]}, "solid": {"leftStripeColor": 4288988671u64},
            "clickCommand": {"browseEndpoint": {"browseId": "FEmusic_moods_and_genres_category", "params": params}}}})
    };
    let grid = |title: &str, items: Vec<Value>| json!({"gridRenderer": {"header": {"gridHeaderRenderer": {"title": {"runs": [{"text": title}]}}}, "items": items}});
    let v = json!({"contents": {"singleColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [
        grid("Moods & moments", vec![button("Chill", "p1"), button("Focus", "p2")]),
        grid("Genres", vec![button("Rock", "p3")]),
        grid("Empty", vec![]),
    ]}}}}]}}});
    let groups = super::parse_moods(&v);
    assert_eq!(
        groups.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(),
        ["Moods & moments", "Genres"]
    );
    assert_eq!(
        (
            groups[0].moods[1].title.as_str(),
            groups[0].moods[1].params.as_str(),
            groups[0].moods[1].color
        ),
        ("Focus", "p2", 0xFFA4_C5FF)
    );
    let page = json!({"header": {"musicHeaderRenderer": {"title": {"runs": [{"text": "Chill"}]}}},
    "contents": {"singleColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [
        {"musicCarouselShelfRenderer": {"header": {"musicCarouselShelfBasicHeaderRenderer": {"title": {"runs": [{"text": "Coffee shop blends"}]}}},
            "contents": [{"musicTwoRowItemRenderer": {"title": {"runs": [{"text": "Mellow"}]}, "navigationEndpoint": {"browseEndpoint": {"browseId": "VLRDCLAK5uy_x", "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_PLAYLIST"}}}}}}]}}
    ]}}}}]}}});
    let m = super::parse_mood(&page, "p1");
    assert_eq!(
        (
            m.title.as_str(),
            m.shelves.len(),
            m.shelves[0].title.as_str()
        ),
        ("Chill", 1, "Coffee shop blends")
    );
}

#[test]
fn past_searches_come_with_their_remove_token() {
    let v = json!({"contents": [
        {"searchSuggestionsSectionRenderer": {"contents": [
            {"historySuggestionRenderer": {"suggestion": {"runs": [{"text": "lo", "bold": true}, {"text": "fi beats"}]},
                "serviceEndpoint": {"feedbackEndpoint": {"feedbackToken": "tok"}},
                "navigationEndpoint": {"searchEndpoint": {"query": "lofi beats"}}}},
            {"searchSuggestionRenderer": {"suggestion": {"runs": [{"text": "lo"}, {"text": "ve songs"}]}}}
        ]}},
        {"searchSuggestionsSectionRenderer": {"contents": [{"musicResponsiveListItemRenderer": {}}]}}
    ]});
    assert_eq!(
        parse_suggestions(&v),
        [Suggestion {
            text: "love songs".into()
        }]
    );
}

#[test]
fn suggestions_offer_the_songs_artists_and_albums_they_mean() {
    let browse = |id: &str, kind: &str| json!({"browseEndpoint": {"browseId": id, "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": kind}}}});
    let col = |runs: Value| json!({"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": runs}}});
    let thumb = json!({"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [{"url": "https://lh3.googleusercontent.com/qLhu6P", "width": 60, "height": 60}]}}});
    let daft = browse("UCRr1xG_2WIDs18a6cIiCxeA", "MUSIC_PAGE_TYPE_ARTIST");
    let artist = json!({"musicResponsiveListItemRenderer": {"thumbnail": thumb, "navigationEndpoint": daft,
            "flexColumns": [col(json!([{"text": "Daft Punk"}])), col(json!([{"text": "65.2M monthly audience"}]))]}});
    let song = |kind: &str, id: &str, title: &str, count: &str| {
        let watch = json!({"watchEndpoint": {"videoId": id, "watchEndpointMusicSupportedConfigs": {"watchEndpointMusicConfig": {"musicVideoType": "MUSIC_VIDEO_TYPE_ATV"}}}});
        json!({"musicResponsiveListItemRenderer": {"thumbnail": thumb, "navigationEndpoint": watch, "playlistItemData": {"videoId": id},
                "flexColumns": [col(json!([{"text": title, "navigationEndpoint": watch}])),
                    col(json!([{"text": kind}, {"text": " • "}, {"text": "Daft Punk", "navigationEndpoint": daft}, {"text": " • "}, {"text": count}]))]}})
    };
    let album = json!({"musicResponsiveListItemRenderer": {"thumbnail": thumb, "navigationEndpoint": browse("MPREb_ram", "MUSIC_PAGE_TYPE_ALBUM"),
            "flexColumns": [col(json!([{"text": "Random Access Memories"}])),
                col(json!([{"text": "Album"}, {"text": " • "}, {"text": "Daft Punk", "navigationEndpoint": daft}, {"text": " • "}, {"text": "2013"}]))]}});
    let answer = |rows: Vec<Value>| {
        json!({"contents": [
            {"searchSuggestionsSectionRenderer": {"contents": [{"searchSuggestionRenderer": {"suggestion": {"runs": [{"text": "daft punk"}]}}}]}},
            {"searchSuggestionsSectionRenderer": {"contents": rows}}
        ]})
    };
    let hits = parse_suggested_hits(&answer(vec![
        artist,
        song(
            "Song",
            "JhulBGMA7G4",
            "Harder, Better, Faster, Stronger",
            "401M plays",
        ),
        album,
    ]));
    let shown: Vec<_> = hits
        .iter()
        .map(|c| (c.title.as_str(), c.subtitle.as_str(), c.round))
        .collect();
    assert_eq!(
        shown,
        [
            ("Daft Punk", "65.2M monthly audience", true),
            (
                "Harder, Better, Faster, Stronger",
                "Song • Daft Punk • 401M plays",
                false
            ),
            ("Random Access Memories", "Album • Daft Punk • 2013", false)
        ]
    );
    assert!(matches!(&hits[0].target, Target::Artist(id) if id == "UCRr1xG_2WIDs18a6cIiCxeA"));
    assert!(matches!(&hits[2].target, Target::Album(id) if id == "MPREb_ram"));
    let Target::Song(t) = &hits[1].target else {
        panic!("a song plays")
    };
    assert_eq!(
        (t.id.as_str(), t.artist_line().as_str()),
        ("JhulBGMA7G4", "Daft Punk")
    );
    assert!(!hits[0].thumbs.is_empty() && !t.thumbs.is_empty());

    let hits = parse_suggested_hits(&answer(vec![song(
        "Canción",
        "wU26xVT_vBU",
        "One More Time",
        "860 M de reproducciones",
    )]));
    let Target::Song(t) = &hits[0].target else {
        panic!("a song plays")
    };
    assert_eq!(
        t.artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>(),
        ["Daft Punk"]
    );

    assert!(
        parse_suggested_hits(
            &json!({"contents": [{"searchSuggestionsSectionRenderer": {"contents": []}}]})
        )
        .is_empty()
    );
}

const SEARCH_ROW: &str = r#"{"musicResponsiveListItemRenderer":{"thumbnail":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[{"url":"https://yt3.googleusercontent.com/JzRduI","width":60,"height":60}]}}},"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Blinding Lights","navigationEndpoint":{"watchEndpoint":{"videoId":"_l3v7ZyJZUI"}}}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Emily Dawn","navigationEndpoint":{"browseEndpoint":{"browseId":"UCpTBon3nXs5Y4OuFVr2q6Ug","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}},{"text":", "},{"text":"Vive","navigationEndpoint":{"browseEndpoint":{"browseId":"UCZOyQvwe70uoAMFSoUyWJWw","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}},{"text":" & "},{"text":"Sandy Beach","navigationEndpoint":{"browseEndpoint":{"browseId":"UCgWx_rcbegYfQuvrkwqKdEw","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}},{"text":" • "},{"text":"Blinding Lights","navigationEndpoint":{"browseEndpoint":{"browseId":"MPREb_91LK9pVGLhy","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ALBUM"}}}}},{"text":" • "},{"text":"2:52"}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"2.8K plays"}]}}}],"playlistItemData":{"videoId":"_l3v7ZyJZUI"}}}"#;
const PLAYLIST_ROW: &str = r#"{"musicResponsiveListItemRenderer":{"thumbnail":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[{"url":"https://yt3.googleusercontent.com/Xl4q7A","width":60,"height":60}]}}},"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Universe...","navigationEndpoint":{"watchEndpoint":{"videoId":"F9apex1lPEw","playlistId":"RDCLAK5uy_mPolD_J22gS1SKxufARWcTZd1UrAH_0ZI"}}}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"R3HAB","navigationEndpoint":{"browseEndpoint":{"browseId":"UCjpBcfMn2g8afa3XIZmS3mw","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}},{"text":" & "},{"text":"Jason Stephenson"}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"259K plays"}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Dream inside a dream…","navigationEndpoint":{"browseEndpoint":{"browseId":"MPREb_t6uDCi8Ljsr","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ALBUM"}}}}}]}}}],"fixedColumns":[{"musicResponsiveListItemFixedColumnRenderer":{"text":{"runs":[{"text":"1:52"}]}}}],"playlistItemData":{"videoId":"F9apex1lPEw"}}}"#;
const ALBUM_ROW: &str = r#"{"musicResponsiveListItemRenderer":{"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Alone Again","navigationEndpoint":{"watchEndpoint":{"videoId":"JH398xAYpZA","playlistId":"OLAK5uy_l4UqNJCpAF3kNaV37LHdRc_A07MmVdiSU"}}}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"54M plays"}]}}}],"fixedColumns":[{"musicResponsiveListItemFixedColumnRenderer":{"text":{"runs":[{"text":"4:11"}]}}}],"playlistItemData":{"videoId":"JH398xAYpZA"},"index":{"runs":[{"text":"1"}]}}}"#;
const QUICK_PICK: &str = r#"{"musicResponsiveListItemRenderer":{"thumbnail":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[{"url":"https://yt3.googleusercontent.com/r6AM19","width":60,"height":60}]}}},"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"地味な色 - Sober Color","navigationEndpoint":{"watchEndpoint":{"videoId":"ccOWvt_7Xig","playlistId":"RDAMVMccOWvt_7Xig"}}}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"mei ehara","navigationEndpoint":{"browseEndpoint":{"browseId":"UC6E1po8d95GkLmZD2azY9Ig","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}},{"text":" • "},{"text":"37K plays"}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Sway","navigationEndpoint":{"browseEndpoint":{"browseId":"MPREb_ZVsoTQ0vbS4","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ALBUM"}}}}}]}}}],"playlistItemData":{"videoId":"ccOWvt_7Xig"}}}"#;
const PANEL_ITEM: &str = r#"{"playlistPanelVideoRenderer":{"title":{"runs":[{"text":"Resonance"}]},"longBylineText":{"runs":[{"text":"Home","navigationEndpoint":{"browseEndpoint":{"browseId":"UCfWnoT0YX8RfjFaXmg2Eq5g","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}},{"text":" • "},{"text":"Odyssey","navigationEndpoint":{"browseEndpoint":{"browseId":"MPREb_83fMW9gQPxu","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ALBUM"}}}}},{"text":" • "},{"text":"2014"}]},"thumbnail":{"thumbnails":[{"url":"https://yt3.googleusercontent.com/S6e6T4","width":60,"height":60}]},"lengthText":{"runs":[{"text":"3:33"}]},"navigationEndpoint":{"watchEndpoint":{"videoId":"aBhrEv5Z7uc","playlistId":"RDAMVMJ7p4bzqLvCw","index":3}},"videoId":"aBhrEv5Z7uc"}}"#;
const ARTIST_ROW: &str = r#"{"musicResponsiveListItemRenderer":{"thumbnail":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[{"url":"https://lh3.googleusercontent.com/U-SAmN","width":60,"height":60}]}}},"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"The Weeknd"}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Artist"},{"text":" • "},{"text":"239M monthly audience"}]}}}],"navigationEndpoint":{"browseEndpoint":{"browseId":"UClYV6hHlupm_S_ObS1W-DYw","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}}}"#;

fn row(s: &str) -> Value {
    serde_json::from_str::<Value>(s).unwrap()["musicResponsiveListItemRenderer"].clone()
}

fn names(t: &Track) -> Vec<&str> {
    t.artists.iter().map(|a| a.name.as_str()).collect()
}

#[test]
fn search_row_has_artists_album_length_and_plays() {
    let t = list_item(&row(SEARCH_ROW)).unwrap();
    assert_eq!(names(&t), ["Emily Dawn", "Vive", "Sandy Beach"]);
    assert!(t.artists.iter().all(|a| a.id.is_some()));
    assert_eq!(
        t.album.as_ref().map(|a| a.name.as_str()),
        Some("Blinding Lights")
    );
    assert_eq!(t.duration, Some(172));
    assert_eq!(t.plays, Some(2_800));
}

#[test]
fn search_pages_carry_their_rows_and_the_next_token() {
    let item = || json!({"musicResponsiveListItemRenderer": row(SEARCH_ROW)});

    let first = json!({"contents": {"tabbedSearchResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [{"musicShelfRenderer": {
        "contents": [item(), item()],
        "continuations": [{"nextContinuationData": {"continuation": "P2"}}],
    }}]}}}}]}}});
    let page = track_page(&first);
    assert_eq!(page.tracks.len(), 2);
    assert_eq!(page.continuation.as_deref(), Some("P2"));

    let more = json!({"continuationContents": {"musicShelfContinuation": {
        "contents": [item()],
        "continuations": [{"nextContinuationData": {"continuation": "P3"}}],
    }}});
    let page = track_page(&more);
    assert_eq!(page.tracks.len(), 1);
    assert_eq!(page.continuation.as_deref(), Some("P3"));

    let appended = json!({"onResponseReceivedActions": [{"appendContinuationItemsAction": {"continuationItems": [
        item(),
        {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "P4"}}}},
    ]}}]});
    let page = track_page(&appended);
    assert_eq!(page.tracks.len(), 1);
    assert_eq!(page.continuation.as_deref(), Some("P4"));

    let last = json!({"continuationContents": {"musicShelfContinuation": {"contents": [item()]}}});
    let page = track_page(&last);
    assert_eq!(page.tracks.len(), 1);
    assert_eq!(page.continuation, None);
}

#[test]
fn playlist_row_keeps_unlinked_artists() {
    let t = list_item(&row(PLAYLIST_ROW)).unwrap();
    assert_eq!(names(&t), ["R3HAB", "Jason Stephenson"]);
    assert_eq!(t.artists[0].id.as_deref(), Some("UCjpBcfMn2g8afa3XIZmS3mw"));
    assert_eq!(t.artists[1].id, None);
    assert_eq!(
        t.album.as_ref().and_then(|a| a.id.as_deref()),
        Some("MPREb_t6uDCi8Ljsr")
    );
    assert_eq!((t.duration, t.plays), (Some(112), Some(259_000)));
}

#[test]
fn album_row_has_number_and_no_artists() {
    let t = list_item(&row(ALBUM_ROW)).unwrap();
    assert_eq!(
        (t.title.as_str(), t.track_nr, t.duration),
        ("Alone Again", Some(1), Some(251))
    );
    assert!(t.artists.is_empty());
}

fn liked_row(id: &str, liked: &str) -> Value {
    let watch = json!({"watchEndpoint": {"videoId": id, "watchEndpointMusicSupportedConfigs": {"watchEndpointMusicConfig": {"musicVideoType": "MUSIC_VIDEO_TYPE_ATV"}}}});
    let unlike = json!({"menuServiceItemRenderer": {"text": {"runs": [{"text": "Remove from playlist"}]}, "serviceEndpoint": {"likeEndpoint": {"status": "INDIFFERENT", "target": {"videoId": liked}}}}});
    json!({
        "playlistItemData": {"videoId": id, "playlistSetVideoId": "56B44F6D10557CC6"},
        "flexColumns": [
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Теплая ночь", "navigationEndpoint": watch}]}}},
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Гиксекот"}]}}}
        ],
        "overlay": {"musicItemThumbnailOverlayRenderer": {"content": {"musicPlayButtonRenderer": {"playNavigationEndpoint": watch}}}},
        "menu": {"menuRenderer": {"items": [unlike]}}
    })
}

#[test]
fn a_liked_video_listed_as_its_song_knows_its_video() {
    let t = list_item(&liked_row("R5Wv-eZD1l8", "u6Pr452s_2s")).unwrap();
    assert_eq!(
        (t.id.as_str(), t.stands_for.as_deref()),
        ("R5Wv-eZD1l8", Some("u6Pr452s_2s"))
    );
}

#[test]
fn a_liked_song_stands_for_nothing_else() {
    assert_eq!(
        list_item(&liked_row("R5Wv-eZD1l8", "R5Wv-eZD1l8"))
            .unwrap()
            .stands_for,
        None
    );
}

#[test]
fn quick_pick_artist_is_not_its_play_count() {
    let t = list_item(&row(QUICK_PICK)).unwrap();
    assert_eq!(names(&t), ["mei ehara"]);
    assert_eq!(t.plays, Some(37_000));
    assert_eq!(t.album.as_ref().map(|a| a.name.as_str()), Some("Sway"));
}

#[test]
fn panel_item_parses_a_track() {
    let v: Value = serde_json::from_str(PANEL_ITEM).unwrap();
    let t = panel_item(&v["playlistPanelVideoRenderer"]).unwrap();
    assert!(!t.id.is_empty() && !t.title.is_empty());
    assert!(!t.artists.is_empty() && t.album.is_some() && t.duration.is_some());
}

#[test]
fn artist_search_row_becomes_a_round_card() {
    let c = list_card(&row(ARTIST_ROW)).unwrap();
    assert_eq!(c.target, Target::Artist("UClYV6hHlupm_S_ObS1W-DYw".into()));
    assert_eq!(
        (c.title.as_str(), c.subtitle.as_str(), c.round),
        ("The Weeknd", "239M monthly audience", true)
    );
}

#[test]
fn album_header() {
    let v = json!({"contents": {"twoColumnBrowseResultsRenderer": {
        "tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [{"musicResponsiveHeaderRenderer": {
            "title": {"runs": [{"text": "After Hours"}]},
            "subtitle": {"runs": [{"text": "Album"}, {"text": " • "}, {"text": "2020"}]},
            "straplineTextOne": {"runs": [{"text": "The Weeknd", "navigationEndpoint": {"browseEndpoint": {"browseId": "UCw"}}}]},
            "buttons": [{"musicPlayButtonRenderer": {"playNavigationEndpoint": {"watchPlaylistEndpoint": {"playlistId": "OLAK5uy_x"}}}}]
        }}]}}}}],
        "secondaryContents": {"sectionListRenderer": {"contents": [{"musicShelfRenderer": {"contents": [serde_json::from_str::<Value>(ALBUM_ROW).unwrap()]}}]}}
    }}});
    let a = parse_album(&v, "MPREb_x").unwrap();
    assert_eq!(a.subtitle, "Album • The Weeknd • 2020");
    let t = &a.tracks[0];
    assert_eq!(t.artists[0].name, "The Weeknd");
    assert_eq!(
        t.album.as_ref().and_then(|l| l.id.as_deref()),
        Some("MPREb_x")
    );
}

fn album_row(id: &str, title: &str, kind: &str) -> Value {
    let watch = json!({"watchEndpoint": {"videoId": id, "watchEndpointMusicSupportedConfigs": {"watchEndpointMusicConfig": {"musicVideoType": kind}}}});
    json!({"musicResponsiveListItemRenderer": {
        "flexColumns": [{"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": title, "navigationEndpoint": watch}]}}}],
        "playlistItemData": {"videoId": id},
    }})
}

#[test]
fn a_guest_credited_in_another_language_is_harmless() {
    assert!(qualifiers_agree("Wake Me Up (avec Justice)", "Wake Me Up"));
    assert!(qualifiers_agree(
        "Tití Me Preguntó (con Bad Bunny)",
        "Tití Me Preguntó"
    ));
    assert!(!qualifiers_agree("Wake Me Up (Remix)", "Wake Me Up"));
    assert!(
        !qualifiers_agree("Song (Part 2)", "Song")
            && !qualifiers_agree("Song (Part 1)", "Song (Part 2)")
    );
}

#[tokio::test]
#[ignore]
async fn song_plays_live() {
    let api = crate::ytmapi::Api::new(&std::env::temp_dir().join("Joker Tool-song-plays-test"));
    let artist = |name: &str| {
        vec![Link {
            name: name.into(),
            id: None,
        }]
    };
    let song = |id: &str, title: &str, by: &str| Track {
        id: id.into(),
        title: title.into(),
        artists: artist(by),
        ..Default::default()
    };
    for t in [song(
        "L3XPdkm2F9Q",
        "独り言 - Hitori Goto",
        "Asagaya Romantics",
    )] {
        let plays = song_plays(&api, &t).await.unwrap();
        println!("{} {}: {plays:?}", t.id, t.title);
        assert!(
            plays.is_some_and(|n| n > 0),
            "{} should have plays",
            t.title
        );
    }
}

#[tokio::test]
#[ignore]
async fn links_live() {
    let api = crate::ytmapi::Api::new(&std::env::temp_dir().join("Joker Tool-links-test"));
    assert_eq!(
        super::song(&api, "lYBUbBu4W08", false)
            .await
            .unwrap()
            .unwrap()
            .title,
        "Never Gonna Give You Up"
    );
    assert_eq!(super::song(&api, "zzzzzzzzzzz", false).await.unwrap(), None);
    assert_eq!(
        resolve(&api, "https://music.youtube.com/@RickAstleyYT")
            .await
            .unwrap(),
        Some(Target::Artist("UCuAXFkgsw1L7xaCfnd5JJOw".into()))
    );
    let album = "https://music.youtube.com/playlist?list=OLAK5uy_nmDUsWOMoEcz0SsVqUwir0oxu-k1oUyXE";
    assert_eq!(
        resolve(&api, album).await.unwrap(),
        Some(Target::Album("MPREb_dcYZhAh5urI".into()))
    );
    assert_eq!(
        resolve(&api, "https://music.youtube.com/@doesnotexist123456789xyz")
            .await
            .unwrap(),
        None
    );
}

#[test]
fn playlist_header_owner_count_and_next_page() {
    let v = json!({"contents": {"twoColumnBrowseResultsRenderer": {
        "tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [{"musicResponsiveHeaderRenderer": {
            "title": {"runs": [{"text": "Official Videos"}]},
            "secondSubtitle": {"runs": [{"text": "22M views"}, {"text": " • "}, {"text": "1,046 tracks"}]},
            "facepile": {"avatarStackViewModel": {"text": {"content": "The Weeknd"}, "rendererContext": {"commandContext": {"onTap": {"innertubeCommand": {"browseEndpoint": {"browseId": "UC0"}}}}}}}
        }}]}}}}],
        "secondaryContents": {"sectionListRenderer": {"contents": [{"musicPlaylistShelfRenderer": {"contents": [
            serde_json::from_str::<Value>(PLAYLIST_ROW).unwrap(),
            {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "NEXT"}}}}
        ]}}]}}
    }}});
    let (p, token, count) = parse_playlist(&v, "PLx").unwrap();
    assert_eq!(count, Some(1046));
    assert_eq!(p.byline(), "The Weeknd • 1046 bài hát");
    assert_eq!(p.artists[0].id.as_deref(), Some("UC0"));
    assert_eq!(p.tracks.len(), 1);
    assert_eq!(token.as_deref(), Some("NEXT"));
}

#[test]
fn artist_songs_from_your_library() {
    let song = |id: &str, title: &str| {
        json!({"musicTwoRowItemRenderer": {
            "title": {"runs": [{"text": title}]},
            "subtitle": {"runs": [{"text": "Song"}, {"text": " • "}, {"text": "Ashe", "navigationEndpoint": {"browseEndpoint": {"browseId": "UCa",
                "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ARTIST"}}}}}]},
            "navigationEndpoint": {"watchEndpoint": {"videoId": id, "watchEndpointMusicSupportedConfigs": {"watchEndpointMusicConfig": {"musicVideoType": "MUSIC_VIDEO_TYPE_ATV"}}}}
        }})
    };
    let shelf = |title: Value, items: Vec<Value>| json!({"musicCarouselShelfRenderer": {"header": {"musicCarouselShelfBasicHeaderRenderer": {"title": title}}, "contents": items}});

    let library = json!({"runs": [{"text": "Aus deiner Mediathek", "navigationEndpoint": {"browseEndpoint": {"browseId": "MPLAUCa", "params": "ggMCCAI%3D"}}}]});
    let v = json!({
        "header": {"musicImmersiveHeaderRenderer": {"title": {"runs": [{"text": "Ashe"}]}}},
        "contents": {"singleColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [
            shelf(json!({"runs": [{"text": "Videos"}]}), vec![song("vvvvvvvvvvv", "A video")]),
            shelf(library, vec![song("aaaaaaaaaaa", "Moral of the Story"), song("bbbbbbbbbbb", "Till Forever Falls Apart")]),
        ]}}}}]}}
    });
    let page = parse_artist(&v, "UCa").unwrap();
    let ids: Vec<&str> = page
        .library
        .iter()
        .filter_map(|c| {
            if let Target::Song(t) = &c.target {
                Some(t.id.as_str())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(ids, ["aaaaaaaaaaa", "bbbbbbbbbbb"]);
    assert_eq!(page.library[0].title, "Moral of the Story");
    assert_eq!(
        page.library[0].links.first().and_then(|l| l.id.as_deref()),
        Some("UCa")
    );

    assert!(page.albums.is_empty() && page.playlists.is_empty() && page.similar.is_empty());

    let mut out = v.clone();
    out["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"].as_array_mut().unwrap().pop();
    assert!(parse_artist(&out, "UCa").unwrap().library.is_empty());
}

#[test]
fn counts_and_lengths() {
    assert_eq!(count("3.6B plays"), Some(3_600_000_000));
    assert_eq!(count("40.1M"), Some(40_100_000));
    assert_eq!(count("1,234 views"), Some(1_234));
    assert_eq!(parse_duration("1:02:03"), Some(3723));
    assert!(!looks_like_duration("Blinding Lights"));
}

#[test]
fn counts_in_other_languages() {
    assert_eq!(count("再生回数 966万 回"), Some(9_660_000));
    assert_eq!(count("月間視聴者数: 1.56億 人"), Some(156_000_000));
    assert_eq!(count("1968回視聴"), Some(1_968));
    assert_eq!(count("조회수 3.2만회"), Some(32_000));
    assert_eq!(count("1,2 Mio. Aufrufe"), Some(1_200_000));
    assert_eq!(count("12.345 Aufrufe"), Some(12_345));
    assert_eq!(count("3,4 Md lectures"), Some(3_400_000_000));
    assert_eq!(count("Tocou 13 mi vezes"), Some(13_000_000));
    assert_eq!(count("3,82 тыс."), Some(3_820));
    assert_eq!(count("2,5 mil M reproducciones"), Some(2_500_000_000));
    assert_eq!(count("12 mil reproducciones"), Some(12_000));
    assert_eq!(count("103 rb subscriber"), Some(103_000));
    assert_eq!(count("7,22\u{a0}jt"), Some(7_220_000));
    assert_eq!(count("1,2 jt kali ditonton"), Some(1_200_000));
    assert_eq!(count("1,2\u{a0}M pemutaran"), Some(1_200_000_000));
    assert_eq!(count("1,8\u{a0}M x ditonton"), Some(1_800_000_000));
    assert_eq!(count("2,5 mlr kali ditonton"), Some(2_500_000_000));

    assert_eq!(count("1.5"), None);
}

#[test]
fn years_and_song_counts_in_other_languages() {
    assert!(is_year("2020") && is_year("2024年") && is_year("2024년"));
    assert!(!is_year("20245") && !is_year("2020s") && !is_year("3:05") && !is_year("2024!"));
    let subtitle = |parts: &[&str]| json!({"runs": parts.iter().map(|t| json!({"text": t})).collect::<Vec<_>>()});
    assert_eq!(
        song_count(&subtitle(&["39 曲", " • ", "2 時間 28 分"])),
        Some(39)
    );
    assert_eq!(
        song_count(&subtitle(&[
            "1.2K views",
            " • ",
            "39 songs",
            " • ",
            "2+ hours"
        ])),
        Some(39)
    );
    assert_eq!(
        song_count(&subtitle(&[
            "12 k vues",
            " • ",
            "1 234 titres",
            " • ",
            "3 heures"
        ])),
        Some(1_234)
    );
    assert_eq!(
        song_count(&subtitle(&["عدد الأغاني: 125", " • ", "أكثر من 6 ساعة"])),
        Some(125)
    );
}

#[test]
fn artists_joined_by_a_word_in_another_language() {
    let artist = |name: &str| {
        json!({"text": name, "navigationEndpoint": {"browseEndpoint": {"browseId": format!("UC{name}"),
            "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ARTIST"}}}}})
    };
    let names = |v: Vec<Link>| v.into_iter().map(|l| l.name).collect::<Vec<_>>();
    for joiner in [" und ", " et ", " 및 ", "、", " & "] {
        let strap = json!({"runs": [artist("A"), {"text": joiner}, artist("B")]});
        assert_eq!(names(links(&strap)), ["A", "B"], "{joiner}");
    }

    assert_eq!(
        names(links(
            &json!({"runs": [artist("A"), {"text": ", "}, {"text": "B"}, {"text": " & "}, artist("C")]})
        )),
        ["A", "B", "C"]
    );
}

#[test]
fn japanese_song_row_has_its_plays() {
    let r = json!({
        "flexColumns": [
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "咲き誇れ", "navigationEndpoint": {"watchEndpoint": {"videoId": "aaaaaaaaaaa",
                "watchEndpointMusicSupportedConfigs": {"watchEndpointMusicConfig": {"musicVideoType": "MUSIC_VIDEO_TYPE_ATV"}}}}}]}}},
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "LE SSERAFIM", "navigationEndpoint": {"browseEndpoint": {"browseId": "UCx",
                "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ARTIST"}}}}}, {"text": "、"}, {"text": "YOASOBI", "navigationEndpoint": {"browseEndpoint": {"browseId": "UCy",
                "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ARTIST"}}}}}]}}},
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "再生回数 966万 回"}]}}}
        ]
    });
    let t = list_item(&r).unwrap();
    assert_eq!(names(&t), ["LE SSERAFIM", "YOASOBI"]);
    assert_eq!(t.plays, Some(9_660_000));
}

#[test]
fn japanese_artist_search_row_drops_its_kind() {
    let r = row(&ARTIST_ROW
        .replace("\"Artist\"", "\"アーティスト\"")
        .replace("239M monthly audience", "月間視聴者数: 4260万 人"));
    assert_eq!(list_card(&r).unwrap().subtitle, "月間視聴者数: 4260万 人");
}

#[test]
fn listen_again_is_told_by_the_accounts_channel() {
    let card = json!({"musicTwoRowItemRenderer": {"title": {"runs": [{"text": "Mellow"}]}, "navigationEndpoint": {"browseEndpoint": {"browseId": "VLRDCLAK5uy_x",
            "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_PLAYLIST"}}}}}});
    let shelf_with = |on_tap: Value| {
        json!({"musicCarouselShelfRenderer": {"header": {"musicCarouselShelfBasicHeaderRenderer": {
            "title": {"runs": [{"text": "もう一度聴く"}]}, "thumbnail": {"musicThumbnailRenderer": {"onTap": on_tap}}}}, "contents": [card.clone()]}})
    };
    let channel = json!({"browseEndpoint": {"browseId": "UCme", "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_USER_CHANNEL"}}}});
    assert!(shelf(&shelf_with(channel)).unwrap().own);
    assert!(!shelf(&shelf_with(Value::Null)).unwrap().own);
}

fn song(title: &str, artists: &[&str], secs: u32) -> Track {
    Track {
        id: title.into(),
        title: title.into(),
        artists: artists
            .iter()
            .map(|a| Link {
                name: a.to_string(),
                id: None,
            })
            .collect(),
        duration: Some(secs),
        ..Default::default()
    }
}

fn video(title: &str, artists: &[&str], secs: u32) -> Track {
    song(title, artists, secs)
}

#[test]
fn lyrics_are_looked_up_by_the_bare_title_and_first_artist() {
    let v = video(
        "Dua Lipa - Levitating (feat. DaBaby) (Official Music Video)",
        &["Dua Lipa", "DaBaby"],
        203,
    );
    assert_eq!(
        lyrics_names(&v),
        ("Levitating".to_owned(), "Dua Lipa".to_owned())
    );

    assert_eq!(
        lyrics_names(&song(
            "Together Forever (2022 Remaster)",
            &["Rick Astley"],
            200
        ))
        .0,
        "Together Forever (2022 Remaster)"
    );
}

#[test]
fn a_music_video_title_loses_its_video_markings() {
    assert_eq!(
        song_title("Ghostbusters (Official HD Video)"),
        "Ghostbusters"
    );
    assert_eq!(song_title("Take On Me (Official Video) [4K]"), "Take On Me");
    assert_eq!(song_title("Bad Guy | Official Lyric Video"), "Bad Guy");
    assert_eq!(
        song_title("\"Jaan-E-Zigar Jaaneman\" Lyrical Video"),
        "\"Jaan-E-Zigar Jaaneman"
    );
    assert_eq!(
        song_title("Hothon Se Chhu Lo Tum (From \"Prem Geet\")"),
        "Hothon Se Chhu Lo Tum (From \"Prem Geet\")"
    );
    assert_eq!(
        song_title("Together Forever (2022 Remaster)"),
        "Together Forever (2022 Remaster)"
    );

    assert_eq!(song_title("Official Video"), "Official Video");
    assert_eq!(
        song_title("Ça Plane Pour Moi (Clip Officiel)"),
        "Ça Plane Pour Moi"
    );
}

#[test]
fn a_move_names_the_entry_after_it_except_at_the_end() {
    assert_eq!(
        move_action("a", Some("b")),
        json!({"action": "ACTION_MOVE_VIDEO_BEFORE", "setVideoId": "a", "movedSetVideoIdSuccessor": "b"})
    );
    assert_eq!(
        move_action("a", None),
        json!({"action": "ACTION_MOVE_VIDEO_BEFORE", "setVideoId": "a"})
    );
}

#[test]
fn music_video_rows_and_cards_are_dropped() {
    let row =
        |kind: &str| list_item(&album_row("x", "Song", kind)["musicResponsiveListItemRenderer"]);
    assert!(row("MUSIC_VIDEO_TYPE_ATV").is_some());
    assert!(row("MUSIC_VIDEO_TYPE_OMV").is_none());
    assert!(row("MUSIC_VIDEO_TYPE_UGC").is_none());
    assert!(row("MUSIC_VIDEO_TYPE_OFFICIAL_SOURCE_MUSIC").is_none());
}

#[test]
fn shelves_named_after_videos_are_dropped() {
    assert!(video_title("Music videos"));
    assert!(video_title("Vidéos"));
    assert!(video_title("Vídeos"));
    assert!(video_title("Видео"));
    assert!(video_title("ミュージックビデオ"));
    assert!(video_title("Official VIDEO picks"));
    assert!(!video_title("Albums"));
}

#[test]
fn explicit_songs_are_marked_in_rows_and_cards() {
    let badge = |icon: &str| json!([{"musicInlineBadgeRenderer": {"icon": {"iconType": icon}}}]);
    let mut r =
        album_row("x", "Song", "MUSIC_VIDEO_TYPE_ATV")["musicResponsiveListItemRenderer"].clone();
    assert!(!list_item(&r).unwrap().explicit);
    r["badges"] = badge("MUSIC_EXPLICIT_BADGE");
    assert!(list_item(&r).unwrap().explicit);

    r["badges"] = badge("OFFLINE_PIN");
    assert!(!list_item(&r).unwrap().explicit);
    let mut p =
        serde_json::from_str::<Value>(PANEL_ITEM).unwrap()["playlistPanelVideoRenderer"].clone();
    assert!(!panel_item(&p).unwrap().explicit);
    p["badges"] = badge("MUSIC_EXPLICIT_BADGE");
    assert!(panel_item(&p).unwrap().explicit);
    let card = json!({"title": {"runs": [{"text": "Song"}]}, "navigationEndpoint": {"watchEndpoint": {"videoId": "x"}}, "subtitleBadges": badge("MUSIC_EXPLICIT_BADGE")});
    assert!(matches!(two_row(&card).unwrap().target, Target::Song(t) if t.explicit));
}
