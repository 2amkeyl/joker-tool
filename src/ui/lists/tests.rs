use std::time::{Duration, Instant};

use super::{
    Arrival, Collection, Done, Lists, PlaylistSort, RecentEdits, SORT_TRIES, SortWait, Start,
    Track, taken,
};

fn track(id: &str) -> Track {
    Track {
        id: id.into(),
        title: id.into(),
        artists: vec![],
        ..Default::default()
    }
}

fn collection(id: &str, songs: &[&str]) -> Collection {
    Collection {
        id: id.into(),
        is_album: false,
        title: String::new(),
        subtitle: String::new(),
        artists: vec![],
        description: None,
        thumbs: vec![],
        tracks: songs.iter().map(|s| track(s)).collect(),
        set_ids: songs.iter().map(|s| Some(format!("set-{s}"))).collect(),
        count: Some(songs.len() as u64),
        sorts: Vec::new(),
    }
}

fn start(lists: &mut Lists, id: &str) -> u64 {
    lists.load(id, false, false).unwrap().load
}

fn ids(lists: &Lists, id: &str) -> Vec<String> {
    lists
        .get(id)
        .unwrap()
        .c
        .tracks
        .iter()
        .map(|t| t.id.clone())
        .collect()
}

fn take(lists: &mut Lists, id: &str, rows: &[usize]) -> Vec<super::Taken> {
    let c = lists.collection_mut(id).unwrap();
    let gone = taken(c, rows);
    c.remove_rows(rows);
    let items: Vec<(String, String)> = gone
        .iter()
        .map(|t| (t.track.id.clone(), t.set_id.clone().unwrap()))
        .collect();
    lists.edits.remove(id, &items);
    gone
}

#[test]
fn rows_put_back_go_where_they_were_and_loads_list_them_again() {
    let mut lists = Lists::default();
    let load = start(&mut lists, "PL1");
    lists
        .arrived(
            load,
            collection("PL1", &["a", "b", "c", "d", "e"]),
            false,
            &[],
        )
        .unwrap();

    let gone = take(&mut lists, "PL1", &[1, 2, 4]);
    assert_eq!(ids(&lists, "PL1"), ["a", "d"]);

    let load = start(&mut lists, "PL1");
    lists
        .arrived(
            load,
            collection("PL1", &["x", "a", "b", "c", "d", "e"]),
            false,
            &[],
        )
        .unwrap();
    assert_eq!(ids(&lists, "PL1"), ["x", "a", "d"]);
    lists.put_back("PL1", gone);
    assert_eq!(ids(&lists, "PL1"), ["x", "a", "b", "c", "d", "e"]);
    assert_eq!(lists.get("PL1").unwrap().c.count, Some(6));

    let load = start(&mut lists, "PL1");
    lists
        .arrived(
            load,
            collection("PL1", &["a", "b", "c", "d", "e"]),
            false,
            &[],
        )
        .unwrap();
    assert_eq!(ids(&lists, "PL1"), ["a", "b", "c", "d", "e"]);
}

#[test]
fn rows_already_back_arent_put_back_twice() {
    let mut lists = Lists::default();
    let load = start(&mut lists, "PL1");
    lists
        .arrived(load, collection("PL1", &["a", "b"]), false, &[])
        .unwrap();
    let gone = take(&mut lists, "PL1", &[0]);
    lists
        .collection_mut("PL1")
        .unwrap()
        .tracks
        .insert(0, track("a"));
    lists
        .collection_mut("PL1")
        .unwrap()
        .set_ids
        .insert(0, Some("set-a".into()));
    lists.put_back("PL1", gone);
    assert_eq!(ids(&lists, "PL1"), ["a", "b"]);
}

#[test]
fn loads_wait_for_moves_and_happen_once_they_are_answered() {
    let mut lists = Lists::default();
    let load = start(&mut lists, "PL1");
    lists
        .arrived(load, collection("PL1", &["a", "b"]), false, &[])
        .unwrap();
    let (first, second) = (lists.move_sent("PL1"), lists.move_sent("PL1"));

    assert_eq!(lists.load("PL1", false, true), None);
    assert_eq!(lists.move_answered("PL1", first, true), None);
    assert!(lists.moves.contains_key("PL1"));
    assert!(lists.move_answered("PL1", second, true).is_some());
    assert!(!lists.moves.contains_key("PL1"));
}

#[test]
fn moves_that_all_went_through_need_no_load() {
    let mut lists = Lists::default();
    let m = lists.move_sent("PL1");
    assert_eq!(lists.move_answered("PL1", m, true), None);
    assert!(!lists.moves.contains_key("PL1"));
    assert!(!lists.loading("PL1"));
}

#[test]
fn a_failed_move_reloads_only_after_the_rest_are_answered() {
    let mut lists = Lists::default();
    let (first, second) = (lists.move_sent("PL1"), lists.move_sent("PL1"));
    assert_eq!(lists.move_answered("PL1", first, false), None);
    assert!(!lists.loading("PL1"));
    assert!(lists.move_answered("PL1", second, true).is_some());
    assert!(lists.loading("PL1"));
}

#[test]
fn answers_for_moves_of_another_account_do_nothing() {
    let mut lists = Lists::default();
    let old = lists.move_sent("PL1");
    lists.clear();
    assert!(!lists.awaiting_move("PL1", old));
    assert_eq!(lists.move_answered("PL1", old, false), None);
    assert!(!lists.loading("PL1"));

    let new = lists.move_sent("PL1");
    assert_eq!(lists.move_answered("PL1", old, false), None);
    assert!(lists.awaiting_move("PL1", new));
    assert_eq!(lists.move_answered("PL1", new, true), None);
    assert!(!lists.loading("PL1"));
}

#[test]
fn a_move_answered_very_late_stops_holding_back_loads_but_still_counts() {
    let mut lists = Lists::default();
    let old = lists.move_sent("PL1");
    lists.moves.get_mut("PL1").unwrap().last_sent -= super::MOVE_UNANSWERED;
    let load = lists.load("PL1", false, false).unwrap().load;

    lists
        .arrived(load, collection("PL1", &["a", "b"]), false, &[])
        .unwrap();
    assert!(lists.move_answered("PL1", old, true).is_some());
    assert!(!lists.moves.contains_key("PL1"));
}

#[test]
fn a_load_that_failed_partway_isnt_the_whole_playlist() {
    let mut lists = Lists::default();
    let load = start(&mut lists, "PL1");
    lists
        .arrived(load, collection("PL1", &["a", "b"]), true, &[])
        .unwrap();
    assert!(!lists.get("PL1").unwrap().complete);

    lists.page("PL1", load, vec![], vec![], false, &[]).unwrap();
    lists.load_failed("PL1", load);
    assert!(!lists.get("PL1").unwrap().complete);

    let load = lists.visit("PL1", false, Instant::now()).unwrap().load;
    lists
        .arrived(load, collection("PL1", &["a", "b", "c"]), false, &[])
        .unwrap();
    assert!(lists.get("PL1").unwrap().complete);
}

#[test]
fn an_empty_last_page_from_a_load_that_worked_is_the_end_of_the_playlist() {
    let mut lists = Lists::default();
    let load = start(&mut lists, "PL1");
    lists
        .arrived(load, collection("PL1", &["a"]), true, &[])
        .unwrap();
    lists.page("PL1", load, vec![], vec![], false, &[]).unwrap();
    assert!(lists.get("PL1").unwrap().complete);
}

#[test]
fn a_failed_reload_leaves_the_kept_copy_as_it_was() {
    let mut lists = Lists::default();
    let load = start(&mut lists, "PL1");
    lists
        .arrived(load, collection("PL1", &["a"]), false, &[])
        .unwrap();
    let again = start(&mut lists, "PL1");
    lists
        .page("PL1", again, vec![], vec![], false, &[])
        .unwrap();
    lists.load_failed("PL1", again);
    assert!(lists.get("PL1").unwrap().complete);
}

#[test]
fn a_load_whose_last_page_came_is_the_whole_playlist() {
    let mut lists = Lists::default();
    let load = start(&mut lists, "PL1");
    lists
        .arrived(load, collection("PL1", &["a"]), true, &[])
        .unwrap();
    lists
        .page(
            "PL1",
            load,
            vec![track("b")],
            vec![Some("set-b".into())],
            false,
            &[],
        )
        .unwrap();
    assert!(lists.get("PL1").unwrap().complete);
}

fn order(c: &Collection) -> Vec<&str> {
    c.tracks.iter().map(|t| t.id.as_str()).collect()
}

#[test]
fn a_moved_row_takes_its_entry_along_and_names_the_one_after_it() {
    let mut c = collection("PL1", &["a", "b", "c", "d"]);

    assert_eq!(
        c.move_row(0, 3),
        Some(("set-a".to_owned(), Some("set-d".to_owned())))
    );
    assert_eq!(order(&c), ["b", "c", "a", "d"]);
    assert_eq!(c.set_ids[2].as_deref(), Some("set-a"));

    assert_eq!(
        c.move_row(3, 0),
        Some(("set-d".to_owned(), Some("set-b".to_owned())))
    );
    assert_eq!(order(&c), ["d", "b", "c", "a"]);
    assert_eq!(c.set_ids[0].as_deref(), Some("set-d"));
}

#[test]
fn a_row_moved_to_the_end_has_no_entry_after_it() {
    let mut c = collection("PL1", &["a", "b", "c"]);
    assert_eq!(c.move_row(0, 3), Some(("set-a".to_owned(), None)));
    assert_eq!(order(&c), ["b", "c", "a"]);
    assert_eq!(c.count, Some(3));
}

#[test]
fn nothing_moves_without_knowing_the_entries() {
    let mut c = collection("PL1", &["a", "b", "c"]);
    c.set_ids[2] = None;

    assert_eq!(c.move_row(2, 0), None);
    assert_eq!(c.move_row(0, 2), None);

    assert_eq!(c.move_row(3, 0), None);
    assert_eq!(c.move_row(0, 4), None);
    assert_eq!(order(&c), ["a", "b", "c"]);
}

fn songs(lists: &Lists, id: &str) -> Vec<String> {
    lists
        .get(id)
        .map(|o| o.c.tracks.iter().map(|t| t.id.clone()).collect())
        .unwrap_or_default()
}

fn load_whole(lists: &mut Lists, id: &str, songs: &[&str], keep: &[&str]) {
    let s = lists.load(id, false, false).unwrap();
    assert_eq!(
        lists.arrived(s.load, collection(id, songs), false, keep),
        Some(Arrival::Done(Done::Kept))
    );
}

fn page_of(songs: &[&str]) -> (Vec<Track>, Vec<Option<String>>) {
    (
        songs.iter().map(|s| track(s)).collect(),
        songs.iter().map(|s| Some(format!("set-{s}"))).collect(),
    )
}

#[test]
fn only_the_load_under_way_is_taken() {
    let mut lists = Lists::default();
    let s = lists.load("PL1", false, false).unwrap();
    assert_eq!(
        s,
        Start {
            id: "PL1".into(),
            load: 1,
            album: false,
            stream: true
        }
    );

    assert_eq!(lists.load("PL1", false, false), None);

    assert_eq!(lists.arrived(7, collection("PL1", &["a"]), true, &[]), None);
    assert!(lists.get("PL1").is_none());

    assert_eq!(
        lists.arrived(1, collection("PL1", &["a"]), true, &[]),
        Some(Arrival::More)
    );
    assert!(lists.receiving("PL1"));
    let (t, set) = page_of(&["b"]);
    assert!(
        lists
            .page("PL1", 7, t.clone(), set.clone(), false, &[])
            .is_none()
    );
    let page = lists.page("PL1", 1, t, set, false, &[]).unwrap();
    assert_eq!(page.done, Some(Done::Kept));
    assert_eq!(songs(&lists, "PL1"), ["a", "b"]);
    assert!(!lists.receiving("PL1") && !lists.loading("PL1"));

    let (t, set) = page_of(&["c"]);
    assert!(lists.page("PL1", 1, t, set, false, &[]).is_none());
}

#[test]
fn a_change_during_a_load_loads_it_again() {
    let mut lists = Lists::default();
    let s = lists.load("PL1", false, false).unwrap();
    assert_eq!(lists.load("PL1", false, true), None);
    let again = lists
        .arrived(s.load, collection("PL1", &["a"]), false, &[])
        .unwrap();

    assert_eq!(
        again,
        Arrival::Done(Done::Reload(Start {
            id: "PL1".into(),
            load: 2,
            album: false,
            stream: false
        }))
    );
    assert!(lists.loading("PL1"));

    let s = lists.load("PL2", false, false).unwrap();
    lists
        .arrived(s.load, collection("PL2", &["a"]), true, &[])
        .unwrap();
    assert_eq!(lists.load("PL2", false, true), None);
    let page = lists
        .page("PL2", s.load, vec![], vec![], false, &[])
        .unwrap();
    assert!(matches!(
        page.done,
        Some(Done::Reload(Start { stream: false, .. }))
    ));
    assert_eq!(songs(&lists, "PL2"), ["a"]);
}

#[test]
fn a_load_that_fails_before_anything_came() {
    let mut lists = Lists::default();
    let s = lists.load("PL1", false, false).unwrap();

    let page = lists
        .page("PL1", s.load, vec![], vec![], false, &[])
        .unwrap();
    assert_eq!(page.done, Some(Done::NotKept));
    assert!(!lists.known("PL1"));

    let s = lists.load("PL3", false, false).unwrap();
    lists
        .arrived(s.load, collection("PL3", &["a"]), true, &[])
        .unwrap();
    assert_eq!(
        lists
            .page("PL3", s.load, vec![], vec![], false, &[])
            .unwrap()
            .done,
        Some(Done::Kept)
    );
    assert_eq!(songs(&lists, "PL3"), ["a"]);
    assert!(!lists.receiving("PL3"));

    load_whole(&mut lists, "PL2", &["a"], &[]);
    let s = lists.load("PL2", false, false).unwrap();
    assert_eq!(
        lists
            .page("PL2", s.load, vec![], vec![], false, &[])
            .unwrap()
            .done,
        Some(Done::Kept)
    );
    assert_eq!(songs(&lists, "PL2"), ["a"]);
}

#[test]
fn a_kept_copy_is_swapped_when_the_new_one_is_in() {
    let mut lists = Lists::default();
    load_whole(&mut lists, "PL1", &["a", "b"], &[]);

    let s = lists.load("PL1", false, false).unwrap();
    assert!(!s.stream);
    assert_eq!(
        lists.arrived(s.load, collection("PL1", &["x", "a"]), false, &[]),
        Some(Arrival::Done(Done::Kept))
    );
    assert_eq!(songs(&lists, "PL1"), ["x", "a"]);

    let s = lists.load("PL1", false, false).unwrap();
    let (t, set) = page_of(&["y"]);
    let page = lists.page("PL1", s.load, t, set, true, &[]).unwrap();
    assert_eq!(page.tracks.len(), 1);
    assert_eq!(songs(&lists, "PL1"), ["x", "a"]);
    assert!(!lists.receiving("PL1"));
    lists
        .arrived(s.load, collection("PL1", &["y", "x", "a"]), false, &[])
        .unwrap();
    assert_eq!(songs(&lists, "PL1"), ["y", "x", "a"]);
}

#[test]
fn a_load_ending_with_no_room_left_is_dropped() {
    let mut lists = Lists::default();

    let keep = ["PL9", "PL8"];
    let starts: Vec<_> = (1..=10)
        .map(|i| lists.load(&format!("PL{i}"), false, false).unwrap())
        .collect();
    for s in &starts {
        lists
            .arrived(s.load, collection(&s.id, &["a"]), true, &keep)
            .unwrap();
    }
    assert_eq!(lists.opened.len(), 10);

    assert_eq!(lists.load("PL1", false, true), None);
    let page = lists
        .page("PL1", starts[0].load, vec![], vec![], false, &keep)
        .unwrap();
    assert_eq!(page.done, Some(Done::NotKept));
    assert!(!lists.known("PL1"));

    let page = lists
        .page("PL8", starts[7].load, vec![], vec![], false, &keep)
        .unwrap();
    assert_eq!(page.done, Some(Done::Kept));
    assert_eq!(lists.opened.len(), 9);
}

#[test]
fn going_back_reloads_only_an_old_copy() {
    let mut lists = Lists::default();
    let now = Instant::now();
    assert!(lists.visit("PL1", false, now).is_some());
    assert_eq!(lists.visit("PL1", false, now), None);
    lists
        .arrived(1, collection("PL1", &["a"]), false, &[])
        .unwrap();
    assert_eq!(lists.visit("PL1", false, Instant::now()), None);
    assert!(
        lists
            .visit("PL1", false, Instant::now() + Duration::from_secs(6 * 60))
            .is_some()
    );
}

#[test]
fn another_account_starts_over() {
    let mut lists = Lists::default();
    load_whole(&mut lists, "PL1", &["a"], &[]);
    let s = lists.load("PL2", false, false).unwrap();
    lists.clear();
    assert!(!lists.known("PL1") && !lists.known("PL2"));

    let again = lists.load("PL2", false, false).unwrap();
    assert_ne!(again.load, s.load);
    assert_eq!(
        lists.arrived(s.load, collection("PL2", &["a"]), false, &[]),
        None
    );

    lists.forget("PL2");
    assert_eq!(
        lists.arrived(again.load, collection("PL2", &["a"]), false, &[]),
        None
    );
}

#[test]
fn stale_lists_drop_recent_removals_and_unlikes() {
    let mut edits = RecentEdits::default();
    edits.remove(
        "PL1",
        &[
            ("b".to_owned(), "set-b".to_owned()),
            ("c".to_owned(), "set-c".to_owned()),
        ],
    );
    edits.confirm_removal("PL1");
    let mut c = collection("PL1", &["a", "b", "c", "d"]);
    edits.correct_collection(&mut c);
    assert_eq!(
        c.tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["a", "d"]
    );
    assert_eq!(
        c.set_ids,
        [Some("set-a".to_owned()), Some("set-d".to_owned())]
    );
    assert_eq!(c.count, Some(2));

    let mut other = collection("PL2", &["b"]);
    edits.correct_collection(&mut other);
    assert_eq!(other.tracks.len(), 1);

    assert!(edits.keeps("PL9", &track("x"), Some("set-x")));
}

#[test]
fn songs_added_here_show_until_the_playlist_lists_them() {
    let mut lists = Lists::default();
    load_whole(&mut lists, "PL1", &["a", "b"], &[]);

    lists.added("PL1", &[track("c")]);
    assert_eq!(songs(&lists, "PL1"), ["a", "b", "c"]);
    assert_eq!(lists.get("PL1").unwrap().c.count, Some(3));
    lists.edits.confirm_add("PL1", &["c".to_owned()]);

    load_whole(&mut lists, "PL1", &["a", "b"], &[]);
    assert_eq!(songs(&lists, "PL1"), ["a", "b", "c"]);

    let s = lists.load("PL1", false, false).unwrap();
    lists
        .arrived(
            s.load,
            Collection {
                count: Some(2),
                ..collection("PL1", &["a", "b", "c"])
            },
            false,
            &[],
        )
        .unwrap();
    assert_eq!(songs(&lists, "PL1"), ["a", "b", "c"]);
    assert_eq!(lists.get("PL1").unwrap().c.count, Some(3));

    lists.added("PL2", &[track("z")]);
    let s = lists.load("PL2", false, false).unwrap();
    lists
        .arrived(s.load, collection("PL2", &["a"]), true, &[])
        .unwrap();
    assert_eq!(songs(&lists, "PL2"), ["a"]);
    let (t, set) = page_of(&["b"]);
    let page = lists.page("PL2", s.load, t, set, false, &[]).unwrap();
    assert_eq!(songs(&lists, "PL2"), ["a", "b", "z"]);

    assert_eq!(
        page.tracks
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        ["b", "z"]
    );

    lists.edits.adds.get_mut("PL2").unwrap()[0].1.made = Instant::now() - Duration::from_secs(61);
    lists.added("PL2", &[track("y")]);
    load_whole(&mut lists, "PL2", &["a", "b"], &[]);
    assert_eq!(songs(&lists, "PL2"), ["a", "b", "y"]);
}

#[test]
fn a_song_youtube_music_didnt_take_goes_with_the_next_load() {
    let mut lists = Lists::default();
    load_whole(&mut lists, "PL1", &["a"], &[]);
    lists.added("PL1", &[track("b")]);
    lists.add_failed("PL1", &["b".to_owned()]);
    assert!(!lists.edits.pending("PL1"));

    assert_eq!(songs(&lists, "PL1"), ["a"]);
    assert_eq!(lists.get("PL1").unwrap().c.count, Some(1));
    load_whole(&mut lists, "PL1", &["a"], &[]);
    assert_eq!(songs(&lists, "PL1"), ["a"]);

    lists.added("PL1", &[track("c")]);
    lists.edits.confirm_add("PL1", &["c".to_owned()]);
    lists.added("PL1", &[track("c")]);
    lists.add_failed("PL1", &["c".to_owned()]);
    assert_eq!(songs(&lists, "PL1"), ["a", "c"]);

    lists.added("PL1", &[track("d")]);
    lists.added("PL1", &[track("d")]);
    lists.add_failed("PL1", &["d".to_owned()]);
    assert_eq!(songs(&lists, "PL1"), ["a", "c", "d"]);
    lists.edits.confirm_add("PL1", &["d".to_owned()]);
    load_whole(&mut lists, "PL1", &["a"], &[]);
    assert_eq!(songs(&lists, "PL1"), ["a", "c", "d"]);
}

#[test]
fn a_later_add_failing_doesnt_take_an_earlier_one_with_it() {
    let mut lists = Lists::default();
    lists.added("PL1", &[track("a")]);
    lists.edits.confirm_add("PL1", &["a".to_owned()]);
    lists.edits.adds.get_mut("PL1").unwrap()[0].1.made = Instant::now() - Duration::from_secs(70);

    lists.added("PL1", &[track("b")]);
    assert!(lists.edits.pending("PL1"));
    lists.edits.adds.get_mut("PL1").unwrap()[1].1.made = Instant::now() - Duration::from_secs(61);
    load_whole(&mut lists, "PL1", &["x"], &[]);
    assert_eq!(songs(&lists, "PL1"), ["x", "a"]);
}

#[test]
fn a_song_twice_in_one_failed_add_goes() {
    let mut lists = Lists::default();
    lists.added("PL1", &[track("a"), track("a")]);
    lists.add_failed("PL1", &["a".to_owned(), "a".to_owned()]);
    assert!(!lists.edits.pending("PL1"));
}

#[test]
fn a_song_added_and_taken_out_again_stays_out() {
    let mut lists = Lists::default();
    lists.added("PL1", &[track("c")]);
    lists.edits.confirm_add("PL1", &["c".to_owned()]);
    load_whole(&mut lists, "PL1", &["a", "c"], &[]);
    lists
        .edits
        .remove("PL1", &[("c".to_owned(), "set-c".to_owned())]);
    load_whole(&mut lists, "PL1", &["a", "c"], &[]);
    assert_eq!(songs(&lists, "PL1"), ["a"]);
}

#[test]
fn the_count_follows_the_songs_listed_not_the_header() {
    let mut lists = Lists::default();

    let s = lists.load("PL1", false, false).unwrap();
    lists
        .arrived(
            s.load,
            Collection {
                count: Some(3),
                ..collection("PL1", &["a", "b"])
            },
            false,
            &[],
        )
        .unwrap();
    assert_eq!(lists.get("PL1").unwrap().c.count, Some(2));
    lists.added("PL1", &[track("c")]);
    assert_eq!(lists.get("PL1").unwrap().c.count, Some(3));

    lists.added("PL1", &[track("d")]);
    lists.added("PL1", &[track("d")]);
    load_whole(&mut lists, "PL1", &["a", "b"], &[]);
    assert_eq!(songs(&lists, "PL1"), ["a", "b", "c", "d"]);
}

#[test]
fn a_header_still_counting_a_song_taken_out_here_isnt_believed() {
    let mut lists = Lists::default();
    load_whole(&mut lists, "PL1", &["a", "b", "c", "d", "e"], &[]);
    lists
        .edits
        .remove("PL1", &[("e".to_owned(), "set-e".to_owned())]);
    lists.edits.confirm_removal("PL1");

    let s = lists.load("PL1", false, false).unwrap();
    lists
        .arrived(
            s.load,
            Collection {
                count: Some(5),
                ..collection("PL1", &["a", "b", "c", "d"])
            },
            false,
            &[],
        )
        .unwrap();
    assert_eq!(lists.get("PL1").unwrap().c.count, Some(4));

    lists.added("PL2", &[track("c")]);
    let s = lists.load("PL2", false, false).unwrap();
    lists
        .arrived(
            s.load,
            Collection {
                count: Some(3),
                ..collection("PL2", &["a", "b"])
            },
            false,
            &[],
        )
        .unwrap();
    assert_eq!(songs(&lists, "PL2"), ["a", "b", "c"]);
    assert_eq!(lists.get("PL2").unwrap().c.count, Some(3));
}

#[test]
fn an_emptied_playlist_no_longer_claims_songs() {
    let mut lists = Lists::default();
    let s = lists.load("PL1", false, false).unwrap();
    lists
        .arrived(
            s.load,
            Collection {
                count: Some(12),
                ..collection("PL1", &[])
            },
            false,
            &[],
        )
        .unwrap();
    assert_eq!(lists.get("PL1").unwrap().c.count, Some(0));
}

#[test]
fn a_list_without_a_count_gets_none_from_an_addition() {
    let mut lists = Lists::default();
    let s = lists.load("PL1", false, false).unwrap();
    lists
        .arrived(
            s.load,
            Collection {
                count: None,
                ..collection("PL1", &["a"])
            },
            false,
            &[],
        )
        .unwrap();
    lists.added("PL1", &[track("b")]);
    let o = lists.get("PL1").unwrap();
    assert_eq!((o.c.tracks.len(), o.c.count), (2, None));
}

fn sorts(on: u64) -> Vec<PlaylistSort> {
    [(0, "Manual"), (3, "Title")]
            .into_iter()
            .map(|(order, name)| PlaylistSort {
                name: name.into(),
                on: order == on,
                manual: order == 0,
                actions: serde_json::json!([{"action": "ACTION_SET_PLAYLIST_VIDEO_ORDER", "playlistVideoOrder": order}]),
            })
            .collect()
}

#[test]
fn a_sorted_playlist_loads_again_until_it_comes_in_that_order() {
    let mut wait = SortWait::new(sorts(3)[1].actions.clone());

    assert!(!wait.arrived(&sorts(0), 0.0));
    assert_eq!(wait.due(), None);
    wait.taken();

    assert!(!wait.arrived(&sorts(0), 10.0));
    let due = wait.due().unwrap();
    assert!(due > 10.0);
    assert!(!wait.take_due(due - 0.1));
    assert!(wait.take_due(due));
    assert!(!wait.take_due(due + 1.0));

    assert!(wait.arrived(&sorts(3), due + 1.0));
}

#[test]
fn a_sorted_playlist_stops_loading_again_after_a_few_tries() {
    let mut wait = SortWait::new(sorts(3)[1].actions.clone());
    wait.taken();
    let mut now = 0.0;
    let mut waits = Vec::new();
    for _ in 0..SORT_TRIES {
        assert!(!wait.arrived(&sorts(0), now));
        let due = wait.due().unwrap();
        waits.push(due - now);
        assert!(wait.take_due(due));
        now = due;
    }
    assert!(wait.arrived(&sorts(0), now));

    assert!(waits.windows(2).all(|w| w[1] > w[0]));
}

#[test]
fn manual_order_counts_as_in_once_it_is_ticked() {
    let mut wait = SortWait::new(sorts(0)[0].actions.clone());
    wait.taken();
    assert!(!wait.arrived(&sorts(3), 0.0));
    assert!(wait.take_due(wait.due().unwrap()));
    assert!(wait.arrived(&sorts(0), 5.0));
}
