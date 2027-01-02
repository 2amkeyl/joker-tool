use crate::model::Track;

#[derive(Clone, Copy, PartialEq)]
pub enum Repeat {
    Off,
    All,
    One,
}

impl Repeat {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Clone)]
pub struct QueueFill {
    pub id: String,
    pub load: u64,
    pub ran_out: bool,
}

pub struct Filled {
    pub ran_out: bool,
    pub was_at_end: bool,
}

pub struct Queue {
    pub tracks: Vec<Track>,
    elsewhere: std::collections::HashSet<String>,
    pub index: Option<usize>,
    pub repeat: Repeat,
    unshuffled: Option<Vec<String>>,
    pub fill: Option<QueueFill>,
    pub hide_explicit: bool,
    pub hidden: std::collections::HashSet<String>,
}

pub struct Saved {
    tracks: Vec<Track>,
    elsewhere: std::collections::HashSet<String>,
    index: Option<usize>,
    fill: Option<QueueFill>,
    unshuffled: Option<Vec<String>>,
    left: (Vec<String>, Option<usize>),
    pages: Vec<(Vec<Track>, bool)>,
}

const SAVED_BEFORE: usize = 50;
const SAVED_AFTER: usize = 150;

impl Queue {
    pub fn new(repeat: Repeat) -> Self {
        Self {
            tracks: Vec::new(),
            elsewhere: Default::default(),
            index: None,
            repeat,
            unshuffled: None,
            fill: None,
            hide_explicit: false,
            hidden: Default::default(),
        }
    }

    pub fn shuffled(&self) -> bool {
        self.unshuffled.is_some()
    }

    pub fn current(&self) -> Option<&Track> {
        self.index.and_then(|i| self.tracks.get(i))
    }

    pub fn plays_elsewhere(&self) -> bool {
        self.current()
            .is_some_and(|t| self.elsewhere.contains(&t.id))
    }

    pub(super) fn note_added(&mut self, id: &str) {
        if !self.tracks.iter().any(|t| t.id == id) {
            self.elsewhere.insert(id.to_owned());
        }
    }

    pub fn at_end(&self) -> bool {
        self.index.is_some_and(|i| i + 1 >= self.tracks.len())
    }

    pub fn replace(
        &mut self,
        mut tracks: Vec<Track>,
        mut start: usize,
        fill: Option<QueueFill>,
    ) -> bool {
        if self.hide_explicit {
            start = tracks.iter().take(start).filter(|t| !t.explicit).count();
            tracks.retain(|t| !t.explicit);
        }
        if tracks.is_empty() {
            return false;
        }
        self.fill = fill;
        self.index = Some(start.min(tracks.len() - 1));
        self.tracks = tracks;
        self.elsewhere.clear();
        self.unshuffled = None;
        true
    }

    pub fn replace_keeping_shuffle(
        &mut self,
        tracks: Vec<Track>,
        start: usize,
        fill: Option<QueueFill>,
    ) -> bool {
        let shuffled = self.shuffled();
        let played = self.replace(tracks, start, fill);
        if played && shuffled {
            self.toggle_shuffle();
        }
        played
    }

    pub fn replace_shuffled(&mut self, mut tracks: Vec<Track>, fill: Option<QueueFill>) -> bool {
        let order = tracks.iter().map(|t| t.id.clone()).collect();
        super::shuffle_to_play(&mut tracks, self);
        let played = self.replace(tracks, 0, fill);
        if played {
            self.unshuffled = Some(order);
        }
        played
    }

    pub fn adopt(&mut self, tracks: Vec<Track>, index: usize, unshuffled: Option<Vec<String>>) {
        self.tracks = tracks;
        self.elsewhere.clear();
        self.index = Some(index);
        self.fill = None;
        self.unshuffled = unshuffled;
        self.drop_explicit();
    }

    pub fn drop_explicit(&mut self) {
        if !self.hide_explicit && self.hidden.is_empty() {
            return;
        }
        let mut i = 0;
        let (cur, mut index) = (self.index, self.index);
        self.tracks.retain(|t| {
            let unwanted = self.hide_explicit && t.explicit || self.hidden.contains(&t.id);
            let keep = !unwanted || Some(i) == cur;
            if !keep && cur.is_some_and(|c| i < c) {
                index = index.map(|c| c - 1);
            }
            i += 1;
            keep
        });
        self.index = index;
    }

    pub fn advance(&mut self) -> bool {
        let Some(i) = self.index else { return false };
        if i + 1 < self.tracks.len() {
            self.index = Some(i + 1);
        } else if let Some(fill) = &mut self.fill {
            fill.ran_out = true;
            return false;
        } else if self.repeat == Repeat::All && !self.tracks.is_empty() {
            self.index = Some(0);
        } else {
            return false;
        }

        self.drop_explicit();
        !self
            .current()
            .is_some_and(|t| self.hide_explicit && t.explicit)
    }

    pub fn add_radio(&mut self, seed: &str, tracks: Vec<Track>) -> bool {
        let have: std::collections::HashSet<String> =
            self.tracks.iter().map(|t| t.id.clone()).collect();
        let was_at_end = self.at_end();
        let added: Vec<Track> = tracks
            .into_iter()
            .filter(|t| {
                t.id != seed && !have.contains(&t.id) && !(self.hide_explicit && t.explicit)
            })
            .collect();
        self.elsewhere.extend(added.iter().map(|t| t.id.clone()));
        self.tracks.extend(added);
        was_at_end
    }

    pub fn back(&mut self) -> bool {
        match self.index.filter(|&i| i > 0) {
            Some(i) => {
                self.index = Some(i - 1);
                self.drop_explicit();
                true
            }
            None => false,
        }
    }

    pub fn upcoming(&self) -> Option<&Track> {
        let i = self.index?;
        match self.repeat {
            Repeat::One => None,
            Repeat::All => self.tracks.get(i + 1).or(self.tracks.first()),
            Repeat::Off => self.tracks.get(i + 1),
        }
    }

    pub fn started(&mut self) {
        if let Some(fill) = &mut self.fill {
            fill.ran_out = false;
        }
    }

    pub fn toggle_shuffle(&mut self) {
        if let Some(order) = self.unshuffled.take() {
            return self.unshuffle(&order);
        }

        if self.tracks.is_empty() {
            return;
        }
        self.unshuffled = Some(self.tracks.iter().map(|t| t.id.clone()).collect());
        let cur = self.index.filter(|&i| i < self.tracks.len());
        if let Some(c) = cur {
            self.tracks[..=c].rotate_right(1);
            self.index = Some(0);
        }
        let (done, rest) = self.tracks.split_at_mut(usize::from(cur.is_some()));
        super::shuffle(rest, done);
    }

    fn unshuffle(&mut self, order: &[String]) {
        let cur = self.index.filter(|&i| i < self.tracks.len());

        let mut places: std::collections::HashMap<&str, std::collections::VecDeque<usize>> =
            Default::default();
        for (i, id) in order.iter().enumerate() {
            places.entry(id).or_default().push_back(i);
        }
        let place: Vec<Option<usize>> = self
            .tracks
            .iter()
            .map(|t| places.get_mut(t.id.as_str()).and_then(|p| p.pop_front()))
            .collect();

        let at = match cur {
            None => (order.len(), 2),
            Some(cur) => match place[cur] {
                Some(p) => (p, 1),
                None => place[..cur]
                    .iter()
                    .rev()
                    .flatten()
                    .next()
                    .map_or((0, 0), |&p| (p, 2)),
            },
        };
        let key = |i: usize| match place[i] {
            Some(p) => (p, 1),
            None if at.1 != 1 => at,
            None => (at.0, if Some(i) < cur { 0 } else { 2 }),
        };

        let mut new: Vec<usize> = (0..self.tracks.len()).collect();
        new.sort_by_key(|&i| key(i));
        self.index = cur.and_then(|cur| new.iter().position(|&i| i == cur));
        let mut old: Vec<Track> = self.tracks.iter_mut().map(std::mem::take).collect();
        self.tracks = new
            .into_iter()
            .map(|i| std::mem::take(&mut old[i]))
            .collect();
    }

    pub fn play_next(&mut self, t: Track) -> bool {
        let at = self.index.map_or(0, |i| i + 1).min(self.tracks.len());
        self.note_added(&t.id);
        self.tracks.insert(at, t);
        if self.index.is_some() {
            return false;
        }
        self.index = Some(0);
        true
    }

    pub fn enqueue(&mut self, t: Track) -> bool {
        self.note_added(&t.id);
        self.tracks.push(t);
        if self.index.is_some() {
            return false;
        }
        self.index = Some(self.tracks.len() - 1);
        true
    }

    pub fn remove(&mut self, i: usize) -> Option<Saved> {
        if i >= self.tracks.len() || Some(i) == self.index {
            return None;
        }
        let before = self.save();
        self.tracks.remove(i);
        if let Some(cur) = self.index.filter(|&c| c > i) {
            self.index = Some(cur - 1);
        }
        Some(self.left(before))
    }

    pub fn clear(&mut self) -> Option<Saved> {
        let keep = self.current().cloned();
        if self.tracks.len() <= usize::from(keep.is_some()) && self.fill.is_none() {
            return None;
        }
        let before = self.save();
        self.tracks = keep.into_iter().collect();
        self.index = self.index.map(|_| 0);
        self.fill = None;
        Some(self.left(before))
    }

    pub fn restore(&mut self, s: Saved, playing_it: impl Fn(&str) -> bool) -> Option<bool> {
        if self.fingerprint() != s.left {
            return None;
        }
        let waiting = self.fill.as_ref().is_some_and(|f| f.ran_out);
        (
            self.tracks,
            self.elsewhere,
            self.index,
            self.fill,
            self.unshuffled,
        ) = (s.tracks, s.elsewhere, s.index, s.fill, s.unshuffled);
        for (tracks, more) in s.pages {
            let Some(f) = &self.fill else { break };
            let (id, load) = (f.id.clone(), f.load);
            self.fill_from(&id, load, tracks, more, playing_it(&id));
        }
        if !waiting {
            return Some(false);
        }
        if self.at_end()
            && let Some(f) = &mut self.fill
        {
            f.ran_out = true;
        }
        Some(!self.at_end())
    }

    pub fn fill_saved(
        &mut self,
        saved: Option<&mut Saved>,
        id: &str,
        load: u64,
        tracks: Vec<Track>,
        more: bool,
        playing_it: bool,
    ) -> Option<Filled> {
        let Some(s) = saved.filter(|s| {
            s.fill
                .as_ref()
                .is_some_and(|f| f.id == id && f.load == load)
        }) else {
            return self.fill_from(id, load, tracks, more, playing_it);
        };
        let untouched = self.fingerprint() == s.left;
        s.pages.push((tracks.clone(), more));
        let filled = self.fill_from(id, load, tracks, more, playing_it);
        if untouched {
            s.left = self.fingerprint();
        }
        filled
    }

    fn save(&self) -> Saved {
        Saved {
            tracks: self.tracks.clone(),
            elsewhere: self.elsewhere.clone(),
            index: self.index,
            fill: self.fill.clone(),
            unshuffled: self.unshuffled.clone(),
            left: Default::default(),
            pages: Vec::new(),
        }
    }

    fn left(&self, mut before: Saved) -> Saved {
        before.left = self.fingerprint();
        before
    }

    fn fingerprint(&self) -> (Vec<String>, Option<usize>) {
        (
            self.tracks.iter().map(|t| t.id.clone()).collect(),
            self.index,
        )
    }

    pub fn move_track(&mut self, from: usize, gap: usize) -> bool {
        if from >= self.tracks.len() || gap > self.tracks.len() || gap == from || gap == from + 1 {
            return false;
        }
        let t = self.tracks.remove(from);
        let to = if gap > from { gap - 1 } else { gap };
        self.tracks.insert(to, t);
        self.index = self.index.map(|i| match i {
            _ if i == from => to,
            _ if from < i && to >= i => i - 1,
            _ if from > i && to <= i => i + 1,
            _ => i,
        });
        true
    }

    pub fn insert_at(&mut self, gap: usize, t: Track) {
        let gap = gap.min(self.tracks.len());
        self.note_added(&t.id);
        self.tracks.insert(gap, t);
        if let Some(i) = &mut self.index
            && gap <= *i
        {
            *i += 1;
        }
    }

    pub fn fill_from(
        &mut self,
        id: &str,
        load: u64,
        tracks: Vec<Track>,
        more: bool,
        playing_it: bool,
    ) -> Option<Filled> {
        let fill = self
            .fill
            .as_mut()
            .filter(|f| f.id == id && f.load == load)?;
        let ran_out = std::mem::take(&mut fill.ran_out);
        if !more {
            self.fill = None;
        }
        if !playing_it {
            return None;
        }
        let hide = self.hide_explicit;

        let was_at_end = self.at_end();
        if let Some(order) = &mut self.unshuffled {
            order.extend(tracks.iter().map(|t| t.id.clone()));
        }
        self.tracks
            .extend(tracks.into_iter().filter(|t| !(hide && t.explicit)));
        if self.unshuffled.is_some() {
            let from = self
                .index
                .map_or(0, |i| i + if was_at_end { 1 } else { 2 })
                .min(self.tracks.len());
            let (done, rest) = self.tracks.split_at_mut(from);
            super::shuffle(rest, done);
        }
        Some(Filled {
            ran_out,
            was_at_end,
        })
    }

    pub fn saved(&self) -> Option<(&[Track], usize)> {
        let i = self.index?;
        let from = i.saturating_sub(SAVED_BEFORE);
        let to = (i + SAVED_AFTER).min(self.tracks.len());
        Some((&self.tracks[from..to], i - from))
    }

    pub fn saved_order(&self) -> Option<Vec<String>> {
        let (kept, _) = self.saved()?;
        let ids: std::collections::HashSet<&str> = kept.iter().map(|t| t.id.as_str()).collect();
        Some(
            self.unshuffled
                .as_ref()?
                .iter()
                .filter(|id| ids.contains(id.as_str()))
                .cloned()
                .collect(),
        )
    }
}

#[cfg(test)]
impl Queue {
    pub fn songs_once(&self) -> Vec<Track> {
        let mut seen = std::collections::HashSet::new();
        self.tracks
            .iter()
            .filter(|t| seen.insert(t.id.as_str()))
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests;
