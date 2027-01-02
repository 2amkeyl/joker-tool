use super::{Queue, QueueFill, Repeat, Track};

#[test]
fn manually_added_songs_are_marked_as_elsewhere() {
    let mut q = Queue::new(Repeat::Off);
    q.replace(vec![track("a"), track("b")], 0, None);
    assert!(!q.plays_elsewhere());
    q.play_next(track("next"));
    q.enqueue(track("last"));
    let ids: Vec<&str> = q.tracks.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["a", "next", "b", "last"]);
    for (i, elsewhere) in [false, true, false, true].into_iter().enumerate() {
        q.index = Some(i);
        assert_eq!(q.plays_elsewhere(), elsewhere, "{}", ids[i]);
    }
    assert!(q.back() && q.back() && q.back());
    assert_eq!(q.index, Some(0));
    assert!(!q.plays_elsewhere());
}

#[test]
fn shuffle_carries_over_to_a_song_picked_from_a_list() {
    let list: Vec<Track> = ["a", "b", "c", "d", "e", "f"].map(track).into();
    let mut q = Queue::new(Repeat::Off);

    assert!(q.replace_keeping_shuffle(list.clone(), 3, None));
    assert!(!q.shuffled());
    assert_eq!(
        (ids(&q), q.index),
        (vec!["a", "b", "c", "d", "e", "f"], Some(3))
    );

    q.toggle_shuffle();
    assert!(q.replace_keeping_shuffle(list.clone(), 3, None));
    assert!(q.shuffled());
    assert_eq!((q.index, q.current().unwrap().id.as_str()), (Some(0), "d"));
    let mut all = ids(&q);
    all.sort();
    assert_eq!(all, ["a", "b", "c", "d", "e", "f"]);

    q.toggle_shuffle();
    assert_eq!(
        (ids(&q), q.index),
        (vec!["a", "b", "c", "d", "e", "f"], Some(3))
    );

    q.toggle_shuffle();
    q.replace(vec![track("r")], 0, None);
    assert!(!q.shuffled());
}

#[test]
fn a_song_already_queued_stays_part_of_it_when_added_again() {
    let mut q = Queue::new(Repeat::Off);
    q.replace(vec![track("a"), track("b")], 0, None);
    q.enqueue(track("b"));
    q.index = Some(1);
    assert!(!q.plays_elsewhere());
}

#[test]
fn hidden_explicit_songs_stay_out_of_the_queue() {
    let e = |id: &str| Track {
        explicit: true,
        ..track(id)
    };
    let mut q = Queue::new(Repeat::Off);
    q.hide_explicit = true;

    assert!(q.replace(
        vec![e("a"), track("b"), e("c"), track("d"), e("f")],
        2,
        None
    ));
    assert_eq!(
        (ids(&q), q.current().unwrap().id.as_str()),
        (vec!["b", "d"], "d")
    );
    assert!(q.replace(vec![track("b"), e("c")], 1, None));
    assert_eq!(q.current().unwrap().id, "b");
    assert!(!q.replace(vec![e("c")], 0, None));

    let mut q = queue(&["a", "b", "c", "d"], 2, Repeat::Off);
    for i in [0, 2, 3] {
        q.tracks[i].explicit = true;
    }
    q.drop_explicit();
    assert_eq!(ids(&q).len(), 4);
    q.hide_explicit = true;
    q.drop_explicit();
    assert_eq!((ids(&q), q.index), (vec!["b", "c"], Some(1)));

    q.repeat = Repeat::All;
    assert!(q.advance());
    assert_eq!((ids(&q), q.index), (vec!["b"], Some(0)));
    let mut q = queue(&["a"], 0, Repeat::All);
    q.tracks[0].explicit = true;
    q.hide_explicit = true;
    assert!(!q.advance());
}

#[test]
fn save_queue_takes_every_song_once_in_queue_order() {
    let mut q = queue(&["a", "b", "c"], 1, Repeat::Off);
    q.play_next(track("c"));
    q.enqueue(track("a"));
    q.enqueue(track("d"));
    assert_eq!(ids(&q), ["a", "b", "c", "c", "a", "d"]);
    let saved: Vec<String> = q.songs_once().into_iter().map(|t| t.id).collect();
    assert_eq!(saved, ["a", "b", "c", "d"]);
    assert!(Queue::new(Repeat::Off).songs_once().is_empty());
}

fn track(id: &str) -> Track {
    Track {
        id: id.into(),
        title: id.into(),
        artists: vec![],
        ..Default::default()
    }
}

fn queue(songs: &[&str], index: usize, repeat: Repeat) -> Queue {
    let mut q = Queue::new(repeat);
    assert!(q.replace(songs.iter().map(|s| track(s)).collect(), index, None));
    q
}

fn ids(q: &Queue) -> Vec<&str> {
    q.tracks.iter().map(|t| t.id.as_str()).collect()
}

fn filling(id: &str, load: u64) -> Option<QueueFill> {
    Some(QueueFill {
        id: id.into(),
        load,
        ran_out: false,
    })
}

#[test]
fn songs_to_come_move_between_others() {
    let mut q = queue(&["a", "b", "c", "d", "e"], 1, Repeat::Off);

    assert!(q.move_track(2, 4));
    assert_eq!(ids(&q), ["a", "b", "d", "c", "e"]);

    assert!(q.move_track(4, 2));
    assert_eq!(ids(&q), ["a", "b", "e", "d", "c"]);

    assert!(q.move_track(2, 5));
    assert_eq!(ids(&q), ["a", "b", "d", "c", "e"]);
    assert_eq!(q.index, Some(1));
}

#[test]
fn songs_played_and_to_come_move_round_the_song_playing() {
    let mut q = queue(&["a", "b", "c", "d"], 2, Repeat::Off);
    assert!(q.move_track(0, 3));
    assert_eq!(ids(&q), ["b", "c", "a", "d"]);
    assert_eq!(q.current().unwrap().id, "c");

    assert!(q.move_track(3, 0));
    assert_eq!(ids(&q), ["d", "b", "c", "a"]);
    assert_eq!(q.current().unwrap().id, "c");

    assert!(q.move_track(2, 4));
    assert_eq!(ids(&q), ["d", "b", "a", "c"]);
    assert_eq!(q.current().unwrap().id, "c");
    assert!(q.move_track(3, 0));
    assert_eq!(ids(&q), ["c", "d", "b", "a"]);
    assert_eq!(q.index, Some(0));

    let before = ids(&q).join("");
    assert!(!q.move_track(2, 2));
    assert!(!q.move_track(2, 3));
    assert!(!q.move_track(4, 2));
    assert!(!q.move_track(2, 5));
    assert_eq!(ids(&q).join(""), before);
}

#[test]
fn a_song_dragged_in_goes_where_it_was_let_go() {
    let mut q = queue(&["a", "b", "c"], 1, Repeat::Off);

    q.insert_at(0, track("x"));
    assert_eq!(ids(&q), ["x", "a", "b", "c"]);
    assert_eq!(q.current().unwrap().id, "b");

    q.insert_at(3, track("y"));
    assert_eq!(ids(&q), ["x", "a", "b", "y", "c"]);
    assert_eq!(q.upcoming().unwrap().id, "y");

    q.insert_at(99, track("z"));
    assert_eq!(ids(&q).last(), Some(&"z"));
    assert_eq!(q.current().unwrap().id, "b");
}

#[test]
fn with_nothing_playing_every_song_moves() {
    let mut q = queue(&["a", "b", "c"], 0, Repeat::Off);
    q.index = None;
    assert!(q.move_track(2, 0));
    assert_eq!(ids(&q), ["c", "a", "b"]);
}

#[test]
fn next_and_back_follow_repeat() {
    let mut q = queue(&["a", "b"], 0, Repeat::Off);
    assert!(q.advance());
    assert_eq!(q.index, Some(1));

    assert!(!q.advance());
    assert_eq!(q.index, Some(1));
    q.repeat = Repeat::All;
    assert!(q.advance());
    assert_eq!(q.index, Some(0));

    q.repeat = Repeat::One;
    assert!(q.advance());
    assert_eq!(q.index, Some(1));
    assert!(q.back());
    assert!(!q.back());
    assert_eq!(q.index, Some(0));

    assert!(!Queue::new(Repeat::All).advance());
}

#[test]
fn what_plays_next_is_fetched_ahead() {
    let q = queue(&["a", "b"], 1, Repeat::Off);
    assert!(q.upcoming().is_none());
    let q = queue(&["a", "b"], 1, Repeat::All);
    assert_eq!(q.upcoming().unwrap().id, "a");
    let q = queue(&["a", "b"], 0, Repeat::One);
    assert!(q.upcoming().is_none());
    let q = queue(&["a", "b"], 0, Repeat::Off);
    assert_eq!(q.upcoming().unwrap().id, "b");
}

#[test]
fn playing_nothing_leaves_the_queue_as_it_was() {
    let mut q = Queue::new(Repeat::Off);
    q.replace(vec![track("a")], 0, filling("PL1", 1));
    assert!(!q.replace(vec![], 0, None));
    assert_eq!(ids(&q), ["a"]);
    assert_eq!(q.fill.as_ref().unwrap().id, "PL1");

    assert!(q.replace(vec![track("x"), track("y")], 9, None));
    assert_eq!(q.current().unwrap().id, "y");
}

#[test]
fn songs_added_by_hand() {
    let mut q = Queue::new(Repeat::Off);

    assert!(q.enqueue(track("a")));
    assert_eq!(q.index, Some(0));
    assert!(!q.enqueue(track("c")));
    assert!(!q.play_next(track("b")));
    assert_eq!(ids(&q), ["a", "b", "c"]);
    let mut empty = Queue::new(Repeat::Off);
    assert!(empty.play_next(track("x")));
    assert_eq!(empty.current().unwrap().id, "x");

    q.index = Some(2);
    assert!(q.remove(0).is_some());
    assert_eq!(ids(&q), ["b", "c"]);
    assert_eq!(q.current().unwrap().id, "c");
    assert!(q.remove(1).is_none());
    assert!(q.remove(5).is_none());
    assert_eq!(ids(&q), ["b", "c"]);
}

#[test]
fn undoing_a_removal_brings_back_the_queue_as_it_was() {
    let mut q = queue(&["a", "b", "c", "d"], 2, Repeat::Off);
    q.enqueue(track("e"));
    let saved = q.remove(0).unwrap();
    assert_eq!((ids(&q), q.index), (vec!["b", "c", "d", "e"], Some(1)));
    assert!(q.restore(saved, |_| true).is_some());
    assert_eq!((ids(&q), q.index), (vec!["a", "b", "c", "d", "e"], Some(2)));

    q.index = Some(4);
    assert!(q.plays_elsewhere());
}

#[test]
fn undoing_a_clear_brings_back_what_played_and_whats_to_come() {
    let mut q = queue(&["a", "b", "c", "d"], 1, Repeat::Off);
    q.fill = filling("PL1", 7);
    let saved = q.clear().unwrap();
    assert_eq!(
        (ids(&q), q.index, q.fill.is_none()),
        (vec!["b"], Some(0), true)
    );
    assert!(q.clear().is_none(), "only the song playing is left");
    assert!(q.restore(saved, |_| true).is_some());
    assert_eq!((ids(&q), q.index), (vec!["a", "b", "c", "d"], Some(1)));
    let fill = q.fill.as_ref().unwrap();
    assert_eq!((fill.id.as_str(), fill.load), ("PL1", 7));

    q.index = None;
    q.clear().unwrap();
    assert!(q.tracks.is_empty() && q.index.is_none());
    assert!(Queue::new(Repeat::Off).clear().is_none());
}

#[test]
fn pages_that_come_in_while_an_undo_waits_join_the_queue_it_brings_back() {
    let mut q = queue(&["a", "b"], 0, Repeat::Off);
    q.fill = filling("PL1", 7);
    let mut saved = q.clear().unwrap();
    assert!(
        q.fill_saved(Some(&mut saved), "PL2", 7, vec![track("x")], true, true)
            .is_none()
    );
    assert!(
        q.fill_saved(Some(&mut saved), "PL1", 7, vec![track("c")], true, true)
            .is_none()
    );
    assert!(q.restore(saved, |_| true).is_some());
    assert_eq!(ids(&q), ["a", "b", "c"]);
    assert!(q.fill.is_some(), "more is to come");

    let mut saved = q.remove(1).unwrap();
    q.fill_saved(Some(&mut saved), "PL1", 7, vec![track("d")], false, true)
        .unwrap();
    assert_eq!(ids(&q), ["a", "c", "d"]);
    assert!(q.restore(saved, |_| true).is_some());
    assert_eq!(ids(&q), ["a", "b", "c", "d"]);
    assert!(q.fill.is_none(), "that was the last page");
}

#[test]
fn playback_waiting_at_the_end_still_waits_or_goes_on_after_an_undo() {
    let mut q = queue(&["a", "b", "c"], 1, Repeat::Off);
    q.fill = filling("PL1", 7);
    let saved = q.remove(2).unwrap();
    assert!(!q.advance());
    assert_eq!(q.restore(saved, |_| true), Some(true));
    assert_eq!(ids(&q), ["a", "b", "c"]);

    let mut q = queue(&["a", "b", "c"], 2, Repeat::Off);
    q.fill = filling("PL1", 7);
    let saved = q.remove(0).unwrap();
    assert!(!q.advance());
    assert_eq!(q.restore(saved, |_| true), Some(false));
    let f = q
        .fill_from("PL1", 7, vec![track("d")], false, true)
        .unwrap();
    assert!(f.ran_out);
}

#[test]
fn undoing_a_clear_brings_back_shuffle_as_it_was() {
    let songs = numbered(20);
    let refs: Vec<&str> = songs.iter().map(String::as_str).collect();
    let mut q = queue(&refs, 0, Repeat::Off);
    q.toggle_shuffle();
    let shuffled = ids(&q).iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let saved = q.clear().unwrap();

    q.toggle_shuffle();
    q.toggle_shuffle();
    assert!(q.restore(saved, |_| true).is_some());
    assert!(q.shuffled());
    assert_eq!(ids(&q), shuffled);
    q.toggle_shuffle();
    assert_eq!(ids(&q), refs);
}

#[test]
fn a_queue_changed_since_isnt_undone() {
    let mut q = queue(&["a", "b", "c"], 0, Repeat::Off);
    let saved = q.remove(2).unwrap();
    q.enqueue(track("x"));
    assert!(q.restore(saved, |_| true).is_none());
    assert_eq!(ids(&q), ["a", "b", "x"]);

    let saved = q.clear().unwrap();
    q.enqueue(track("y"));
    q.advance();
    assert!(q.restore(saved, |_| true).is_none());
    assert_eq!((ids(&q), q.index), (vec!["a", "y"], Some(1)));
}

#[test]
fn a_playlist_still_coming_in_fills_the_queue() {
    let mut q = Queue::new(Repeat::Off);
    q.replace(vec![track("a"), track("b")], 0, filling("PL1", 3));

    assert!(
        q.fill_from("PL2", 3, vec![track("x")], true, true)
            .is_none()
    );
    assert!(
        q.fill_from("PL1", 2, vec![track("x")], true, true)
            .is_none()
    );
    let f = q.fill_from("PL1", 3, vec![track("c")], true, true).unwrap();
    assert!(!f.ran_out && !f.was_at_end);
    assert_eq!(ids(&q), ["a", "b", "c"]);

    q.index = Some(2);
    assert!(!q.advance());
    assert!(q.fill.as_ref().unwrap().ran_out);
    let f = q
        .fill_from("PL1", 3, vec![track("d")], false, true)
        .unwrap();
    assert!(f.ran_out && f.was_at_end);
    assert!(q.fill.is_none());
    assert!(q.advance());
    assert_eq!(q.current().unwrap().id, "d");
}

#[test]
fn waiting_for_a_playlist_comes_before_repeating_it() {
    let mut q = Queue::new(Repeat::All);
    q.replace(vec![track("a"), track("b")], 1, filling("PL1", 1));

    assert!(!q.advance());
    assert_eq!(q.index, Some(1));

    let f = q.fill_from("PL1", 1, vec![], false, true).unwrap();
    assert!(f.ran_out && f.was_at_end);
    assert!(q.fill.is_none());
    assert!(q.advance());
    assert_eq!(q.index, Some(0));
}

#[test]
fn filling_stops_when_something_else_plays() {
    let mut q = Queue::new(Repeat::Off);
    q.replace(vec![track("a")], 0, filling("PL1", 1));

    assert!(
        q.fill_from("PL1", 1, vec![track("b")], true, false)
            .is_none()
    );
    assert!(q.fill.is_some());
    assert!(
        q.fill_from("PL1", 1, vec![track("c")], false, false)
            .is_none()
    );
    assert!(q.fill.is_none());
    assert_eq!(ids(&q), ["a"]);

    q.replace(vec![track("a")], 0, filling("PL1", 2));
    q.advance();
    q.started();
    assert!(!q.fill.as_ref().unwrap().ran_out);
}

fn numbered(n: usize) -> Vec<String> {
    (0..n).map(|i| i.to_string()).collect()
}

#[test]
fn shuffle_on_puts_the_song_playing_first_and_off_puts_the_order_back() {
    let songs = numbered(40);
    let refs: Vec<&str> = songs.iter().map(String::as_str).collect();
    let mut q = queue(&refs, 5, Repeat::Off);
    q.toggle_shuffle();
    assert!(q.shuffled());

    assert_eq!((ids(&q)[0], q.index), ("5", Some(0)));
    let mut rest: Vec<&str> = ids(&q)[1..].to_vec();
    let others: Vec<&str> = refs.iter().copied().filter(|&s| s != "5").collect();

    assert_ne!(rest, others);
    rest.sort_by_key(|s| s.parse::<u32>().unwrap());
    assert_eq!(rest, others);

    q.advance();
    q.advance();
    let playing = q.current().unwrap().id.clone();
    q.toggle_shuffle();
    assert!(!q.shuffled());
    assert_eq!(ids(&q), refs);
    assert_eq!(q.current().unwrap().id, playing);

    q.index = None;
    q.toggle_shuffle();
    assert_ne!(ids(&q), refs);
    q.toggle_shuffle();
    assert_eq!((ids(&q), q.index), (refs.clone(), None));

    let mut empty = Queue::new(Repeat::Off);
    empty.toggle_shuffle();
    assert!(!empty.shuffled());

    q.toggle_shuffle();
    q.replace(vec![track("a")], 0, None);
    assert!(!q.shuffled());
}

#[test]
fn songs_added_while_shuffled_stay_beside_the_song_playing() {
    let mut q = queue(&["a", "b", "c", "d", "e"], 0, Repeat::Off);
    q.toggle_shuffle();

    let at = q.index.unwrap() + 1;
    q.tracks.insert(at, track("x"));
    q.advance();
    q.advance();
    q.play_next(track("y"));
    q.enqueue(track("z"));
    let playing = q.current().unwrap().id.clone();
    q.toggle_shuffle();
    let order = ids(&q);
    let i = q.index.unwrap();
    assert_eq!(order[i], playing);
    assert_eq!(order[i - 1], "x");
    assert_eq!(order[i + 1..i + 3], ["y", "z"]);
    let theirs: Vec<&str> = order
        .iter()
        .copied()
        .filter(|s| !["x", "y", "z"].contains(s))
        .collect();
    assert_eq!(theirs, ["a", "b", "c", "d", "e"]);

    let mut q = queue(&["a", "b", "c"], 0, Repeat::Off);
    q.toggle_shuffle();
    let before = q.tracks[2].id.clone();
    q.enqueue(track("z"));
    q.index = Some(3);
    q.toggle_shuffle();
    let order = ids(&q);
    let i = q.index.unwrap();
    assert_eq!(order[i], "z");
    assert_eq!(order[i - 1], before);
}

#[test]
fn additional_shuffled_playlist_pages_preserve_queue_order() {
    let songs = numbered(40);
    let refs: Vec<&str> = songs.iter().map(String::as_str).collect();
    let mut q = Queue::new(Repeat::Off);
    assert!(q.replace_shuffled(
        refs[..10].iter().map(|s| track(s)).collect(),
        filling("PL1", 1)
    ));
    q.advance();
    q.advance();

    let first: Vec<String> = ids(&q)[..4].iter().map(|s| s.to_string()).collect();
    let more: Vec<Track> = (10..40).map(|i| track(&i.to_string())).collect();
    q.fill_from("PL1", 1, more, true, true).unwrap();
    assert_eq!(ids(&q)[..4], first);
    assert_ne!(ids(&q)[4..], refs[4..]);
    let mut all = ids(&q);
    all.sort_by_key(|s| s.parse::<u32>().unwrap());
    assert_eq!(all, refs);
    q.toggle_shuffle();
    assert_eq!(ids(&q), refs);

    q.fill_from("PL1", 1, vec![track("40")], false, true)
        .unwrap();
    assert_eq!(ids(&q).last(), Some(&"40"));
}

#[test]
fn a_saved_session_keeps_the_songs_around_the_current_one() {
    let songs: Vec<String> = (0..300).map(|i| i.to_string()).collect();
    let refs: Vec<&str> = songs.iter().map(String::as_str).collect();
    let q = queue(&refs, 120, Repeat::Off);
    let (saved, i) = q.saved().unwrap();
    assert_eq!((saved.len(), i), (200, 50));
    assert_eq!(saved[i].id, "120");
    let q = queue(&refs[..10], 3, Repeat::Off);
    let (saved, i) = q.saved().unwrap();
    assert_eq!((saved.len(), i), (10, 3));
    assert!(Queue::new(Repeat::Off).saved().is_none());
}

#[test]
fn a_saved_session_stays_shuffled() {
    let songs: Vec<String> = (0..300).map(|i| i.to_string()).collect();
    let refs: Vec<&str> = songs.iter().map(String::as_str).collect();
    let mut q = queue(&refs, 0, Repeat::Off);
    q.toggle_shuffle();
    let (saved, i) = q.saved().unwrap();
    let order = q.saved_order().unwrap();

    let mut kept: Vec<&str> = saved.iter().map(|t| t.id.as_str()).collect();
    kept.sort_by_key(|s| s.parse::<u32>().unwrap());
    assert_eq!(order, kept);

    let mut back = Queue::new(Repeat::Off);
    back.adopt(saved.to_vec(), i, Some(order));
    assert!(back.shuffled());
    back.toggle_shuffle();
    assert_eq!(ids(&back), kept);
    assert!(queue(&refs, 0, Repeat::Off).saved_order().is_none());
}
