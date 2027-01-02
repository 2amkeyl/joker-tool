use super::{Rng, dither, merge, shuffle_to_play, spread};
use crate::model::{Link, Track};
use crate::ui::queue::{Queue, Repeat};

fn tracks(songs: &[&str]) -> Vec<Track> {
    songs
        .iter()
        .map(|s| {
            let p: Vec<&str> = s.split('/').collect();
            let link = |name: &str| Link {
                name: name.into(),
                id: None,
            };
            Track {
                id: s.to_string(),
                artists: vec![link(p[0])]
                    .into_iter()
                    .filter(|a| !a.name.is_empty())
                    .collect(),
                album: Some(link(p[1])),
                ..Default::default()
            }
        })
        .collect()
}

fn shuffled(songs: &[&str], before: &[&str], seed: u64) -> Vec<Track> {
    let mut v = tracks(songs);
    spread(&mut v, &tracks(before), &mut Rng::new(seed));
    let (mut a, mut b): (Vec<String>, Vec<String>) = (
        v.iter().map(|t| t.id.clone()).collect(),
        songs.iter().map(|s| s.to_string()).collect(),
    );
    a.sort();
    b.sort();
    assert_eq!(a, b, "every song once");
    v
}

fn artists(v: &[Track]) -> Vec<String> {
    v.iter()
        .map(|t| t.artists.first().map_or(String::new(), |a| a.name.clone()))
        .collect()
}

fn repeats(v: &[Track]) -> usize {
    artists(v)
        .windows(2)
        .filter(|w| w[0] == w[1] && !w[0].is_empty())
        .count()
}

fn longest(v: &[Track]) -> usize {
    let a = artists(v);
    (0..a.len())
        .map(|i| a[i..].iter().take_while(|x| **x == a[i]).count())
        .max()
        .unwrap_or(0)
}

#[test]
fn no_artist_plays_twice_in_a_row_when_that_can_be_helped() {
    let songs = [
        "a/x/1", "a/x/2", "a/y/3", "a/y/4", "b/z/1", "b/z/2", "b/z/3", "c/w/1", "c/w/2", "d/v/1",
    ];
    for seed in 0..500 {
        assert_eq!(repeats(&shuffled(&songs, &[], seed)), 0, "seed {seed}");
    }

    let half = ["a/x/1", "a/x/2", "a/x/3", "b/y/1", "c/z/1", "d/w/1"];
    for seed in 0..500 {
        assert_eq!(repeats(&shuffled(&half, &[], seed)), 0, "seed {seed}");
    }
}

#[test]
fn the_first_song_isnt_by_the_artist_playing() {
    for seed in 0..200 {
        let v = shuffled(&["a/x/1", "a/x/2", "b/y/1", "c/z/1"], &["a/x/0"], seed);
        assert_ne!(artists(&v)[0], "a", "seed {seed}");
        assert_eq!(repeats(&v), 0, "seed {seed}");
    }

    for seed in 0..200 {
        assert_eq!(
            artists(&shuffled(&["a/x/1", "a/x/2", "b/y/1"], &["a/x/0"], seed)),
            ["b", "a", "a"],
            "seed {seed}"
        );
    }
}

#[test]
fn a_run_before_counts_whole() {
    for seed in 0..200 {
        let mut v = tracks(&["a/x/0", "a/x/9"]);
        v.extend(shuffled(
            &["a/x/1", "a/x/2", "b/y/1"],
            &["a/x/0", "a/x/9"],
            seed,
        ));
        assert_eq!(longest(&v), 2, "seed {seed}: {:?}", artists(&v));
    }
}

#[test]
fn mostly_one_artist_still_spreads_out() {
    let songs = [
        "a/x/1", "a/x/2", "a/x/3", "a/x/4", "a/x/5", "a/x/6", "b/y/1", "c/z/1", "d/w/1",
    ];
    for seed in 0..500 {
        let v = shuffled(&songs, &[], seed);
        assert_eq!(longest(&v), 2, "seed {seed}: {:?}", artists(&v));
    }
}

#[test]
fn an_artists_albums_take_turns() {
    for seed in 0..200 {
        let v = shuffled(&["a/x/1", "a/x/2", "a/y/1", "a/y/2"], &[], seed);
        let albums: Vec<String> = v
            .iter()
            .map(|t| t.album.as_ref().unwrap().name.clone())
            .collect();
        assert!(
            albums.windows(2).all(|w| w[0] != w[1]),
            "seed {seed}: {albums:?}"
        );
    }
}

#[test]
fn the_same_seed_gives_the_same_order_and_others_differ() {
    let songs = [
        "a/x/1", "a/x/2", "b/y/1", "b/y/2", "c/z/1", "c/z/2", "d/w/1", "e/v/1",
    ];
    let ids = |seed| {
        shuffled(&songs, &[], seed)
            .into_iter()
            .map(|t| t.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(7), ids(7));
    let orders: std::collections::HashSet<_> = (0..50).map(ids).collect();
    assert!(orders.len() > 20, "only {} orders", orders.len());
}

#[test]
fn any_mix_of_artists_has_the_fewest_in_a_row() {
    let mut rng = Rng::new(42);
    for seed in 0..300 {
        let (count, by) = (2 + rng.below(30), 1 + rng.below(8));
        let songs: Vec<String> = (0..count)
            .map(|i| format!("{}/{}/{i}", rng.below(by), rng.below(3)))
            .collect();
        let songs: Vec<&str> = songs.iter().map(String::as_str).collect();
        let v = shuffled(&songs, &[], seed);

        let a = artists(&v);
        let most = a
            .iter()
            .map(|x| a.iter().filter(|y| *y == x).count())
            .max()
            .unwrap();
        assert_eq!(
            longest(&v),
            most.div_ceil(a.len() - most + 1),
            "seed {seed}: {a:?}"
        );
    }
}

#[test]
fn playing_shuffled_leaves_hidden_explicit_songs_out_of_the_way() {
    let mut q = Queue::new(Repeat::Off);
    q.replace(tracks(&["d/w/0"]), 0, None);
    q.hide_explicit = true;
    for _ in 0..50 {
        let mut t = tracks(&["a/x/1", "a/x/2", "b/y/1", "c/z/1"]);
        t[3].explicit = true;
        shuffle_to_play(&mut t, &q);
        let mut played = Queue::new(Repeat::Off);
        played.hide_explicit = true;
        played.replace(t, 0, None);
        assert_eq!(artists(&played.tracks), ["a", "b", "a"]);
    }

    let mut q = Queue::new(Repeat::Off);
    q.replace(tracks(&["a/x/1"]), 0, None);
    for _ in 0..50 {
        let mut t = tracks(&["a/x/1", "a/x/2", "a/y/3"]);
        shuffle_to_play(&mut t, &q);
        assert_ne!(t[0].id, "a/x/1");
    }
}

#[test]
fn a_big_library_shuffles_quickly() {
    for artist in ["", "a"] {
        let songs: Vec<String> = (0..5000)
            .map(|i| {
                format!(
                    "{artist}{}/x/{i}",
                    if artist.is_empty() {
                        String::new()
                    } else {
                        i.to_string()
                    }
                )
            })
            .collect();
        let songs: Vec<&str> = songs.iter().map(String::as_str).collect();
        let start = std::time::Instant::now();
        assert_eq!(repeats(&shuffled(&songs, &[], 1)), 0);

        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
    }
}

#[test]
fn edge_cases() {
    assert!(shuffled(&[], &["a/x/0"], 1).is_empty());
    assert_eq!(shuffled(&["a/x/1"], &["a/x/0"], 1)[0].id, "a/x/1");

    let one: std::collections::HashSet<_> = (0..50)
        .map(|s| shuffled(&["a/x/1", "a/x/2", "a/x/3"], &[], s)[0].id.clone())
        .collect();
    assert_eq!(one.len(), 3);

    assert_eq!(
        repeats(&shuffled(&["/x/1", "/x/2", "/x/3", "a/y/1"], &[], 3)),
        0
    );
}

fn merge_simple(groups: &[Vec<usize>], last: Option<(usize, usize)>, rng: &mut Rng) -> Vec<usize> {
    use std::collections::VecDeque;
    let mut queues: Vec<VecDeque<(f64, usize)>> =
        groups.iter().map(|g| dither(g, rng).into()).collect();
    let n = queues.iter().map(VecDeque::len).sum::<usize>();
    let ahead = |g| last.filter(|l| l.0 == g).map_or(0, |l| l.1);
    let most = queues
        .iter()
        .enumerate()
        .map(|(g, q)| (q.len() + ahead(g)).div_ceil(n - q.len() + 1))
        .max()
        .unwrap_or(1)
        .max(1);
    let earliest = |queues: &[VecDeque<(f64, usize)>], skip: Option<usize>| {
        let fronts = queues.iter().enumerate().filter(|&(g, _)| Some(g) != skip);
        fronts
            .filter_map(|(g, q)| Some((g, q.front()?.0)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(g, _)| g)
    };
    let (mut order, mut last) = (Vec::with_capacity(n), last.map(|l| l.0));
    for left in (1..=n).rev() {
        let tight = queues
            .iter()
            .position(|q| q.len() > most * (left - q.len()));
        let next = tight
            .or_else(|| earliest(&queues, last))
            .or_else(|| earliest(&queues, None));
        let Some((g, (_, i))) = next.and_then(|g| Some((g, queues[g].pop_front()?))) else {
            break;
        };
        order.push(i);
        last = Some(g);
    }
    order
}

#[test]
fn the_quick_merge_gives_the_same_order_as_the_simple_one() {
    let mut make = Rng::new(5);
    for seed in 0..3000 {
        let count = 1 + make.below(if seed % 10 == 0 { 300 } else { 12 });
        let mut next = 0;
        let groups: Vec<Vec<usize>> = (0..count)
            .map(|_| {
                let big = make.below(4) == 0;
                let len = make.below(if big { 40 } else { 5 });
                next += len;
                (next - len..next).collect()
            })
            .collect();
        let last = (make.below(2) == 0).then(|| (make.below(count), 1 + make.below(3)));
        let (quick, simple) = (
            merge(&groups, last, &mut Rng::new(seed)),
            merge_simple(&groups, last, &mut Rng::new(seed)),
        );
        assert_eq!(
            quick,
            simple,
            "seed {seed}: {:?}",
            groups.iter().map(Vec::len).collect::<Vec<_>>()
        );
    }
}
