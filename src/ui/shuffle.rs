use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use super::queue::Queue;
use crate::model::Track;

pub fn shuffle(v: &mut [Track], before: &[Track]) {
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    spread(v, before, &mut Rng::new(seed));
}

pub fn shuffle_to_play(t: &mut [Track], q: &Queue) {
    let mut shown = t.len();
    if q.hide_explicit {
        t.sort_by_key(|t| t.explicit);
        shown = t.iter().filter(|t| !t.explicit).count();
    }
    let current = q.current();
    shuffle(
        &mut t[..shown],
        current.map_or(&[][..], std::slice::from_ref),
    );
    if shown > 1 && current.is_some_and(|c| c.id == t[0].id) {
        t.swap(0, 1);
    }
}

fn spread(v: &mut [Track], before: &[Track], rng: &mut Rng) {
    let artists = groups(v.iter().enumerate().map(|(i, t)| (i, artist(t))));

    let songs: Vec<Vec<usize>> = artists
        .iter()
        .map(|songs| {
            let mut albums = groups(
                songs
                    .iter()
                    .map(|&i| (i, key(v[i].album.as_ref().map(|a| a.name.as_str())))),
            );
            for a in &mut albums {
                for j in (1..a.len()).rev() {
                    a.swap(j, rng.below(j + 1));
                }
            }
            merge(&albums, None, rng)
        })
        .collect();

    let last = before.last().and_then(artist).and_then(|k| {
        let g = artists
            .iter()
            .position(|s| artist(&v[s[0]]).as_ref() == Some(&k))?;
        Some((
            g,
            before
                .iter()
                .rev()
                .take_while(|t| artist(t).as_ref() == Some(&k))
                .count(),
        ))
    });
    let order = merge(&songs, last, rng);
    let mut old: Vec<Track> = v.iter_mut().map(std::mem::take).collect();
    for (slot, i) in order.into_iter().enumerate() {
        v[slot] = std::mem::take(&mut old[i]);
    }
}

fn merge(groups: &[Vec<usize>], last: Option<(usize, usize)>, rng: &mut Rng) -> Vec<usize> {
    let placed: Vec<Vec<(f64, usize)>> = groups.iter().map(|g| dither(g, rng)).collect();
    let n = placed.iter().map(Vec::len).sum::<usize>();

    let ahead = |g| last.filter(|l| l.0 == g).map_or(0, |l| l.1);
    let most = placed
        .iter()
        .enumerate()
        .map(|(g, q)| (q.len() + ahead(g)).div_ceil(n - q.len() + 1))
        .max()
        .unwrap_or(1)
        .max(1);

    let mut taken = vec![0; placed.len()];
    let left_in = |g: usize, taken: &[usize]| placed[g].len() - taken[g];

    let mut fronts: BinaryHeap<Reverse<Front>> = placed
        .iter()
        .enumerate()
        .filter(|(_, q)| !q.is_empty())
        .map(|(g, q)| {
            Reverse(Front {
                place: q[0].0,
                group: g,
                at: 0,
            })
        })
        .collect();
    let mut sizes: BinaryHeap<(usize, Reverse<usize>)> = placed
        .iter()
        .enumerate()
        .map(|(g, q)| (q.len(), Reverse(g)))
        .collect();
    let (mut order, mut last) = (Vec::with_capacity(n), last.map(|l| l.0));
    for left in (1..=n).rev() {
        while sizes
            .peek()
            .is_some_and(|&(len, Reverse(g))| len != left_in(g, &taken))
        {
            sizes.pop();
        }
        let tight = sizes
            .peek()
            .filter(|&&(len, _)| len > most * (left - len))
            .map(|&(_, Reverse(g))| g);
        let Some(g) = tight
            .or_else(|| earliest(&mut fronts, &taken, last))
            .or_else(|| earliest(&mut fronts, &taken, None))
        else {
            break;
        };
        order.push(placed[g][taken[g]].1);
        taken[g] += 1;
        last = Some(g);
        if let Some(&(place, _)) = placed[g].get(taken[g]) {
            fronts.push(Reverse(Front {
                place,
                group: g,
                at: taken[g],
            }));
        }
        sizes.push((left_in(g, &taken), Reverse(g)));
    }
    order
}

struct Front {
    place: f64,
    group: usize,
    at: usize,
}

impl Ord for Front {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.place
            .total_cmp(&other.place)
            .then(self.group.cmp(&other.group))
    }
}

impl PartialOrd for Front {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Front {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Front {}

fn earliest(
    fronts: &mut BinaryHeap<Reverse<Front>>,
    taken: &[usize],
    skip: Option<usize>,
) -> Option<usize> {
    let mut held = None;
    let found = loop {
        let Some(Reverse(f)) = fronts.peek() else {
            break None;
        };
        if f.at != taken[f.group] {
            fronts.pop();
        } else if Some(f.group) == skip && held.is_none() {
            held = fronts.pop();
        } else {
            break Some(f.group);
        }
    };
    fronts.extend(held);
    found
}

fn dither(items: &[usize], rng: &mut Rng) -> Vec<(f64, usize)> {
    let (n, start) = (items.len() as f64, rng.unit());
    items
        .iter()
        .enumerate()
        .map(|(j, &i)| ((j as f64 + start + (rng.unit() - 0.5) * 0.2) / n, i))
        .collect()
}

fn groups(items: impl Iterator<Item = (usize, Option<String>)>) -> Vec<Vec<usize>> {
    let mut at = HashMap::new();
    let mut out: Vec<Vec<usize>> = Vec::new();
    for (i, k) in items {
        match k.map(|k| *at.entry(k).or_insert(out.len())) {
            Some(g) if g < out.len() => out[g].push(i),
            _ => out.push(vec![i]),
        }
    }
    out
}

fn artist(t: &Track) -> Option<String> {
    key(t.artists.first().map(|a| a.name.as_str()))
}

fn key(name: Option<&str>) -> Option<String> {
    name.map(|n| n.trim().to_lowercase())
        .filter(|n| !n.is_empty())
}

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[cfg(test)]
mod tests;
