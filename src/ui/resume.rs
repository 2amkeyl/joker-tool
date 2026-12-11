use std::time::Duration;

pub const LONG: u32 = 20 * 60;

const MARGIN: u32 = 60;

const KEPT: usize = 200;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Points(Vec<(String, u32)>);

impl Points {
    pub fn note(&mut self, id: &str, at: u32, duration: u32) {
        if at < MARGIN {
            return;
        }
        self.forget(id);
        if duration >= LONG && at + MARGIN < duration {
            self.0.push((id.to_owned(), at));
            if self.0.len() > KEPT {
                self.0.remove(0);
            }
        }
    }

    pub fn forget(&mut self, id: &str) {
        self.0.retain(|(i, _)| i != id);
    }

    pub fn at(&self, id: &str) -> Option<Duration> {
        self.0
            .iter()
            .find(|(i, _)| i == id)
            .map(|&(_, at)| Duration::from_secs(at.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::{KEPT, LONG, Points};
    use std::time::Duration;

    #[test]
    fn a_long_track_left_partway_picks_up_there() {
        let mut p = Points::default();
        p.note("ep", 1500, 3600);
        assert_eq!(p.at("ep"), Some(Duration::from_secs(1500)));

        p.note("ep", 2000, 3600);
        assert_eq!(p.at("ep"), Some(Duration::from_secs(2000)));

        p.note("ep", 20, 3600);
        assert_eq!(p.at("ep"), Some(Duration::from_secs(2000)));

        p.note("ep", 3590, 3600);
        assert_eq!(p.at("ep"), None);
        p.note("ep", 1500, 3600);
        p.forget("ep");
        assert_eq!(p.at("ep"), None);

        p.note("song", 120, 240);
        assert_eq!(p.at("song"), None);
    }

    #[test]
    fn only_the_latest_are_kept() {
        let mut p = Points::default();
        for i in 0..=KEPT {
            p.note(&i.to_string(), 600, LONG);
        }
        assert_eq!(p.at("0"), None);
        assert!(p.at("1").is_some() && p.at(&KEPT.to_string()).is_some());
    }
}
