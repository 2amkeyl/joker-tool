#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Thumb {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

impl Thumb {
    pub fn square_uv(&self) -> egui::Rect {
        use egui::{Rect, pos2};
        let ratio = if self.height > 0 {
            self.width as f32 / self.height as f32
        } else {
            1.0
        };
        if ratio > 1.6 {
            let w = 1.0 / ratio;
            Rect::from_min_max(pos2(0.5 - w / 2.0, 0.0), pos2(0.5 + w / 2.0, 1.0))
        } else if ratio > 1.2 {
            let w = 0.75 / ratio;
            Rect::from_min_max(pos2(0.5 - w / 2.0, 0.125), pos2(0.5 + w / 2.0, 0.875))
        } else {
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Link {
    pub name: String,

    pub id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artists: Vec<Link>,
    pub album: Option<Link>,

    pub duration: Option<u32>,
    pub thumbs: Vec<Thumb>,
    pub track_nr: Option<u16>,

    pub plays: Option<u64>,

    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub music_video: bool,

    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub video: bool,

    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub explicit: bool,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stands_for: Option<String>,
}

impl Track {
    pub fn artist_line(&self) -> String {
        self.artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn has_video(&self) -> bool {
        self.video || self.music_video
    }

    pub fn first_artist_id(&self) -> Option<&str> {
        self.artists.iter().find_map(|a| a.id.as_deref())
    }
}

pub fn pick_thumb(thumbs: &[Thumb], min_px: u32) -> Option<&Thumb> {
    thumbs
        .iter()
        .filter(|t| t.width >= min_px)
        .min_by_key(|t| t.width)
        .or_else(|| thumbs.iter().max_by_key(|t| t.width))
}

pub fn square_crop_px(w: u32, h: u32) -> Option<(u32, u32, u32)> {
    let ratio = if h > 0 { w as f32 / h as f32 } else { 1.0 };
    let side = if ratio > 1.6 {
        h
    } else if ratio > 1.2 {
        (h as f32 * 0.75) as u32
    } else {
        return None;
    };
    Some(((w - side) / 2, (h - side) / 2, side.max(1)))
}

pub fn pick(thumbs: &[Thumb], min_px: u32) -> Option<&str> {
    pick_thumb(thumbs, min_px).map(|t| t.url.as_str())
}

pub fn ytimg_max(url: &str) -> Option<String> {
    let id = url
        .split_once("i.ytimg.com/vi/")?
        .1
        .split('/')
        .next()
        .filter(|id| !id.is_empty())?;
    Some(format!("https://i.ytimg.com/vi/{id}/maxresdefault.jpg"))
}

pub fn sized(url: &str, px: u32) -> String {
    if (url.contains("googleusercontent.com") || url.contains("ggpht.com"))
        && let Some(i) = url.rfind('=')
    {
        let crop = square_crop(&url[i + 1..]);
        return format!(
            "{}=w{px}-h{px}{}-l90-rj",
            &url[..i],
            if crop { "-p" } else { "" }
        );
    }
    url.to_owned()
}

fn square_crop(opts: &str) -> bool {
    let parts: Vec<&str> = opts.split('-').collect();
    if !parts.iter().any(|p| *p == "p" || *p == "c") {
        return false;
    }
    let num = |prefix: char| {
        parts
            .iter()
            .find_map(|p| p.strip_prefix(prefix)?.parse::<u32>().ok())
    };
    parts.iter().any(|p| {
        p.strip_prefix('s')
            .is_some_and(|n| n.parse::<u32>().is_ok())
    }) || matches!((num('w'), num('h')), (Some(w), Some(h)) if w == h)
}

#[cfg(test)]
mod sized_tests {
    use super::{sized, ytimg_max};

    #[test]
    fn a_video_thumbnail_has_a_biggest_size() {
        let listed =
            "https://i.ytimg.com/vi/3JBKp0YbSEc/hq720.jpg?sqp=-oaymwEKCNUGEN8DIABIWg&rs=AMzJL3mWm";
        assert_eq!(
            ytimg_max(listed).as_deref(),
            Some("https://i.ytimg.com/vi/3JBKp0YbSEc/maxresdefault.jpg")
        );
        assert_eq!(
            ytimg_max("https://lh3.googleusercontent.com/abc=w544-h544"),
            None
        );
    }

    #[test]
    fn square_crops_stay_cropped() {
        let base = "https://yt3.ggpht.com/abc";
        assert_eq!(
            sized(&format!("{base}=w120-h120-p-l90-rj"), 544),
            format!("{base}=w544-h544-p-l90-rj")
        );
        assert_eq!(
            sized(&format!("{base}=s88-c-k-c0x00ffffff-no-rj"), 544),
            format!("{base}=w544-h544-p-l90-rj")
        );

        assert_eq!(
            sized("https://lh3.googleusercontent.com/x=w120-h120-l90-rj", 544),
            "https://lh3.googleusercontent.com/x=w544-h544-l90-rj"
        );
        assert_eq!(
            sized(
                "https://lh3.googleusercontent.com/x=w1440-h600-p-l90-rj",
                544
            ),
            "https://lh3.googleusercontent.com/x=w544-h544-l90-rj"
        );
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Target {
    Song(Track),
    Album(String),
    Playlist(String),
    Artist(String),
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Card {
    pub title: String,
    pub subtitle: String,
    pub thumbs: Vec<Thumb>,
    pub target: Target,

    pub round: bool,

    pub links: Vec<Link>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ShelfKind {
    Cards(Vec<Card>),

    Songs { tracks: Vec<Track>, rows: usize },
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Shelf {
    pub title: String,

    pub strapline: Option<String>,
    pub strap_thumb: Option<String>,

    #[serde(default)]
    pub own: bool,
    pub kind: ShelfKind,
}

pub fn quick_picks(shelves: &[Shelf], hl: &str) -> Option<usize> {
    let rows = |s: &Shelf| matches!(s.kind, ShelfKind::Songs { .. });
    if hl == crate::locale::ENGLISH.hl {
        return shelves.iter().position(|s| s.title == "Quick picks");
    }
    shelves.iter().position(rows)
}

#[cfg(test)]
mod quick_picks_tests {
    use super::{Shelf, ShelfKind, quick_picks};

    fn shelf(title: &str, songs: bool) -> Shelf {
        let kind = if songs {
            ShelfKind::Songs {
                tracks: vec![],
                rows: 4,
            }
        } else {
            ShelfKind::Cards(vec![])
        };
        Shelf {
            title: title.into(),
            strapline: None,
            strap_thumb: None,
            own: false,
            kind,
        }
    }

    #[test]
    fn quick_picks_by_title_or_else_the_first_song_rows() {
        assert_eq!(
            quick_picks(
                &[
                    shelf("Listen again", false),
                    shelf("Covers", true),
                    shelf("Quick picks", true)
                ],
                "en"
            ),
            Some(2)
        );

        assert_eq!(
            quick_picks(&[shelf("Listen again", false), shelf("Covers", true)], "en"),
            None
        );
        assert_eq!(
            quick_picks(
                &[
                    shelf("もう一度聴く", false),
                    shelf("曲のミックス", true),
                    shelf("カバー", true)
                ],
                "ja"
            ),
            Some(1)
        );
        assert_eq!(quick_picks(&[shelf("Mixed for you", false)], "ja"), None);
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Chip {
    pub title: String,

    pub params: Option<String>,
    pub selected: bool,
}
