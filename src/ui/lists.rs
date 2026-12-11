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
        let thumbs = tracks
            .first()
            .map(|track| track.thumbs.clone())
            .unwrap_or_default();
        let collection = Collection {
            id: id.to_owned(),
            is_album: false,
            save_id: None,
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
mod tests {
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
            save_id: None,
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

        lists.edits.adds.get_mut("PL2").unwrap()[0].1.made =
            Instant::now() - Duration::from_secs(61);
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
        lists.edits.adds.get_mut("PL1").unwrap()[0].1.made =
            Instant::now() - Duration::from_secs(70);

        lists.added("PL1", &[track("b")]);
        assert!(lists.edits.pending("PL1"));
        lists.edits.adds.get_mut("PL1").unwrap()[1].1.made =
            Instant::now() - Duration::from_secs(61);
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
}
