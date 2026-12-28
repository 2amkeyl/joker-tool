use super::{KEEP_SORTS, LibTab, ListFind, Page, Sort, Track, has_words, run};
use crate::model::{Card, Link, Target};

#[test]
fn a_playlist_is_found_by_any_of_its_words() {
    assert!(has_words("Chill Évening Mix", ""));
    assert!(has_words("Chill Évening Mix", "mix evening"));
    assert!(has_words("Chill Évening Mix", "  CHILL  "));
    assert!(!has_words("Chill Évening Mix", "chill morning"));
}

fn link(name: &str) -> Link {
    Link {
        name: name.into(),
        id: None,
    }
}

fn track(title: &str, artist: &str, album: &str) -> Track {
    Track {
        id: title.into(),
        title: title.into(),
        artists: vec![link(artist)],
        album: Some(link(album)),
        ..Default::default()
    }
}

fn songs() -> Vec<Track> {
    vec![
        track("Around the World", "Daft Punk", "Homework"),
        track("Levitating", "Dua Lipa", "Future Nostalgia"),
        track("One More Time", "Daft Punk", "Discovery"),
        track("ÉTÉ", "Angèle", "Brol"),
    ]
}

fn find(query: &str) -> Option<Vec<usize>> {
    let f = ListFind {
        page: Some(Page::Playlist("a".into())),
        query: query.into(),
        ..Default::default()
    };
    f.rows(&Page::Playlist("a".into()), &songs())
}

#[test]
fn finds_by_title_artist_and_album() {
    assert_eq!(find("levitating"), Some(vec![1]));
    assert_eq!(find("daft"), Some(vec![0, 2]));
    assert_eq!(find("Discovery"), Some(vec![2]));
}

#[test]
fn every_word_has_to_match_but_anywhere() {
    assert_eq!(find("punk time"), Some(vec![2]));
    assert_eq!(find("punk levitating"), Some(vec![]));
}

#[test]
fn case_doesnt_matter_in_any_alphabet() {
    assert_eq!(find("été"), Some(vec![3]));
    assert_eq!(find("ANGÈLE"), Some(vec![3]));
}

#[test]
fn nothing_typed_leaves_the_list_whole() {
    assert_eq!(find(""), None);
    assert_eq!(find("   "), None);
}

#[test]
fn it_belongs_to_one_list() {
    let f = ListFind {
        page: Some(Page::Playlist("a".into())),
        query: "daft".into(),
        ..Default::default()
    };
    assert_eq!(f.rows(&Page::Playlist("b".into()), &songs()), None);
}

#[test]
fn hidden_explicit_songs_are_left_out() {
    let mut tracks = songs();
    tracks[2].explicit = true;
    let page = Page::Playlist("a".into());
    let mut f = ListFind {
        page: Some(page.clone()),
        query: String::new(),
        hide_explicit: true,
        ..Default::default()
    };
    assert_eq!(f.rows(&page, &tracks), Some(vec![0, 1, 3]));
    f.query = "daft".into();
    assert_eq!(f.rows(&page, &tracks), Some(vec![0]));

    assert_eq!(
        f.rows(&Page::Playlist("b".into()), &tracks),
        Some(vec![0, 1, 3])
    );
    assert_eq!(f.rows(&page, &songs()[..2]), Some(vec![0]));
}

fn sorted(sort: Sort, query: &str, tracks: &[Track]) -> Option<Vec<usize>> {
    let page = Page::Playlist("a".into());
    let mut f = ListFind {
        page: Some(page.clone()),
        query: query.into(),
        ..Default::default()
    };
    f.set_sort(&page, sort);
    f.rows(&page, tracks)
}

#[test]
fn sorts_by_title_artist_album_and_length() {
    let mut tracks = songs();
    for (t, secs) in tracks.iter_mut().zip([300, 200, 320, 180]) {
        t.duration = Some(secs);
    }

    assert_eq!(sorted(Sort::Title, "", &tracks), Some(vec![0, 3, 1, 2]));
    assert_eq!(sorted(Sort::TitleDesc, "", &tracks), Some(vec![2, 1, 3, 0]));

    assert_eq!(sorted(Sort::Artist, "", &tracks), Some(vec![3, 0, 2, 1]));
    assert_eq!(sorted(Sort::Album, "", &tracks), Some(vec![3, 2, 1, 0]));
    assert_eq!(sorted(Sort::Duration, "", &tracks), Some(vec![3, 1, 0, 2]));
    assert_eq!(sorted(Sort::Default, "", &tracks), None);
    assert_eq!(sorted(Sort::Reversed, "", &tracks), Some(vec![3, 2, 1, 0]));

    assert_eq!(sorted(Sort::Reversed, "daft", &tracks), Some(vec![2, 0]));

    assert_eq!(sorted(Sort::Default, "ete", &tracks), Some(vec![3]));
}

#[test]
fn songs_without_an_album_or_length_go_last() {
    let mut tracks = songs();
    tracks[3].album = None;
    assert_eq!(sorted(Sort::Album, "", &tracks), Some(vec![2, 1, 0, 3]));
    tracks[1].duration = Some(10);
    assert_eq!(sorted(Sort::Duration, "", &tracks), Some(vec![1, 0, 2, 3]));
}

#[test]
fn found_songs_are_sorted_too() {
    assert_eq!(sorted(Sort::Title, "daft", &songs()), Some(vec![0, 2]));
    assert_eq!(sorted(Sort::TitleDesc, "daft", &songs()), Some(vec![2, 0]));
}

#[test]
fn each_list_keeps_its_own_sort() {
    let (a, b) = (Page::Playlist("a".into()), Page::Library(LibTab::Playlists));
    let mut f = ListFind::default();
    f.set_sort(&a, Sort::Title);
    f.set_sort(&b, Sort::Duration);
    assert_eq!((f.sort(&a), f.sort(&b)), (Sort::Title, Sort::Duration));

    f.set_sort(&Page::Album("c".into()), Sort::Title);
    assert_eq!(f.sort(&Page::Album("c".into())), Sort::Default);

    f.set_sort(&a, Sort::Default);
    assert_eq!(f.sorts.len(), 1);
    for i in 0..KEEP_SORTS {
        f.set_sort(&Page::Playlist(i.to_string()), Sort::Album);
    }
    assert_eq!(f.sorts.len(), KEEP_SORTS);
    assert_eq!(f.sort(&b), Sort::Default);
}

#[test]
fn a_list_coming_in_keeps_its_own_order() {
    let page = Page::Playlist("a".into());
    let mut f = ListFind::default();
    f.set_sort(&page, Sort::Title);
    f.hold(&page, true);
    assert_eq!(f.rows(&page, &songs()), None);
    assert!(!f.reordered(&page));
    f.hold(&page, false);
    assert_eq!(f.rows(&page, &songs()), Some(vec![0, 3, 1, 2]));
}

#[test]
fn play_takes_the_whole_list_sorted() {
    let page = Page::Playlist("a".into());
    let mut f = ListFind {
        page: Some(page.clone()),
        query: "daft".into(),
        ..Default::default()
    };
    assert_eq!(f.sorted(&page, &songs()), None);
    f.set_sort(&page, Sort::TitleDesc);
    assert_eq!(f.sorted(&page, &songs()), Some(vec![2, 1, 3, 0]));
}

#[test]
fn a_shift_click_picks_the_rows_between_on_screen() {
    assert_eq!(run(None, 4, 1), vec![1, 2, 3, 4]);

    let shown = [5, 0, 3, 1, 4];
    assert_eq!(run(Some(&shown), 0, 4), vec![0, 3, 1, 4]);
    assert_eq!(run(Some(&shown), 1, 5), vec![5, 0, 3, 1]);

    assert_eq!(run(Some(&shown), 2, 3), vec![3]);
}

fn card(title: &str) -> Card {
    Card {
        title: title.into(),
        subtitle: String::new(),
        thumbs: vec![],
        target: Target::Playlist(title.into()),
        round: false,
        links: vec![],
    }
}

#[test]
fn library_grids_sort_and_follow_their_cards() {
    let page = Page::Library(LibTab::Playlists);
    let mut f = ListFind::default();
    let mut cards = vec![card("chill"), card("Été"), card("bangers")];
    assert_eq!(f.cards(&page, &cards), vec![0, 1, 2]);
    f.set_sort(&page, Sort::Title);
    assert_eq!(f.cards(&page, &cards), vec![2, 0, 1]);
    f.set_sort(&page, Sort::TitleDesc);
    assert_eq!(f.cards(&page, &cards), vec![1, 0, 2]);

    cards[1].title = "Aardvark".into();
    assert_eq!(f.cards(&page, &cards), vec![0, 2, 1]);
}
