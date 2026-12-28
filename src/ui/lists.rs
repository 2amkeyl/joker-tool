use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::backend::{Collection, PlaylistSort};
use crate::model::Track;

const REFRESH_EVERY: Duration = Duration::from_secs(5 * 60);

const KEEP_OPENED: usize = 8;

pub struct Opened {
    pub c: Collection,
    pub load: u64,
    at: Option<Instant>,
    pub complete: bool,
}

struct Moves {
    pending: HashSet<u64>,
    reload: bool,
    last_sent: Instant,
}

const MOVE_UNANSWERED: Duration = Duration::from_secs(60);

struct ListLoad {
    load: u64,
    album: bool,
    stale: bool,
}

#[derive(Debug, PartialEq)]
pub struct Start {
    pub id: String,
    pub load: u64,
    pub album: bool,
    pub stream: bool,
}

#[derive(Debug, PartialEq)]
pub enum Done {
    Kept,
    Reload(Start),
    NotKept,
}

#[derive(Debug, PartialEq)]
pub enum Arrival {
    More,
    Done(Done),
}

pub struct Page {
    pub tracks: Vec<Track>,
    pub done: Option<Done>,
}

#[derive(Default)]
pub struct Lists {
    opened: Vec<Opened>,
    loads: u64,
    running: HashMap<String, ListLoad>,
    moves: HashMap<String, Moves>,
    pub edits: RecentEdits,

    #[cfg(test)]
    move_ids: u64,
}

impl Lists {
    pub fn set_local_collection(&mut self, id: &str, title: &str, tracks: Vec<Track>) {
        let count = tracks.len() as u64;
        let thumbs = tracks.first().map_or_default(|track| track.thumbs.clone());
        let collection = Collection {
            id: id.to_owned(),
            is_album: false,
            title: title.to_owned(),
            subtitle: format!("{count} bài hát"),
            artists: Vec::new(),
            description: None,
            thumbs,
            set_ids: vec![None; tracks.len()],
            tracks,
            count: Some(count),
            sorts: Vec::new(),
        };
        self.running.remove(id);
        self.moves.remove(id);
        if let Some(opened) = self.opened.iter_mut().find(|opened| opened.c.id == id) {
            opened.c = collection;
            opened.at = Some(Instant::now());
            opened.complete = true;
        } else {
            self.opened.insert(
                0,
                Opened {
                    c: collection,
                    load: 0,
                    at: Some(Instant::now()),
                    complete: true,
                },
            );
        }
    }

    pub fn get(&self, id: &str) -> Option<&Opened> {
        self.opened.iter().find(|o| o.c.id == id)
    }

    pub fn collection_mut(&mut self, id: &str) -> Option<&mut Collection> {
        self.opened
            .iter_mut()
            .find(|o| o.c.id == id)
            .map(|o| &mut o.c)
    }

    pub fn loading(&self, id: &str) -> bool {
        self.running.contains_key(id)
    }

    pub fn receiving(&self, id: &str) -> bool {
        self.running
            .get(id)
            .is_some_and(|l| self.get(id).is_some_and(|o| o.load == l.load))
    }

    pub fn move_to_front(&mut self, id: &str) {
        if let Some(i) = self.opened.iter().position(|o| o.c.id == id) {
            let o = self.opened.remove(i);
            self.opened.insert(0, o);
        }
    }

    pub fn load(&mut self, id: &str, album: bool, changed: bool) -> Option<Start> {
        if let Some(m) = self.moves.get_mut(id) {
            m.reload = true;
            if m.last_sent.elapsed() < MOVE_UNANSWERED {
                log::debug!("list {id}: load waits for {} moves", m.pending.len());
                return None;
            }
        }
        if let Some(l) = self.running.get_mut(id) {
            l.stale |= changed;
            log::debug!("list {id}: load {} under way, stale={}", l.load, l.stale);
            return None;
        }
        self.loads += 1;
        let load = self.loads;
        log::debug!(
            "list {id}: load {load} (kept copy: {}, changed: {changed})",
            self.get(id).is_some()
        );
        self.running.insert(
            id.to_owned(),
            ListLoad {
                load,
                album,
                stale: false,
            },
        );
        Some(Start {
            id: id.to_owned(),
            load,
            album,
            stream: !album && self.get(id).is_none(),
        })
    }

    pub fn moving(&self, id: &str) -> bool {
        self.moves
            .get(id)
            .is_some_and(|m| m.last_sent.elapsed() < MOVE_UNANSWERED)
    }

    pub fn visit(&mut self, id: &str, album: bool, now: Instant) -> Option<Start> {
        match self
            .get(id)
            .filter(|o| o.complete)
            .and_then(|o| o.at)
            .map(|at| now.saturating_duration_since(at))
        {
            Some(age) if age <= REFRESH_EVERY => {
                log::debug!("list {id}: kept copy is {age:?} old, not reloading");
                None
            }
            _ => self.load(id, album, false),
        }
    }

    pub fn arrived(
        &mut self,
        load: u64,
        mut c: Collection,
        more: bool,
        keep: &[&str],
    ) -> Option<Arrival> {
        if self.running.get(&c.id).is_none_or(|l| l.load != load) {
            return None;
        }
        let sent = c.tracks.len();
        self.edits.correct_collection(&mut c);
        if !more {
            self.edits.complete_load(&mut c);
        }
        let id = c.id.clone();
        log::debug!(
            "list {id}: load {load} in, {sent} songs sent, {} after local edits, more={more}",
            c.tracks.len()
        );
        let at = Some(Instant::now());
        let complete = !more;
        match self.opened.iter_mut().find(|o| o.c.id == id) {
            Some(o) => {
                *o = Opened {
                    c,
                    load,
                    at,
                    complete,
                }
            }
            None => self.opened.insert(
                0,
                Opened {
                    c,
                    load,
                    at,
                    complete,
                },
            ),
        }
        self.trim(keep);
        if more {
            return Some(Arrival::More);
        }
        self.done(&id, keep).map(Arrival::Done)
    }

    pub fn page(
        &mut self,
        id: &str,
        load: u64,
        tracks: Vec<Track>,
        set_ids: Vec<Option<String>>,
        more: bool,
        keep: &[&str],
    ) -> Option<Page> {
        if self.running.get(id).is_none_or(|l| l.load != load) {
            return None;
        }
        self.edits.prune();
        let sent = tracks.len();
        let edits = &self.edits;
        let (mut tracks, set_ids): (Vec<Track>, Vec<Option<String>>) = tracks
            .into_iter()
            .zip(set_ids)
            .filter(|(t, set)| edits.keeps(id, t, set.as_deref()))
            .unzip();
        match self
            .opened
            .iter_mut()
            .find(|o| o.c.id == id && o.load == load)
        {
            Some(o) => {
                o.c.tracks.extend(tracks.iter().cloned());
                o.c.set_ids.extend(set_ids);
                o.complete = !more;
                if !more {
                    tracks.extend(edits.complete_load(&mut o.c));
                }
                log::debug!(
                    "list {id}: load {load} page, {sent} sent, {} added, {} total, more={more}",
                    tracks.len(),
                    o.c.tracks.len()
                );
            }
            None => {
                log::debug!(
                    "list {id}: load {load} page of {sent} for no kept copy (replaced when complete)"
                );
            }
        }
        let done = if more { None } else { self.done(id, keep) };
        Some(Page { tracks, done })
    }

    pub fn load_failed(&mut self, id: &str, load: u64) {
        if let Some(o) = self
            .opened
            .iter_mut()
            .find(|o| o.c.id == id && o.load == load)
        {
            o.complete = false;
        }
    }

    fn done(&mut self, id: &str, keep: &[&str]) -> Option<Done> {
        let l = self.running.remove(id)?;
        self.trim(keep);
        Some(match (self.get(id).is_some(), l.stale) {
            (false, _) => Done::NotKept,
            (true, true) => Done::Reload(self.load(id, l.album, false)?),
            (true, false) => Done::Kept,
        })
    }

    fn trim(&mut self, keep: &[&str]) {
        let mut i = self.opened.len();
        while self.opened.len() > KEEP_OPENED && i > 0 {
            i -= 1;
            let id = self.opened[i].c.id.as_str();
            if !keep.contains(&id) && !self.running.contains_key(id) {
                self.opened.remove(i);
            }
        }
    }

    pub fn outdate(&mut self) {
        self.opened.iter_mut().for_each(|o| o.at = None);
    }
}

const EDIT_LAG: Duration = Duration::from_secs(180);

const REMOVAL_UNANSWERED: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct RecentEdits {
    removals: HashMap<String, (HashSet<String>, EditAge)>,
    adds: HashMap<String, Vec<(Track, EditAge, u32)>>,
}

#[derive(Clone, Copy)]
struct EditAge {
    made: Instant,
    confirmed: Option<Instant>,
}

impl EditAge {
    fn live(&self, unanswered: Duration) -> bool {
        match self.confirmed {
            Some(t) => t.elapsed() < EDIT_LAG,
            None => self.made.elapsed() < unanswered,
        }
    }
}

impl RecentEdits {
    #[cfg(test)]
    pub fn pending(&self, playlist: &str) -> bool {
        self.adds
            .get(playlist)
            .is_some_and(|a| a.iter().any(|(_, age, _)| age.live(REMOVAL_UNANSWERED)))
            || self
                .removals
                .get(playlist)
                .is_some_and(|(_, age)| age.live(REMOVAL_UNANSWERED))
    }

    fn prune(&mut self) {
        self.removals
            .retain(|_, (_, age)| age.live(REMOVAL_UNANSWERED));
        self.adds.retain(|_, added| {
            added.retain(|(_, age, _)| age.live(REMOVAL_UNANSWERED));
            !added.is_empty()
        });
    }

    fn complete_load(&self, c: &mut Collection) -> Vec<Track> {
        let missing = self.complete(c);

        let listed = c.tracks.len() as u64;
        c.count = c.count.map(|_| listed);
        missing
    }

    fn complete(&self, c: &mut Collection) -> Vec<Track> {
        let mut missing: Vec<Track> = Vec::new();
        for (t, ..) in self.adds.get(&c.id).into_iter().flatten() {
            if !c.tracks.iter().chain(&missing).any(|x| x.id == t.id) {
                missing.push(t.clone());
            }
        }
        c.tracks.extend(missing.iter().cloned());
        c.set_ids.extend(missing.iter().map(|_| None));
        c.count = c
            .count
            .map(|n| (n + missing.len() as u64).max(c.tracks.len() as u64));
        missing
    }

    fn keeps(&self, list: &str, _t: &Track, set_id: Option<&str>) -> bool {
        let taken =
            set_id.is_some_and(|s| self.removals.get(list).is_some_and(|(r, _)| r.contains(s)));
        !taken
    }

    fn correct_collection(&mut self, c: &mut Collection) {
        self.prune();
        log::debug!(
            "edits: {} removals for {} pending",
            self.removals.get(&c.id).map_or(0, |(r, _)| r.len()),
            c.id
        );
        let keep: Vec<bool> = c
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| self.keeps(&c.id, t, c.set_ids.get(i).and_then(Option::as_deref)))
            .collect();
        let dropped: Vec<usize> = keep
            .iter()
            .enumerate()
            .filter(|(_, k)| !**k)
            .map(|(i, _)| i)
            .collect();
        c.remove_rows(&dropped);
    }
}

const SORT_TRIES: u32 = 4;
const SORT_WAIT: f64 = 2.0;

pub struct SortWait {
    actions: serde_json::Value,
    taken: bool,
    tries: u32,
    due: Option<f64>,
}

impl SortWait {
    pub fn arrived(&mut self, sorts: &[PlaylistSort], now: f64) -> bool {
        if !self.taken {
            return false;
        }
        if sorts.iter().any(|s| s.on && s.actions == self.actions) {
            return true;
        }

        if self.due.is_some() {
            return false;
        }
        if self.tries >= SORT_TRIES {
            return true;
        }
        self.tries += 1;
        self.due = Some(now + SORT_WAIT * self.tries as f64);
        false
    }

    pub fn awaiting(&self) -> bool {
        self.taken && self.due.is_none()
    }

    pub fn due(&self) -> Option<f64> {
        self.due
    }

    pub fn take_due(&mut self, now: f64) -> bool {
        let ready = self.due.is_some_and(|d| now >= d);
        if ready {
            self.due = None;
        }
        ready
    }
}

#[cfg(test)]
impl SortWait {
    pub fn taken(&mut self) {
        self.taken = true;
    }
    pub fn new(actions: serde_json::Value) -> Self {
        Self {
            actions,
            taken: false,
            tries: 0,
            due: None,
        }
    }
}

#[cfg(test)]
pub struct Taken {
    at: usize,
    pub track: Track,
    pub set_id: Option<String>,
    below: Option<String>,
}

#[cfg(test)]
impl RecentEdits {
    pub fn remove(&mut self, playlist: &str, items: &[(String, String)]) {
        let (set, age) = self
            .removals
            .entry(playlist.to_owned())
            .or_insert_with(|| (HashSet::new(), EditAge::new()));
        set.extend(items.iter().map(|(_, s)| s.clone()));
        *age = EditAge::new();
        if let Some(added) = self.adds.get_mut(playlist) {
            added.retain(|(t, ..)| !items.iter().any(|(v, _)| *v == t.id));
        }
    }
    pub fn confirm_removal(&mut self, playlist: &str) {
        if let Some((_, age)) = self.removals.get_mut(playlist) {
            age.confirmed = Some(Instant::now());
        }
    }
    pub fn confirm_add(&mut self, playlist: &str, video_ids: &[String]) {
        for (t, age, unanswered) in self.adds.get_mut(playlist).into_iter().flatten() {
            if video_ids.contains(&t.id) {
                age.confirmed.get_or_insert_with(Instant::now);
                *unanswered = unanswered.saturating_sub(1);
            }
        }
    }
}

#[cfg(test)]
impl Lists {
    pub fn put_back(&mut self, list: &str, rows: Vec<Taken>) {
        if let Some((gone, _)) = self.edits.removals.get_mut(list) {
            for s in rows.iter().filter_map(|t| t.set_id.as_ref()) {
                gone.remove(s);
            }
            if gone.is_empty() {
                self.edits.removals.remove(list);
            }
        }
        let Some(c) = self.collection_mut(list) else {
            return;
        };
        for t in rows {
            let same = |(x, s): (&Track, &Option<String>)| {
                if t.set_id.is_some() {
                    *s == t.set_id
                } else {
                    x.id == t.track.id
                }
            };
            if c.tracks.iter().zip(&c.set_ids).any(same) {
                continue;
            }
            let i = t
                .below
                .as_ref()
                .and_then(|b| c.set_ids.iter().position(|s| s.as_ref() == Some(b)))
                .map_or(t.at, |i| i + 1)
                .min(c.tracks.len());
            c.tracks.insert(i, t.track);
            c.set_ids.insert(i.min(c.set_ids.len()), t.set_id);
            c.count = c.count.map(|n| n + 1);
        }
    }
    pub fn move_sent(&mut self, id: &str) -> u64 {
        self.move_ids += 1;
        let m = self.moves.entry(id.to_owned()).or_insert(Moves {
            pending: HashSet::new(),
            reload: false,
            last_sent: Instant::now(),
        });
        m.pending.insert(self.move_ids);
        m.last_sent = Instant::now();
        self.move_ids
    }
    pub fn move_answered(&mut self, id: &str, move_id: u64, ok: bool) -> Option<Start> {
        let m = self.moves.get_mut(id)?;
        if !m.pending.remove(&move_id) {
            return None;
        }
        m.reload |= !ok;
        if !m.pending.is_empty() {
            return None;
        }
        let reload = m.reload;
        self.moves.remove(id);
        if reload {
            self.load(id, false, true)
        } else {
            None
        }
    }
    pub fn clear(&mut self) {
        self.opened.clear();
        self.running.clear();
        self.moves.clear();
    }
    pub fn awaiting_move(&self, id: &str, move_id: u64) -> bool {
        self.moves
            .get(id)
            .is_some_and(|m| m.pending.contains(&move_id))
    }
    pub fn known(&self, id: &str) -> bool {
        self.get(id).is_some() || self.loading(id)
    }
    pub fn forget(&mut self, id: &str) {
        self.opened.retain(|o| o.c.id != id);
        self.running.remove(id);
        self.moves.remove(id);
    }
    pub fn added(&mut self, playlist: &str, tracks: &[Track]) {
        self.edits.add(playlist, tracks);
        if let Some(o) = self
            .opened
            .iter_mut()
            .find(|o| o.c.id == playlist && o.complete)
        {
            self.edits.complete(&mut o.c);
        }
    }
    pub fn add_failed(&mut self, playlist: &str, video_ids: &[String]) {
        let gone = self.edits.add_failed(playlist, video_ids);
        if let Some(o) = self.opened.iter_mut().find(|o| o.c.id == playlist) {
            let rows: Vec<usize> = (0..o.c.tracks.len())
                .filter(|&i| {
                    !o.c.set_ids.get(i).is_some_and(Option::is_some)
                        && gone.contains(&o.c.tracks[i].id)
                })
                .collect();
            o.c.remove_rows(&rows);
        }
    }
}

#[cfg(test)]
pub fn taken(c: &Collection, rows: &[usize]) -> Vec<Taken> {
    rows.iter()
        .map(|&r| Taken {
            at: r,
            track: c.tracks[r].clone(),
            set_id: c.set_ids.get(r).cloned().flatten(),

            below: c.set_ids[..r.min(c.set_ids.len())]
                .iter()
                .rev()
                .find_map(Clone::clone),
        })
        .collect()
}

#[cfg(test)]
impl EditAge {
    fn new() -> Self {
        Self {
            made: Instant::now(),
            confirmed: None,
        }
    }
}

#[cfg(test)]
impl RecentEdits {
    fn add(&mut self, playlist: &str, tracks: &[Track]) {
        self.prune();
        let added = self.adds.entry(playlist.to_owned()).or_default();
        for (i, t) in tracks.iter().enumerate() {
            if tracks[..i].iter().any(|x| x.id == t.id) {
                continue;
            }

            match added.iter_mut().find(|(x, ..)| x.id == t.id) {
                Some((.., unanswered)) => *unanswered += 1,
                None => added.push((t.clone(), EditAge::new(), 1)),
            }
        }
    }
    fn add_failed(&mut self, playlist: &str, video_ids: &[String]) -> Vec<String> {
        let mut gone = Vec::new();
        if let Some(added) = self.adds.get_mut(playlist) {
            added.retain_mut(|(t, age, unanswered)| {
                if !video_ids.contains(&t.id) {
                    return true;
                }
                *unanswered = unanswered.saturating_sub(1);
                let keep = age.confirmed.is_some() || *unanswered > 0;
                if !keep {
                    gone.push(t.id.clone());
                }
                keep
            });
        }
        gone
    }
}

#[cfg(test)]
mod tests;
