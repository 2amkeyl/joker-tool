use serde_json::{Value, json};

use crate::backend::{ArtistPage, Collection};
use crate::model::{Card, Chip, Link, Shelf, ShelfKind, Target, Thumb, Track};
use crate::ytmapi::Api;

pub struct HomePage {
    pub chips: Vec<Chip>,
    pub shelves: Vec<Shelf>,
    pub continuation: Option<String>,
}

pub async fn home(api: &Api, params: Option<&str>, auth: bool) -> anyhow::Result<HomePage> {
    let mut body = json!({ "browseId": "FEmusic_home" });
    if let Some(p) = params {
        body["params"] = json!(p);
    }
    Ok(parse_home(&api.call("browse", body, auth).await?))
}

fn parse_home(v: &Value) -> HomePage {
    let sec = &v["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]
        ["sectionListRenderer"];
    let chips = arr(&sec["header"]["chipCloudRenderer"]["chips"])
        .iter()
        .map(|c| &c["chipCloudChipRenderer"])
        .filter_map(|c| {
            let selected = c["isSelected"].as_bool().unwrap_or(false);

            let ep = if selected {
                &c["onDeselectedCommand"]
            } else {
                &c["navigationEndpoint"]
            };
            Some(Chip {
                title: text(&c["text"])?,
                params: ep["browseEndpoint"]["params"].as_str().map(str::to_owned),
                selected,
            })
        })
        .collect();
    HomePage {
        chips,
        shelves: shelves(&sec["contents"]),
        continuation: continuation(sec),
    }
}

pub async fn home_more(api: &Api, token: &str, auth: bool) -> anyhow::Result<HomePage> {
    let v = api
        .call("browse", json!({ "continuation": token }), auth)
        .await?;
    let sec = &v["continuationContents"]["sectionListContinuation"];
    Ok(HomePage {
        chips: vec![],
        shelves: shelves(&sec["contents"]),
        continuation: continuation(sec),
    })
}

pub struct MoodGroup {
    pub title: String,
    pub moods: Vec<Mood>,
}

pub struct Mood {
    pub title: String,
    pub params: String,
    pub color: u32,
}

pub struct MoodPage {
    pub params: String,
    pub title: String,
    pub shelves: Vec<Shelf>,
}

pub async fn moods(api: &Api, auth: bool) -> anyhow::Result<Vec<MoodGroup>> {
    Ok(parse_moods(
        &api.call(
            "browse",
            json!({ "browseId": "FEmusic_moods_and_genres" }),
            auth,
        )
        .await?,
    ))
}

fn parse_moods(v: &Value) -> Vec<MoodGroup> {
    let sec = &v["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]
        ["sectionListRenderer"];
    arr(&sec["contents"])
        .iter()
        .filter_map(|s| {
            let g = &s["gridRenderer"];
            let title = text(&g["header"]["gridHeaderRenderer"]["title"])?;
            let moods: Vec<Mood> = arr(&g["items"])
                .iter()
                .filter_map(|i| {
                    let b = &i["musicNavigationButtonRenderer"];
                    let params = b["clickCommand"]["browseEndpoint"]["params"]
                        .as_str()?
                        .to_owned();
                    Some(Mood {
                        title: text(&b["buttonText"])?,
                        params,
                        color: b["solid"]["leftStripeColor"].as_u64().unwrap_or(0) as u32,
                    })
                })
                .collect();
            (!moods.is_empty()).then_some(MoodGroup { title, moods })
        })
        .collect()
}

pub async fn mood(api: &Api, params: &str, auth: bool) -> anyhow::Result<MoodPage> {
    let v = api
        .call(
            "browse",
            json!({ "browseId": "FEmusic_moods_and_genres_category", "params": params }),
            auth,
        )
        .await?;
    Ok(parse_mood(&v, params))
}

fn parse_mood(v: &Value, params: &str) -> MoodPage {
    let sec = &v["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]
        ["sectionListRenderer"];
    MoodPage {
        params: params.to_owned(),
        title: text(&v["header"]["musicHeaderRenderer"]["title"]).unwrap_or_default(),
        shelves: shelves(&sec["contents"]),
    }
}

pub enum Filter {
    Songs,
    Albums,
    Artists,

    Playlists,

    Community,
    Videos,
}

impl Filter {
    fn params(&self) -> &'static str {
        match self {
            Filter::Songs => "EgWKAQIIAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D",
            Filter::Albums => "EgWKAQIYAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D",
            Filter::Artists => "EgWKAQIgAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D",
            Filter::Playlists => "EgeKAQQoADgBahIQAxAEEAkQDhAKEAUQERAQEBU%3D",
            Filter::Community => "EgeKAQQoAEABahIQAxAEEAkQDhAKEAUQERAQEBU%3D",
            Filter::Videos => "EgWKAQIQAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D",
        }
    }
}

async fn search_as(
    api: &Api,
    query: &str,
    filter: Filter,
    auth: bool,
) -> anyhow::Result<Vec<Value>> {
    Ok(search_page_rows(
        &api.call(
            "search",
            json!({ "query": query, "params": filter.params() }),
            auth,
        )
        .await?,
    )
    .0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub text: String,
}

#[derive(Default)]
pub struct SearchPage {
    pub tracks: Vec<Track>,
    pub continuation: Option<String>,
}

fn search_page_rows(v: &Value) -> (Vec<Value>, Option<String>) {
    let mut rows = Vec::new();
    let mut token = None;
    let sections = arr(
        &v["contents"]["tabbedSearchResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]
            ["contents"],
    );
    if !sections.is_empty() {
        for s in sections {
            let shelf = &s["musicShelfRenderer"];
            if shelf.is_null() {
                continue;
            }
            let items = arr(&shelf["contents"]);
            rows.extend(items.iter().cloned());
            token = token
                .or_else(|| continuation(shelf))
                .or_else(|| item_token(items));
        }
        return (rows, token);
    }
    let appended = arr(
        &v["onResponseReceivedActions"][0]["appendContinuationItemsAction"]["continuationItems"],
    );
    if !appended.is_empty() {
        rows.extend(appended.iter().cloned());
        return (rows, item_token(appended));
    }
    let shelf = &v["continuationContents"]["musicShelfContinuation"];
    if !shelf.is_null() {
        let items = arr(&shelf["contents"]);
        rows.extend(items.iter().cloned());
        return (rows, continuation(shelf).or_else(|| item_token(items)));
    }

    let sec = &v["continuationContents"]["sectionListContinuation"];
    for s in arr(&sec["contents"]) {
        let shelf = &s["musicShelfRenderer"];
        let items = arr(&shelf["contents"]);
        rows.extend(items.iter().cloned());
        token = token
            .or_else(|| continuation(shelf))
            .or_else(|| item_token(items));
    }
    (rows, token.or_else(|| continuation(sec)))
}

fn search_rows(v: &Value) -> Vec<Value> {
    search_page_rows(v).0
}

fn track_page(v: &Value) -> SearchPage {
    let (rows, continuation) = search_page_rows(v);
    SearchPage {
        tracks: rows
            .iter()
            .filter_map(|i| list_item(&i["musicResponsiveListItemRenderer"]))
            .collect(),
        continuation,
    }
}

pub async fn search_songs_page(api: &Api, query: &str, auth: bool) -> anyhow::Result<SearchPage> {
    Ok(track_page(
        &api.call(
            "search",
            json!({ "query": query, "params": Filter::Songs.params() }),
            auth,
        )
        .await?,
    ))
}

pub async fn search_more(api: &Api, token: &str, auth: bool) -> anyhow::Result<SearchPage> {
    Ok(track_page(
        &api.call("search", json!({ "continuation": token }), auth)
            .await?,
    ))
}

pub async fn search_songs(api: &Api, query: &str, auth: bool) -> anyhow::Result<Vec<Track>> {
    Ok(search_songs_page(api, query, auth).await?.tracks)
}

pub async fn search_songs_in_english(
    api: &Api,
    query: &str,
    auth: bool,
) -> anyhow::Result<Vec<Track>> {
    let v = api
        .call_in_english(
            "search",
            json!({ "query": query, "params": Filter::Songs.params() }),
            auth,
        )
        .await?;
    Ok(search_rows(&v)
        .iter()
        .filter_map(|i| list_item(&i["musicResponsiveListItemRenderer"]))
        .collect())
}

pub async fn song_plays(api: &Api, t: &Track) -> anyhow::Result<Option<u64>> {
    let query = format!("{} {}", t.artist_line(), t.title);
    Ok(search_songs(api, query.trim(), false)
        .await?
        .into_iter()
        .find(|s| s.id == t.id)
        .and_then(|s| s.plays))
}

pub async fn search_cards(
    api: &Api,
    query: &str,
    filter: Filter,
    auth: bool,
) -> anyhow::Result<Vec<Card>> {
    Ok(search_as(api, query, filter, auth)
        .await?
        .iter()
        .filter_map(|i| list_card(&i["musicResponsiveListItemRenderer"]))
        .collect())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Scope {
    #[default]
    Everywhere,
}

pub async fn suggestions(
    api: &Api,
    input: &str,
    auth: bool,
) -> anyhow::Result<(Vec<Suggestion>, Vec<Card>)> {
    let v = api
        .call(
            "music/get_search_suggestions",
            json!({ "input": input }),
            auth,
        )
        .await?;
    Ok((parse_suggestions(&v), parse_suggested_hits(&v)))
}

fn parse_suggested_hits(v: &Value) -> Vec<Card> {
    arr(&v["contents"][1]["searchSuggestionsSectionRenderer"]["contents"])
        .iter()
        .filter_map(|i| suggested_hit(&i["musicResponsiveListItemRenderer"]))
        .collect()
}

fn suggested_hit(r: &Value) -> Option<Card> {
    if let Some(card) = list_card(r) {
        return Some(card);
    }
    let detail = &r["flexColumns"][1]["musicResponsiveListItemFlexColumnRenderer"]["text"];
    let subtitle = || {
        runs(detail)
            .filter_map(|run| run["text"].as_str())
            .collect::<String>()
    };
    let mut track = list_item(r)?;

    let mut lead = runs(detail);
    if let (Some(kind), Some(dot)) = (lead.next(), lead.next())
        && kind["navigationEndpoint"].is_null()
        && dot["text"]
            .as_str()
            .is_some_and(|value| value.trim() == "•")
    {
        let kind = kind["text"].as_str().unwrap_or_default();
        if track
            .artists
            .first()
            .is_some_and(|artist| artist.id.is_none() && artist.name == kind)
        {
            track.artists.remove(0);
        }
    }
    Some(Card {
        title: track.title.clone(),
        subtitle: subtitle(),
        thumbs: track.thumbs.clone(),
        round: false,
        links: track.artists.clone(),
        target: Target::Song(track),
    })
}

fn parse_suggestions(v: &Value) -> Vec<Suggestion> {
    let items = &v["contents"][0]["searchSuggestionsSectionRenderer"]["contents"];
    arr(items)
        .iter()
        .filter_map(|i| {
            let r = &i["searchSuggestionRenderer"];
            Some(Suggestion {
                text: text(&r["suggestion"])?,
            })
        })
        .collect()
}

pub async fn album(api: &Api, id: &str) -> anyhow::Result<Collection> {
    let v = api.call("browse", json!({ "browseId": id }), false).await?;
    let (mut a, videos) = parse_album(&v, id)
        .ok_or_else(|| anyhow::anyhow!("YouTube Music returned an empty album"))?;
    if !videos.is_empty() {
        let english = if api.locale().hl == crate::locale::ENGLISH.hl {
            None
        } else {
            let v = api
                .call_in_english("browse", json!({ "browseId": id }), false)
                .await;
            v.ok()
                .and_then(|v| parse_album(&v, id))
                .map(|(e, _)| e.tracks.into_iter().map(|t| t.title).collect::<Vec<_>>())
                .filter(|t| t.len() == a.tracks.len())
        };
        songs_for_videos(&mut a, &videos, english.as_deref()).await;
    }
    Ok(a)
}

pub async fn searched_song(api: &Api, video: &Track, clean: bool) -> anyhow::Result<Option<Track>> {
    let title = without_artist(&song_title(&video.title), video);
    let query = match video.artists.first() {
        Some(a) => format!("{title} {}", a.name),
        None => return Ok(None),
    };
    let hits = search_songs_in_english(api, &query, false).await?;
    Ok(hits
        .into_iter()
        .take(5)
        .find(|h| same_song(video, h) && !(clean && h.explicit)))
}

pub async fn recognized_song(
    api: &Api,
    title: &str,
    artist: &str,
) -> anyhow::Result<Result<Track, Option<Track>>> {
    let mut hits = search_songs_in_english(api, &format!("{title} {artist}"), false).await?;
    Ok(
        match hits.iter().take(5).position(|h| heard_as(title, artist, h)) {
            Some(i) => Ok(hits.swap_remove(i)),
            None => Err(hits.into_iter().next()),
        },
    )
}

fn heard_as(title: &str, artist: &str, hit: &Track) -> bool {
    let base = base_title(title);
    let credit = Link {
        name: artist.to_owned(),
        id: None,
    };
    !hit.music_video
        && !base.is_empty()
        && base == base_title(&hit.title)
        && variants(title) == variants(&hit.title)
        && qualifiers_agree(title, &hit.title)
        && hit.artists.first().is_some_and(|a| same_artist(a, &credit))
}

fn same_song(video: &Track, hit: &Track) -> bool {
    let title = without_artist(&song_title(&video.title), video);
    let base = base_title(&title);
    let fits = match (video.duration, hit.duration) {
        (Some(v), Some(s)) => s + 30.max(v / 5) >= v && s <= v * 2,
        _ => false,
    };
    !hit.music_video
        && !base.is_empty()
        && base == base_title(&hit.title)
        && variants(&video.title) == variants(&hit.title)
        && qualifiers_agree(&title, &hit.title)
        && !video.artists.is_empty()
        && video
            .artists
            .iter()
            .all(|a| hit.artists.iter().any(|b| same_artist(a, b)))
        && fits
}

fn qualifiers_agree(a: &str, b: &str) -> bool {
    let harmless = |q: &String| {
        let w: Vec<&str> = q.split(' ').collect();

        matches!(
            w.first(),
            Some(&("feat" | "ft" | "featuring" | "with" | "from" | "avec" | "con" | "mit" | "com"))
        ) || w.iter().any(|w| w.starts_with("remaster"))
            || w.iter().all(|w| w.bytes().all(|c| c.is_ascii_digit()))
    };
    let (qa, qb) = (qualifiers(a), qualifiers(b));
    qa.iter()
        .filter(|q| !qb.contains(q))
        .chain(qb.iter().filter(|q| !qa.contains(q)))
        .all(harmless)
}

fn qualifiers(title: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut depth, mut part) = (0u32, String::new());
    for c in title.chars() {
        match c {
            '(' | '[' => {
                if depth == 0 {
                    part.clear();
                }
                depth += 1;
            }
            ')' | ']' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    out.push(words(&part));
                }
            }
            _ if depth > 0 => part.push(c),
            _ => {}
        }
    }
    out
}

fn without_artist(title: &str, video: &Track) -> String {
    let Some((lead, rest)) = title.split_once(" - ") else {
        return title.to_owned();
    };
    let lead = words(lead);
    if !rest.trim().is_empty() && video.artists.iter().any(|a| words(&a.name) == lead) {
        rest.trim().to_owned()
    } else {
        title.to_owned()
    }
}

fn same_artist(a: &Link, b: &Link) -> bool {
    if a.id.is_some() && a.id == b.id {
        return true;
    }
    let name = words(&a.name);
    let lower = b.name.to_lowercase();
    let parts = [
        " | ", " & ", ", ", " x ", " feat. ", " ft. ", " and ", " with ",
    ]
    .iter()
    .fold(vec![lower.as_str()], |parts, sep| {
        parts.iter().flat_map(|p| p.split(sep)).collect()
    });

    !name.is_empty()
        && std::iter::once(lower.as_str())
            .chain(parts)
            .any(|p| words(p) == name)
}

fn song_title(title: &str) -> String {
    const VIDEO_WORDS: &[&str] = &[
        "official",
        "video",
        "music",
        "lyric",
        "lyrics",
        "lyrical",
        "audio",
        "visualizer",
        "visualiser",
        "hd",
        "4k",
        "hq",
        "mv",
        "clip",
        "videoclip",
        "officiel",
        "full",
        "song",
        "with",
    ];
    const TRAILING: &[&str] = &[
        "official music video",
        "official lyric video",
        "official video",
        "official audio",
        "official visualizer",
        "music video",
        "lyric video",
        "lyrical video",
        "video song",
        "full video",
    ];
    let mut t = title.split(" | ").next().unwrap_or(title).to_owned();

    let mut out = String::new();
    let mut rest = t.as_str();
    while let Some(open) = rest.find(['(', '[']) {
        let close = if rest[open..].starts_with('(') {
            ')'
        } else {
            ']'
        };
        let Some(len) = rest[open..].find(close) else {
            break;
        };
        let inner = &rest[open + 1..open + len];
        out.push_str(&rest[..open]);
        if !words(inner).split(' ').all(|w| VIDEO_WORDS.contains(&w)) {
            out.push_str(&rest[open..=open + len]);
        }
        rest = &rest[open + len + 1..];
    }
    out.push_str(rest);
    t = out.trim().to_owned();
    loop {
        let ends_with = |p: &&str| {
            t.len() >= p.len()
                && t.is_char_boundary(t.len() - p.len())
                && t[t.len() - p.len()..].eq_ignore_ascii_case(p)
        };
        let Some(cut) = TRAILING
            .iter()
            .find(|p| ends_with(p))
            .map(|p| t.len() - p.len())
        else {
            break;
        };
        let shorter = t[..cut]
            .trim_end_matches(|c: char| c.is_whitespace() || "-–|:\"'".contains(c))
            .to_owned();
        if shorter.is_empty() {
            break;
        }
        t = shorter;
    }
    t
}

fn base_title(title: &str) -> String {
    let mut out = String::new();
    let mut depth = 0u32;
    for c in title.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    words(&out)
}

fn variants(title: &str) -> Vec<String> {
    const VARIANTS: &[&str] = &[
        "live",
        "acoustic",
        "remix",
        "remixed",
        "cover",
        "instrumental",
        "karaoke",
        "sped",
        "slowed",
        "reverb",
        "nightcore",
        "8d",
        "demo",
        "unplugged",
        "orchestral",
        "extended",
        "version",
        "mashup",
        "rehearsal",
        "edit",
        "mix",
        "rework",
        "bootleg",
    ];
    let mut found: Vec<String> = words(title)
        .split(' ')
        .filter(|w| VARIANTS.contains(w))
        .map(str::to_owned)
        .collect();
    found.sort();
    found.dedup();
    found
}

fn words(s: &str) -> String {
    let kept: String = s
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

async fn songs_for_videos(a: &mut Collection, videos: &[usize], english: Option<&[String]>) {
    let Some(list) = a.save_id.clone().filter(|l| l.starts_with("OLAK")) else {
        return;
    };
    let songs = match crate::innertube::album_queue(&crate::proxy::http(), &list).await {
        Ok(q) => album_songs(&q),
        Err(e) => {
            log::debug!("album {}: Android VR song list failed: {e:#}", a.id);
            None
        }
    };

    let Some(songs) = songs.filter(|s| s.len() == a.tracks.len()) else {
        log::info!(
            "album {}: no song list that lines up with its {} rows; playing as listed",
            a.id,
            a.tracks.len()
        );
        return;
    };
    let swapped = swap_songs(a, videos, &songs, english);
    log::info!(
        "album {}: {swapped} of {} music videos swapped for the songs",
        a.id,
        videos.len()
    );
}

#[derive(Debug, PartialEq)]
struct AlbumSong {
    id: String,
    title: String,
    duration: Option<u32>,
}

fn album_songs(v: &Value) -> Option<Vec<AlbumSong>> {
    let list = &v["contents"]["singleColumnWatchNextResults"]["playlist"]["playlist"];

    if !list["title"].as_str()?.starts_with("Album") {
        return None;
    }
    arr(&list["contents"])
        .iter()
        .map(|e| {
            let r = &e["playlistPanelVideoRenderer"];
            Some(AlbumSong {
                id: r["videoId"].as_str()?.to_owned(),
                title: text(&r["title"])?,
                duration: text(&r["lengthText"]).and_then(|l| parse_duration(&l)),
            })
        })
        .collect()
}

fn swap_songs(
    a: &mut Collection,
    videos: &[usize],
    songs: &[AlbumSong],
    english: Option<&[String]>,
) -> usize {
    let mut swapped = 0;
    for &i in videos {
        let (Some(t), Some(s)) = (a.tracks.get_mut(i), songs.get(i)) else {
            continue;
        };
        let title = english.and_then(|e| e.get(i)).unwrap_or(&t.title);
        if t.id != s.id && same_title(title, &s.title) {
            (t.id, t.duration) = (s.id.clone(), s.duration.or(t.duration));
            (t.music_video, t.video) = (false, false);
            swapped += 1;
        }
    }
    swapped
}

fn same_title(a: &str, b: &str) -> bool {
    let (a, b) = (words(without_guests(a)), words(without_guests(b)));
    !a.is_empty() && a == b
}

fn without_guests(s: &str) -> &str {
    let s = s.trim_end();
    if let Some(open) = s.rfind(['(', '['])
        && s.ends_with([')', ']'])
    {
        let inner = s[open + 1..].to_lowercase();
        if ["feat", "ft."].iter().any(|p| inner.starts_with(p)) {
            return s[..open].trim_end();
        }
    }
    s
}

fn parse_album(v: &Value, id: &str) -> Option<(Collection, Vec<usize>)> {
    let two = &v["contents"]["twoColumnBrowseResultsRenderer"];
    let h = header(two)?;
    let title = text(&h["title"])?;
    let words: Vec<String> = runs(&h["subtitle"])
        .filter_map(|r| r["text"].as_str())
        .filter(|t| t.trim() != "•")
        .map(str::to_owned)
        .collect();
    let kind = words.first().cloned().unwrap_or_else(|| "Album".into());
    let year = words.iter().rev().find(|w| is_year(w)).cloned();
    let artists = links(&h["straplineTextOne"]);
    let names = artists
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let subtitle = [Some(kind), (!names.is_empty()).then_some(names), year]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" • ");
    let thumbs = thumbs(&h["thumbnail"]["musicThumbnailRenderer"]);
    let link = Link {
        name: title.clone(),
        id: Some(id.to_owned()),
    };
    let rows = arr(&two["secondaryContents"]["sectionListRenderer"]["contents"])
        .iter()
        .flat_map(|s| arr(&s["musicShelfRenderer"]["contents"]));
    let rows: Vec<(Track, bool)> = rows
        .filter_map(|i| {
            Some((
                list_item(&i["musicResponsiveListItemRenderer"])?,
                is_video(i),
            ))
        })
        .collect();
    let videos = rows
        .iter()
        .enumerate()
        .filter(|(_, (_, video))| *video)
        .map(|(i, _)| i)
        .collect();
    let tracks = rows
        .into_iter()
        .map(|(t, _)| album_song(t, &thumbs, &artists, &link))
        .collect();

    let save_id = arr(&h["buttons"]).iter().find_map(|b| {
        let play = &b["musicPlayButtonRenderer"]["playNavigationEndpoint"];
        [
            &play["watchPlaylistEndpoint"],
            &play["watchEndpoint"],
            &b["downloadButtonRenderer"]["command"]["offlinePlaylistEndpoint"],
        ]
        .iter()
        .find_map(|e| e["playlistId"].as_str())
        .map(str::to_owned)
    });
    let a = Collection {
        id: id.to_owned(),
        is_album: true,
        save_id,
        title,
        subtitle,
        artists,
        description: text(&h["description"]["musicDescriptionShelfRenderer"]["description"]),
        thumbs,
        tracks,
        set_ids: Vec::new(),
        count: None,
        owned: false,
        sorts: Vec::new(),
    };
    Some((a, videos))
}

fn album_song(mut t: Track, thumbs: &[Thumb], artists: &[Link], album: &Link) -> Track {
    if t.thumbs.is_empty() {
        t.thumbs = thumbs.to_vec();
    }
    if t.artists.is_empty() {
        t.artists = artists.to_vec();
    }
    t.album.get_or_insert_with(|| album.clone());
    t
}

pub async fn playlist(
    api: &Api,
    id: &str,
    auth: bool,
    limit: Option<usize>,
) -> anyhow::Result<Collection> {
    let (mut pl, mut token, limit) = playlist_start(api, id, auth, limit).await?;
    while pl.tracks.len() < limit {
        let Some(t) = token.take() else { break };
        let (more, ids, next) = playlist_more(api, &t, auth).await?;
        if more.is_empty() {
            break;
        }
        pl.tracks.extend(more);
        pl.set_ids.extend(ids);
        token = next;
    }
    pl.tracks.truncate(limit);
    pl.set_ids.truncate(limit);
    Ok(pl)
}

pub async fn playlist_start(
    api: &Api,
    id: &str,
    auth: bool,
    limit: Option<usize>,
) -> anyhow::Result<(Collection, Option<String>, usize)> {
    let browse = format!("VL{id}");
    let v = api
        .call("browse", json!({ "browseId": browse }), auth)
        .await?;
    let Some((mut pl, token, count)) = parse_playlist(&v, id) else {
        anyhow::bail!("YouTube Music returned an empty playlist");
    };

    let all = if id.starts_with("RD") {
        count.map_or(500, |c| c as usize)
    } else {
        usize::MAX
    };
    let limit = limit.map_or(all, |l| l.min(all));
    pl.tracks.truncate(limit);
    pl.set_ids.truncate(limit);
    Ok((pl, token, limit))
}

pub async fn playlist_more(
    api: &Api,
    token: &str,
    auth: bool,
) -> anyhow::Result<(Vec<Track>, Vec<Option<String>>, Option<String>)> {
    let v = api
        .call("browse", json!({ "continuation": token }), auth)
        .await?;
    Ok(playlist_continuation(&v))
}

fn parse_playlist(v: &Value, id: &str) -> Option<(Collection, Option<String>, Option<u64>)> {
    let two = &v["contents"]["twoColumnBrowseResultsRenderer"];
    let h = header(two)?;
    let shelf = &two["secondaryContents"]["sectionListRenderer"]["contents"][0];
    let shelf = if shelf["musicPlaylistShelfRenderer"].is_null() {
        &shelf["musicShelfRenderer"]
    } else {
        &shelf["musicPlaylistShelfRenderer"]
    };
    let (tracks, set_ids, token) = list_page(arr(&shelf["contents"]));
    let token = token.or_else(|| continuation(shelf));

    let face = &h["facepile"]["avatarStackViewModel"];
    let owner = face["text"]["content"].as_str().map(|name| Link {
        name: name.to_owned(),
        id:
            face["rendererContext"]["commandContext"]["onTap"]["innertubeCommand"]["browseEndpoint"]
                ["browseId"]
                .as_str()
                .map(str::to_owned),
    });
    let owners: Vec<Link> = owner
        .into_iter()
        .chain(links(&h["straplineTextOne"]))
        .collect();
    let count = song_count(&h["secondSubtitle"]);
    let sub: Vec<String> = owners.first().map(|o| o.name.clone()).into_iter().collect();
    let count = count.or(Some(tracks.len() as u64));
    let thumb = &h["thumbnail"];
    let thumb = if thumb["musicThumbnailRenderer"].is_null() {
        &thumb["croppedSquareThumbnailRenderer"]
    } else {
        &thumb["musicThumbnailRenderer"]
    };
    Some((
        Collection {
            id: id.to_owned(),
            is_album: false,
            save_id: None,
            title: text(&h["title"])?,
            subtitle: sub.join(" • "),
            count,
            artists: owners.into_iter().filter(|o| o.id.is_some()).collect(),
            description: text(&h["description"]["musicDescriptionShelfRenderer"]["description"]),
            thumbs: thumbs(thumb),
            tracks,
            set_ids,
            owned: owned(two),
            sorts: sorts(shelf),
        },
        token,
        count,
    ))
}

fn sorts(shelf: &Value) -> Vec<crate::backend::PlaylistSort> {
    let menu = &shelf["header"]["musicSideAlignedItemRenderer"]["startItems"][0]["sortFilterSubMenuRenderer"]
        ["subMenuItems"];
    arr(menu)
        .iter()
        .filter_map(|item| {
            let actions = &item["serviceEndpoint"]["playlistEditEndpoint"]["actions"];
            Some(crate::backend::PlaylistSort {
                name: item["title"].as_str()?.to_owned(),
                on: item["selected"].as_bool() == Some(true),
                manual: actions[0]["playlistVideoOrder"] == 0,
                actions: actions.is_array().then(|| actions.clone())?,
            })
        })
        .collect()
}

fn header(two: &Value) -> Option<&Value> {
    let c = &two["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"][0];
    [
        &c["musicResponsiveHeaderRenderer"],
        &c["musicEditablePlaylistDetailHeaderRenderer"]["header"]["musicResponsiveHeaderRenderer"],
    ]
    .into_iter()
    .find(|h| !h.is_null())
}

fn owned(two: &Value) -> bool {
    !two["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"][0]["musicEditablePlaylistDetailHeaderRenderer"].is_null()
}

fn playlist_continuation(v: &Value) -> (Vec<Track>, Vec<Option<String>>, Option<String>) {
    let items =
        &v["onResponseReceivedActions"][0]["appendContinuationItemsAction"]["continuationItems"];
    if !items.is_null() {
        return list_page(arr(items));
    }
    let cont = &v["continuationContents"];

    let shelf = if cont["musicPlaylistShelfContinuation"].is_null() {
        &cont["musicShelfContinuation"]
    } else {
        &cont["musicPlaylistShelfContinuation"]
    };
    let (tracks, ids, token) = list_page(arr(&shelf["contents"]));
    (tracks, ids, token.or_else(|| continuation(shelf)))
}

fn list_page(items: &[Value]) -> (Vec<Track>, Vec<Option<String>>, Option<String>) {
    let (tracks, ids) = items
        .iter()
        .filter_map(|i| {
            let r = &i["musicResponsiveListItemRenderer"];
            if r.is_null() {
                return None;
            }
            Some((
                list_item(r)?,
                r["playlistItemData"]["playlistSetVideoId"]
                    .as_str()
                    .map(str::to_owned),
            ))
        })
        .unzip();
    (tracks, ids, item_token(items))
}

pub async fn artist(api: &Api, id: &str, auth: bool) -> anyhow::Result<ArtistPage> {
    let body = json!({ "browseId": id });
    let v = api.call("browse", body, auth).await?;
    parse_artist(&v, id)
        .ok_or_else(|| anyhow::anyhow!("YouTube Music returned an empty artist page"))
}

fn parse_artist(v: &Value, id: &str) -> Option<ArtistPage> {
    let h = ["musicImmersiveHeaderRenderer", "musicVisualHeaderRenderer"]
        .iter()
        .map(|k| &v["header"][*k])
        .find(|h| !h.is_null())?;
    let name = text(&h["title"])?;
    let sub = &h["subscriptionButton"]["subscribeButtonRenderer"];
    let subscribers = text(&sub["subscriberCountText"])
        .or_else(|| text(&sub["shortSubscriberCountText"]))
        .and_then(|t| count(&t));
    let sections = arr(
        &v["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]
            ["contents"],
    );
    let me = Link {
        name: name.clone(),
        id: Some(id.to_owned()),
    };
    let mut page = ArtistPage {
        id: id.to_owned(),
        banner: thumbs(&h["thumbnail"]["musicThumbnailRenderer"]),
        subscribers,
        description: text(&h["description"]),
        top: Vec::new(),
        top_playlist: None,
        albums: Vec::new(),
        videos: Vec::new(),
        library: Vec::new(),
        playlists: Vec::new(),
        similar: Vec::new(),
        name,
    };
    for s in sections {
        let shelf = &s["musicShelfRenderer"];
        if !shelf.is_null() && page.top.is_empty() {
            page.top = arr(&shelf["contents"])
                .iter()
                .filter_map(|i| list_item(&i["musicResponsiveListItemRenderer"]))
                .collect();
            let ep = if shelf["bottomEndpoint"].is_null() {
                &shelf["title"]["runs"][0]["navigationEndpoint"]
            } else {
                &shelf["bottomEndpoint"]
            };
            page.top_playlist = ep["browseEndpoint"]["browseId"]
                .as_str()
                .map(|b| b.strip_prefix("VL").unwrap_or(b).to_owned());
            continue;
        }
        if page.description.is_none() {
            page.description = text(&s["musicDescriptionShelfRenderer"]["description"]);
        }
        let carousel = &s["musicCarouselShelfRenderer"];
        let header = &carousel["header"]["musicCarouselShelfBasicHeaderRenderer"];

        if header["title"]["runs"][0]["navigationEndpoint"]["browseEndpoint"]["browseId"]
            .as_str()
            .is_some_and(|b| b.starts_with("MPLA"))
        {
            page.library = arr(&carousel["contents"])
                .iter()
                .filter_map(|i| two_row(&i["musicTwoRowItemRenderer"]))
                .collect();
            continue;
        }
        let title = text(&header["title"]).unwrap_or_default();

        let kind = if title.starts_with("Single") {
            "Single"
        } else {
            "Album"
        };
        for card in arr(&carousel["contents"])
            .iter()
            .filter_map(|i| two_row(&i["musicTwoRowItemRenderer"]))
        {
            match card.target {
                Target::Album(_) => {
                    let (kind, rest) = card
                        .subtitle
                        .split_once(" • ")
                        .unwrap_or((kind, &card.subtitle));
                    let subtitle = [kind, me.name.as_str(), rest]
                        .iter()
                        .filter(|s| !s.is_empty())
                        .copied()
                        .collect::<Vec<_>>()
                        .join(" • ");
                    let links = if card.links.is_empty() {
                        vec![me.clone()]
                    } else {
                        card.links.clone()
                    };
                    page.albums.push(Card {
                        subtitle,
                        links,
                        ..card
                    });
                }
                Target::Playlist(_) => page.playlists.push(card),
                Target::Artist(_) => page.similar.push(card),
                Target::Song(_) => page.videos.push(card),
            }
        }
    }
    Some(page)
}

/// Fetches the plain lyrics exposed on YouTube Music's Lyrics tab. This is an
/// additional fallback when third-party providers cannot find a match.
pub async fn lyrics(api: &Api, video_id: &str) -> anyhow::Result<Option<String>> {
    let watch = api
        .call("next", json!({ "videoId": video_id }), false)
        .await?;
    let tabs = &watch["contents"]["singleColumnMusicWatchNextResultsRenderer"]["tabbedRenderer"]["watchNextTabbedResultsRenderer"]
        ["tabs"];
    let tabs = arr(tabs);
    let Some(browse_id) = tabs
        .iter()
        .filter_map(|tab| tab["tabRenderer"]["endpoint"]["browseEndpoint"]["browseId"].as_str())
        .find(|id| id.starts_with("MPLY"))
    else {
        return Ok(None);
    };
    let page = api
        .call("browse", json!({ "browseId": browse_id }), false)
        .await?;
    let text: String = arr(&page["contents"]["sectionListRenderer"]["contents"])
        .iter()
        .flat_map(|section| arr(&section["musicDescriptionShelfRenderer"]["description"]["runs"]))
        .filter_map(|run| run["text"].as_str())
        .collect();
    Ok((!text.trim().is_empty()).then_some(text))
}

/// The title and artist to look lyrics up by where only names match (LRCLIB).
pub fn lyrics_names(t: &Track) -> (String, String) {
    let title = without_artist(&song_title(&t.title), t);
    (
        without_guests(&title).to_owned(),
        t.artists
            .first()
            .map(|a| a.name.clone())
            .unwrap_or_default(),
    )
}

fn song_count(subtitle: &Value) -> Option<u64> {
    let parts: Vec<&str> = runs(subtitle)
        .filter_map(|r| r["text"].as_str())
        .filter(|t| t.trim() != "•")
        .collect();
    let part = parts
        .iter()
        .find(|t| ["song", "track", "video"].iter().any(|w| t.contains(w)))
        .or(parts.get(if parts.len() == 3 { 1 } else { 0 }))?;

    leading_int(&part[part.find(|c: char| c.is_ascii_digit())?..])
}

fn leading_int(s: &str) -> Option<u64> {
    let mut digits = String::new();
    let mut chars = s.trim_start().chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else if digits.is_empty()
            || !matches!(c, ',' | '.' | ' ' | '\u{a0}' | '\u{202f}')
            || !chars.peek().is_some_and(char::is_ascii_digit)
        {
            break;
        }
    }
    digits.parse().ok()
}

pub async fn song(api: &Api, video_id: &str, auth: bool) -> anyhow::Result<Option<Track>> {
    let body =
        json!({"videoId": video_id, "isAudioOnly": true, "enablePersistentPlaylistPanel": true});
    let v = api.call("next", body, auth).await?;
    let panel = &v["contents"]["singleColumnMusicWatchNextResultsRenderer"]["tabbedRenderer"]["watchNextTabbedResultsRenderer"]
        ["tabs"][0]["tabRenderer"]["content"]["musicQueueRenderer"]["content"]["playlistPanelRenderer"];
    Ok(panel_page(panel)
        .0
        .into_iter()
        .map(|(t, _)| t)
        .find(|t| t.id == video_id))
}

pub async fn resolve(api: &Api, url: &str) -> anyhow::Result<Option<Target>> {
    let v = api
        .call("navigation/resolve_url", json!({ "url": url }), false)
        .await?;
    Ok(v["endpoint"]["browseEndpoint"]["browseId"]
        .as_str()
        .and_then(crate::link::page))
}

pub async fn new_albums(api: &Api, auth: bool) -> anyhow::Result<Vec<Card>> {
    let v = api
        .call(
            "browse",
            json!({ "browseId": "FEmusic_new_releases_albums" }),
            auth,
        )
        .await?;
    let sections = &v["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]
        ["sectionListRenderer"]["contents"];
    Ok(grid_cards(arr(sections)))
}

fn grid_cards(sections: &[Value]) -> Vec<Card> {
    sections
        .iter()
        .flat_map(|s| arr(&s["gridRenderer"]["items"]))
        .filter_map(|i| two_row(&i["musicTwoRowItemRenderer"]))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Duplicates {
    Ask,
}

fn item_token(items: &[Value]) -> Option<String> {
    items.iter().find_map(|item| {
        item["continuationItemRenderer"]["continuationEndpoint"]["continuationCommand"]["token"]
            .as_str()
            .map(str::to_owned)
    })
}

fn is_year(value: &str) -> bool {
    let value = value
        .strip_suffix('年')
        .or_else(|| value.strip_suffix('년'))
        .unwrap_or(value);
    value.len() == 4
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && value
            .parse::<u16>()
            .is_ok_and(|year| (1000..=9999).contains(&year))
}

#[cfg(test)]
fn move_action(video_id: &str, successor: Option<&str>) -> Value {
    let mut action = json!({
        "action": "ACTION_MOVE_VIDEO_BEFORE",
        "setVideoId": video_id,
    });
    if let Some(successor) = successor {
        action["movedSetVideoIdSuccessor"] = json!(successor);
    }
    action
}

fn continuation(sec: &Value) -> Option<String> {
    sec["continuations"][0]["nextContinuationData"]["continuation"]
        .as_str()
        .map(str::to_owned)
}

fn shelves(contents: &Value) -> Vec<Shelf> {
    arr(contents).iter().filter_map(shelf).collect()
}

fn shelf(s: &Value) -> Option<Shelf> {
    let r = &s["musicCarouselShelfRenderer"];
    if r.is_null() {
        return None;
    }
    let h = &r["header"]["musicCarouselShelfBasicHeaderRenderer"];
    let title = text(&h["title"])?;
    let strapline = text(&h["strapline"]);
    let strap_thumb = thumbs(&h["thumbnail"]["musicThumbnailRenderer"])
        .into_iter()
        .next()
        .map(|t| t.url);
    let own = page_type(&h["thumbnail"]["musicThumbnailRenderer"]["onTap"])
        == Some("MUSIC_PAGE_TYPE_USER_CHANNEL");
    let items: Vec<&Value> = arr(&r["contents"])
        .iter()
        .filter(|i| !is_video(i))
        .collect();
    let kind = if items
        .iter()
        .any(|i| !i["musicResponsiveListItemRenderer"].is_null())
    {
        let tracks: Vec<Track> = items
            .iter()
            .filter_map(|i| list_item(&i["musicResponsiveListItemRenderer"]))
            .collect();
        let rows = r["numItemsPerColumn"]
            .as_str()
            .and_then(|n| n.parse().ok())
            .unwrap_or(4);
        ShelfKind::Songs { tracks, rows }
    } else {
        ShelfKind::Cards(
            items
                .iter()
                .filter_map(|i| two_row(&i["musicTwoRowItemRenderer"]))
                .collect(),
        )
    };
    let empty = match &kind {
        ShelfKind::Cards(c) => c.is_empty(),
        ShelfKind::Songs { tracks, .. } => tracks.is_empty(),
    };
    (!empty).then_some(Shelf {
        title,
        strapline,
        strap_thumb,
        own,
        kind,
    })
}

fn two_row(r: &Value) -> Option<Card> {
    let title = text(&r["title"])?;
    let subtitle = text(&r["subtitle"]).unwrap_or_default();
    let thumbs = thumbs(&r["thumbnailRenderer"]["musicThumbnailRenderer"]);
    let nav = &r["navigationEndpoint"];
    let target = if let Some(video_id) = nav["watchEndpoint"]["videoId"].as_str() {
        Target::Song(Track {
            id: video_id.to_owned(),
            title: title.clone(),
            artists: artist_links(&r["subtitle"]),
            album: None,
            duration: None,
            thumbs: thumbs.clone(),
            track_nr: None,
            plays: None,
            music_video: music_video(&[nav]),
            video: has_video(&[nav]),
            explicit: explicit(&r["subtitleBadges"]),
            stands_for: None,
        })
    } else if let Some(playlist) = nav["watchPlaylistEndpoint"]["playlistId"].as_str() {
        Target::Playlist(playlist.to_owned())
    } else {
        target(nav)?
    };
    let round = matches!(target, Target::Artist(_));
    Some(Card {
        title,
        subtitle,
        thumbs,
        target,
        round,
        links: artist_links(&r["subtitle"]),
    })
}

fn target(nav: &Value) -> Option<Target> {
    let id = nav["browseEndpoint"]["browseId"].as_str()?.to_owned();

    Some(match page_type(nav)? {
        "MUSIC_PAGE_TYPE_ALBUM" | "MUSIC_PAGE_TYPE_AUDIOBOOK" => Target::Album(id),
        "MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL" => Target::Artist(id),

        "MUSIC_PAGE_TYPE_LIBRARY_ARTIST" => {
            Target::Artist(id.strip_prefix("MPLA").unwrap_or(&id).to_owned())
        }
        "MUSIC_PAGE_TYPE_PLAYLIST" => {
            Target::Playlist(id.strip_prefix("VL").unwrap_or(&id).to_owned())
        }

        _ => return None,
    })
}

fn list_card(r: &Value) -> Option<Card> {
    let target = target(&r["navigationEndpoint"])?;
    let col = |i: usize| &r["flexColumns"][i]["musicResponsiveListItemFlexColumnRenderer"]["text"];
    let title = text(col(0))?;
    let detail = col(1);
    let line: String = runs(detail).filter_map(|r| r["text"].as_str()).collect();
    let mut parts: Vec<&str> = line.split(" • ").filter(|p| !p.is_empty()).collect();

    let unlinked_first = runs(detail)
        .next()
        .is_some_and(|r| r["navigationEndpoint"].is_null());
    if matches!(target, Target::Artist(_)) && parts.len() >= 2 && unlinked_first {
        parts.remove(0);
    }
    let subtitle = match &target {
        Target::Playlist(_) => std::iter::once("Playlist")
            .chain(parts.iter().copied().filter(|p| *p != "Playlist"))
            .collect::<Vec<_>>()
            .join(" • "),
        Target::Artist(_) if parts.is_empty() => "Artist".into(),
        _ => parts.join(" • "),
    };
    let round = matches!(target, Target::Artist(_));
    Some(Card {
        title,
        subtitle,
        thumbs: thumbs(&r["thumbnail"]["musicThumbnailRenderer"]),
        target,
        round,
        links: artist_links(detail),
    })
}

fn is_video(item: &Value) -> bool {
    let (two, row) = (
        &item["musicTwoRowItemRenderer"],
        &item["musicResponsiveListItemRenderer"],
    );
    let own = [
        &two["navigationEndpoint"],
        &row["overlay"],
        &row["flexColumns"][0],
        &item["navigationEndpoint"],
    ];
    has_video(&own)
}

fn has_video(parts: &[&Value]) -> bool {
    matches!(
        video_type(parts),
        Some(
            "MUSIC_VIDEO_TYPE_OMV"
                | "MUSIC_VIDEO_TYPE_UGC"
                | "MUSIC_VIDEO_TYPE_OFFICIAL_SOURCE_MUSIC"
        )
    )
}

fn video_type<'a>(parts: &[&'a Value]) -> Option<&'a str> {
    fn find(v: &Value) -> Option<&str> {
        match v {
            Value::Object(m) => m
                .get("musicVideoType")
                .and_then(Value::as_str)
                .or_else(|| m.values().find_map(find)),
            Value::Array(a) => a.iter().find_map(find),
            _ => None,
        }
    }
    parts.iter().find_map(|p| find(p))
}

fn music_video(parts: &[&Value]) -> bool {
    video_type(parts) == Some("MUSIC_VIDEO_TYPE_OMV")
}

fn explicit(badges: &Value) -> bool {
    arr(badges)
        .iter()
        .any(|b| b["musicInlineBadgeRenderer"]["icon"]["iconType"] == "MUSIC_EXPLICIT_BADGE")
}

fn list_item(r: &Value) -> Option<Track> {
    let cols = arr(&r["flexColumns"]);
    let col = |i: usize| {
        cols.get(i)
            .map(|c| &c["musicResponsiveListItemFlexColumnRenderer"]["text"])
    };
    let title = text(col(0)?)?;
    let id = r["playlistItemData"]["videoId"]
        .as_str()
        .or_else(|| {
            runs(col(0)?)
                .find_map(|run| run["navigationEndpoint"]["watchEndpoint"]["videoId"].as_str())
        })?
        .to_owned();

    let mut artists = Vec::new();
    let mut album = None;
    let mut duration = None;
    let mut plays = None;
    let mut in_artists = true;
    let parts = [&r["overlay"], &r["flexColumns"][0]];
    let (music_video, video) = (music_video(&parts), has_video(&parts));
    for c in 1..cols.len() {
        let column = arr(&col(c)?["runs"]);
        for (i, run) in column.iter().enumerate() {
            let name = run["text"].as_str().unwrap_or_default();

            let (kind, id) = (page_type(run), browse_id(run));
            if c == 1 && in_artists {
                match name.trim() {
                    "•" => in_artists = false,
                    _ if joins_names(column, i) => {}
                    "Song" | "Video" if i == 0 => {}
                    n if kind.is_none_or(|k| {
                        k == "MUSIC_PAGE_TYPE_ARTIST" || k == "MUSIC_PAGE_TYPE_USER_CHANNEL"
                    }) && !looks_like_duration(n)
                        && !n.ends_with(" plays") =>
                    {
                        artists.push(Link {
                            name: n.to_owned(),
                            id: id.clone(),
                        })
                    }
                    _ => {}
                }
                if in_artists {
                    continue;
                }
            }
            match kind {
                Some("MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL")
                    if !artists.iter().any(|a| a.name == name) =>
                {
                    artists.push(Link {
                        name: name.to_owned(),
                        id,
                    })
                }
                Some("MUSIC_PAGE_TYPE_ALBUM") => {
                    album = Some(Link {
                        name: name.to_owned(),
                        id,
                    })
                }

                _ if duration.is_none() && looks_like_duration(name) => {
                    duration = parse_duration(name)
                }
                _ if name.ends_with(" plays") => plays = count(name),

                None if plays.is_none() && id.is_none() && (c >= 2 || !video) => {
                    plays = lone_count(name)
                }
                _ => {}
            }
        }
        in_artists = false;
    }

    if let Some(d) = r["fixedColumns"][0]["musicResponsiveListItemFixedColumnRenderer"]["text"]["runs"][0]["text"].as_str().and_then(parse_duration) {
        duration = Some(d);
    }
    let track_nr = text(&r["index"]).and_then(|n| n.parse().ok());
    let stands_for = like_target(&r["menu"]).filter(|v| *v != id);
    Some(Track {
        id,
        title,
        artists,
        album,
        duration,
        thumbs: thumbs(&r["thumbnail"]["musicThumbnailRenderer"]),
        track_nr,
        plays,
        music_video,
        video,
        explicit: explicit(&r["badges"]),
        stands_for,
    })
}

fn like_target(menu: &Value) -> Option<String> {
    fn find(v: &Value) -> Option<&str> {
        match v {
            Value::Object(m) => m
                .get("likeEndpoint")
                .and_then(|e| e["target"]["videoId"].as_str())
                .or_else(|| m.values().find_map(find)),
            Value::Array(a) => a.iter().find_map(find),
            _ => None,
        }
    }
    find(menu).map(str::to_owned)
}

fn panel_item(r: &Value) -> Option<Track> {
    let id = r["videoId"].as_str()?.to_owned();
    let title = text(&r["title"])?;
    let byline = &r["longBylineText"];
    let mut artists = artist_links(byline);
    if artists.is_empty()
        && let Some(name) = runs(byline).next().and_then(|r| r["text"].as_str())
    {
        artists.push(Link {
            name: name.to_owned(),
            id: None,
        });
    }
    let album = runs(byline)
        .find(|run| page_type(run) == Some("MUSIC_PAGE_TYPE_ALBUM"))
        .map(|run| Link {
            name: run["text"].as_str().unwrap_or_default().to_owned(),
            id: browse_id(run),
        });
    Some(Track {
        id,
        title,
        artists,
        album,
        duration: text(&r["lengthText"]).as_deref().and_then(parse_duration),
        thumbs: thumbs(r),
        track_nr: None,
        plays: None,
        music_video: music_video(&[&r["navigationEndpoint"]]),
        video: has_video(&[&r["navigationEndpoint"]]),
        explicit: explicit(&r["badges"]),
        stands_for: None,
    })
}

fn panel_page(panel: &Value) -> (Vec<(Track, Option<String>)>, Option<String>) {
    let items = arr(&panel["contents"]);
    let tracks = items
        .iter()
        .filter_map(|item| {
            let renderer = &item["playlistPanelVideoRenderer"];
            let track = panel_item(renderer)?;
            let set_video_id = renderer["playlistSetVideoId"]
                .as_str()
                .or_else(|| {
                    renderer["navigationEndpoint"]["watchEndpoint"]["playlistSetVideoId"].as_str()
                })
                .map(str::to_owned);
            Some((track, set_video_id))
        })
        .collect();
    (tracks, item_token(items).or_else(|| continuation(panel)))
}

pub async fn radio(
    api: &Api,
    video_id: &str,
    auth: bool,
    limit: usize,
) -> anyhow::Result<Vec<Track>> {
    let body = json!({
        "playlistId": format!("RDAMVM{video_id}"),
        "params": "wAEB8gECeAE%3D",
        "enablePersistentPlaylistPanel": true,
        "isAudioOnly": true,
        "tunerSettingValue": "AUTOMIX_SETTING_NORMAL",
    });
    let v = api.call("next", body, auth).await?;
    let panel = &v["contents"]["singleColumnMusicWatchNextResultsRenderer"]["tabbedRenderer"]["watchNextTabbedResultsRenderer"]
        ["tabs"][0]["tabRenderer"]["content"]["musicQueueRenderer"]["content"]["playlistPanelRenderer"];
    let (mut items, mut token) = radio_page(panel);
    while radio_songs(&items).count() < limit {
        let Some(t) = token.take() else { break };
        let body = json!({
            "continuation": t,
            "enablePersistentPlaylistPanel": true,
            "isAudioOnly": true,
        });
        let v = api.call("next", body, auth).await?;
        let (more, next) = radio_page(&v["continuationContents"]["playlistPanelContinuation"]);
        if more.is_empty() {
            break;
        }
        items.extend(more);
        token = next;
    }
    Ok(radio_songs(&items).cloned().collect())
}

fn radio_page(panel: &Value) -> (Vec<Track>, Option<String>) {
    let tracks = arr(&panel["contents"])
        .iter()
        .filter_map(|item| {
            let wrapped =
                &item["playlistPanelVideoWrapperRenderer"]["primaryRenderer"]["playlistPanelVideoRenderer"];
            let renderer = if wrapped.is_null() {
                &item["playlistPanelVideoRenderer"]
            } else {
                wrapped
            };
            panel_item(renderer)
        })
        .collect();
    let token = panel["continuations"][0]["nextRadioContinuationData"]["continuation"]
        .as_str()
        .map(str::to_owned);
    (tracks, token)
}

fn radio_songs(items: &[Track]) -> impl Iterator<Item = &Track> {
    let songs = items.iter().any(|t| !t.video);
    items.iter().filter(move |t| !songs || !t.video)
}

fn artist_links(v: &Value) -> Vec<Link> {
    runs(v)
        .filter(|run| {
            matches!(
                page_type(run),
                Some("MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL")
            )
        })
        .map(|run| Link {
            name: run["text"].as_str().unwrap_or_default().to_owned(),
            id: browse_id(run),
        })
        .collect()
}

fn links(v: &Value) -> Vec<Link> {
    let all = arr(&v["runs"]);
    (0..all.len())
        .filter(|&i| !joins_names(all, i))
        .filter_map(|i| {
            Some(Link {
                name: all[i]["text"].as_str()?.trim().to_owned(),
                id: browse_id(&all[i]),
            })
        })
        .collect()
}

fn joins_names(all: &[Value], i: usize) -> bool {
    let linked = |j: usize| {
        all.get(j)
            .is_some_and(|r| !r["navigationEndpoint"].is_null())
    };
    let text = all[i]["text"].as_str().unwrap_or_default();
    !linked(i)
        && (!text.chars().any(char::is_alphanumeric) || i > 0 && linked(i - 1) && linked(i + 1))
}

fn looks_like_duration(s: &str) -> bool {
    s.contains(':')
        && s.split(':')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

fn parse_duration(s: &str) -> Option<u32> {
    s.split(':').try_fold(0u32, |acc, p| {
        Some(acc * 60 + p.trim().parse::<u32>().ok()?)
    })
}

fn count(s: &str) -> Option<u64> {
    count_and_rest(s).map(|(n, _)| n)
}

fn lone_count(s: &str) -> Option<u64> {
    count_and_rest(s)
        .filter(|(_, rest)| !rest.contains(|c: char| c.is_ascii_digit()))
        .map(|(n, _)| n)
}

fn count_and_rest(s: &str) -> Option<(u64, &str)> {
    let s = &s[s.find(|c: char| c.is_ascii_digit())?..];
    let b = s.as_bytes();
    let (mut num, mut fraction, mut i) = (String::new(), false, 0);
    while let Some(&c) = b.get(i) {
        let digits_after = b[i + 1..].iter().take_while(|d| d.is_ascii_digit()).count();
        match c {
            b'0'..=b'9' => num.push(c as char),
            b',' | b'.' if !fraction && digits_after == 3 => {}
            b',' | b'.' if !fraction && digits_after > 0 => {
                fraction = true;
                num.push('.');
            }
            _ => break,
        }
        i += 1;
    }
    let unit = s[i..].trim_start_matches([' ', '\u{a0}', '\u{202f}']);
    let mut words = unit
        .split(|c: char| c.is_whitespace() || c == '.')
        .filter(|w| !w.is_empty());
    let word = words.next().unwrap_or_default();
    let mult = match unit.chars().next() {
        Some('万' | '萬' | '만') => 1e4,
        Some('億' | '亿' | '억') => 1e8,
        _ => match word {
            "mil" if words.next() == Some("M") => 1e9,

            "M" if matches!(
                words.next(),
                Some("pemutaran" | "ditonton" | "kali" | "x" | "pendengar" | "subscriber")
            ) =>
            {
                1e9
            }
            "K" | "k" | "Tsd" | "mil" | "mila" | "tys" | "тыс" | "rb" | "Rb" => 1e3,
            "M" | "Mio" | "mi" | "Mln" | "mln" | "млн" | "jt" | "Jt" => 1e6,
            "B" | "Mrd" | "Md" | "bi" | "Mld" | "mld" | "млрд" | "mlr" | "Mlr" => 1e9,
            _ if fraction => return None,
            _ => 1.0,
        },
    };
    Some(((num.parse::<f64>().ok()? * mult).round() as u64, &s[i..]))
}

fn arr(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn runs(v: &Value) -> impl Iterator<Item = &Value> {
    arr(&v["runs"]).iter()
}

fn text(v: &Value) -> Option<String> {
    let s: String = runs(v).filter_map(|r| r["text"].as_str()).collect();
    (!s.is_empty()).then_some(s)
}

fn thumbs(r: &Value) -> Vec<Thumb> {
    arr(&r["thumbnail"]["thumbnails"])
        .iter()
        .filter_map(|t| {
            Some(Thumb {
                url: t["url"].as_str()?.to_owned(),
                width: t["width"].as_u64().unwrap_or(0) as u32,
                height: t["height"].as_u64().unwrap_or(0) as u32,
            })
        })
        .collect()
}

fn page_type(v: &Value) -> Option<&str> {
    let nav = if v["navigationEndpoint"].is_null() {
        v
    } else {
        &v["navigationEndpoint"]
    };
    nav["browseEndpoint"]["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]["pageType"].as_str()
}

fn browse_id(run: &Value) -> Option<String> {
    run["navigationEndpoint"]["browseEndpoint"]["browseId"]
        .as_str()
        .map(str::to_owned)
}

#[cfg(test)]
fn sure_video(song: &Track, hits: Vec<Track>) -> Option<Track> {
    hits.into_iter()
        .take(5)
        .find(|h| h.music_video && same_song(h, song))
}

#[cfg(test)]
pub async fn searched_video(api: &Api, song: &Track) -> anyhow::Result<Option<Track>> {
    let Some(artist) = song
        .artists
        .first()
        .filter(|_| song.duration.is_some() && !song.has_video())
    else {
        return Ok(None);
    };
    let hits = search_videos(api, &format!("{} {}", song.title, artist.name), false).await?;
    Ok(sure_video(song, hits))
}

#[cfg(test)]
pub async fn search_videos(api: &Api, query: &str, auth: bool) -> anyhow::Result<Vec<Track>> {
    Ok(search_videos_page(api, query, auth).await?.tracks)
}

#[cfg(test)]
pub async fn search_videos_page(api: &Api, query: &str, auth: bool) -> anyhow::Result<SearchPage> {
    Ok(track_page(
        &api.call(
            "search",
            json!({ "query": query, "params": Filter::Videos.params() }),
            auth,
        )
        .await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_playlist_sorts_come_from_the_menu() {
        let item = |title: &str, on: bool, action: Value| json!({"title": title, "selected": on, "serviceEndpoint": {"playlistEditEndpoint": {"playlistId": "PL1", "actions": [action]}}});
        let shelf = json!({"header": {"musicSideAlignedItemRenderer": {"startItems": [{"sortFilterSubMenuRenderer": {"subMenuItems": [
            item("Manual ordering", false, json!({"action": "ACTION_SET_PLAYLIST_VIDEO_ORDER", "playlistVideoOrder": 0})),
            item("Newest first", true, json!({"action": "ACTION_SET_PLAYLIST_VIDEO_ORDER", "playlistVideoOrder": 1})),
            item("Title", false, json!({"action": "ACTION_SET_PLAYLIST_DYNAMIC_SORT_PREFERENCE", "playlistDynamicSortPreference": 1})),
        ]}}]}}});
        let s = sorts(&shelf);
        let got: Vec<(&str, bool, bool)> = s
            .iter()
            .map(|s| (s.name.as_str(), s.on, s.manual))
            .collect();
        assert_eq!(
            got,
            [
                ("Manual ordering", false, true),
                ("Newest first", true, false),
                ("Title", false, false)
            ]
        );
        assert_eq!(s[1].actions[0]["playlistVideoOrder"], 1);

        let liked = json!({"header": {"musicSideAlignedItemRenderer": {"startItems": [{"sortFilterSubMenuRenderer": {"subMenuItems": [{"title": "Newest first", "selected": true}]}}]}}});
        assert!(sorts(&liked).is_empty());
    }

    #[test]
    fn moods_and_genres_are_read_with_their_categories() {
        let button = |name: &str, params: &str| {
            json!({"musicNavigationButtonRenderer": {"buttonText": {"runs": [{"text": name}]}, "solid": {"leftStripeColor": 4288988671u64},
            "clickCommand": {"browseEndpoint": {"browseId": "FEmusic_moods_and_genres_category", "params": params}}}})
        };
        let grid = |title: &str, items: Vec<Value>| json!({"gridRenderer": {"header": {"gridHeaderRenderer": {"title": {"runs": [{"text": title}]}}}, "items": items}});
        let v = json!({"contents": {"singleColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [
            grid("Moods & moments", vec![button("Chill", "p1"), button("Focus", "p2")]),
            grid("Genres", vec![button("Rock", "p3")]),
            grid("Empty", vec![]),
        ]}}}}]}}});
        let groups = super::parse_moods(&v);
        assert_eq!(
            groups.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(),
            ["Moods & moments", "Genres"]
        );
        assert_eq!(
            (
                groups[0].moods[1].title.as_str(),
                groups[0].moods[1].params.as_str(),
                groups[0].moods[1].color
            ),
            ("Focus", "p2", 0xFFA4_C5FF)
        );
        let page = json!({"header": {"musicHeaderRenderer": {"title": {"runs": [{"text": "Chill"}]}}},
        "contents": {"singleColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [
            {"musicCarouselShelfRenderer": {"header": {"musicCarouselShelfBasicHeaderRenderer": {"title": {"runs": [{"text": "Coffee shop blends"}]}}},
                "contents": [{"musicTwoRowItemRenderer": {"title": {"runs": [{"text": "Mellow"}]}, "navigationEndpoint": {"browseEndpoint": {"browseId": "VLRDCLAK5uy_x", "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_PLAYLIST"}}}}}}]}}
        ]}}}}]}}});
        let m = super::parse_mood(&page, "p1");
        assert_eq!(
            (
                m.title.as_str(),
                m.shelves.len(),
                m.shelves[0].title.as_str()
            ),
            ("Chill", 1, "Coffee shop blends")
        );
    }

    #[test]
    fn past_searches_come_with_their_remove_token() {
        let v = json!({"contents": [
            {"searchSuggestionsSectionRenderer": {"contents": [
                {"historySuggestionRenderer": {"suggestion": {"runs": [{"text": "lo", "bold": true}, {"text": "fi beats"}]},
                    "serviceEndpoint": {"feedbackEndpoint": {"feedbackToken": "tok"}},
                    "navigationEndpoint": {"searchEndpoint": {"query": "lofi beats"}}}},
                {"searchSuggestionRenderer": {"suggestion": {"runs": [{"text": "lo"}, {"text": "ve songs"}]}}}
            ]}},
            {"searchSuggestionsSectionRenderer": {"contents": [{"musicResponsiveListItemRenderer": {}}]}}
        ]});
        assert_eq!(
            parse_suggestions(&v),
            [Suggestion {
                text: "love songs".into()
            }]
        );
    }

    #[test]
    fn suggestions_offer_the_songs_artists_and_albums_they_mean() {
        let browse = |id: &str, kind: &str| json!({"browseEndpoint": {"browseId": id, "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": kind}}}});
        let col = |runs: Value| json!({"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": runs}}});
        let thumb = json!({"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [{"url": "https://lh3.googleusercontent.com/qLhu6P", "width": 60, "height": 60}]}}});
        let daft = browse("UCRr1xG_2WIDs18a6cIiCxeA", "MUSIC_PAGE_TYPE_ARTIST");
        let artist = json!({"musicResponsiveListItemRenderer": {"thumbnail": thumb, "navigationEndpoint": daft,
            "flexColumns": [col(json!([{"text": "Daft Punk"}])), col(json!([{"text": "65.2M monthly audience"}]))]}});
        let song = |kind: &str, id: &str, title: &str, count: &str| {
            let watch = json!({"watchEndpoint": {"videoId": id, "watchEndpointMusicSupportedConfigs": {"watchEndpointMusicConfig": {"musicVideoType": "MUSIC_VIDEO_TYPE_ATV"}}}});
            json!({"musicResponsiveListItemRenderer": {"thumbnail": thumb, "navigationEndpoint": watch, "playlistItemData": {"videoId": id},
                "flexColumns": [col(json!([{"text": title, "navigationEndpoint": watch}])),
                    col(json!([{"text": kind}, {"text": " • "}, {"text": "Daft Punk", "navigationEndpoint": daft}, {"text": " • "}, {"text": count}]))]}})
        };
        let album = json!({"musicResponsiveListItemRenderer": {"thumbnail": thumb, "navigationEndpoint": browse("MPREb_ram", "MUSIC_PAGE_TYPE_ALBUM"),
            "flexColumns": [col(json!([{"text": "Random Access Memories"}])),
                col(json!([{"text": "Album"}, {"text": " • "}, {"text": "Daft Punk", "navigationEndpoint": daft}, {"text": " • "}, {"text": "2013"}]))]}});
        let answer = |rows: Vec<Value>| {
            json!({"contents": [
                {"searchSuggestionsSectionRenderer": {"contents": [{"searchSuggestionRenderer": {"suggestion": {"runs": [{"text": "daft punk"}]}}}]}},
                {"searchSuggestionsSectionRenderer": {"contents": rows}}
            ]})
        };
        let hits = parse_suggested_hits(&answer(vec![
            artist,
            song(
                "Song",
                "JhulBGMA7G4",
                "Harder, Better, Faster, Stronger",
                "401M plays",
            ),
            album,
        ]));
        let shown: Vec<_> = hits
            .iter()
            .map(|c| (c.title.as_str(), c.subtitle.as_str(), c.round))
            .collect();
        assert_eq!(
            shown,
            [
                ("Daft Punk", "65.2M monthly audience", true),
                (
                    "Harder, Better, Faster, Stronger",
                    "Song • Daft Punk • 401M plays",
                    false
                ),
                ("Random Access Memories", "Album • Daft Punk • 2013", false)
            ]
        );
        assert!(matches!(&hits[0].target, Target::Artist(id) if id == "UCRr1xG_2WIDs18a6cIiCxeA"));
        assert!(matches!(&hits[2].target, Target::Album(id) if id == "MPREb_ram"));
        let Target::Song(t) = &hits[1].target else {
            panic!("a song plays")
        };
        assert_eq!(
            (t.id.as_str(), t.artist_line().as_str()),
            ("JhulBGMA7G4", "Daft Punk")
        );
        assert!(!hits[0].thumbs.is_empty() && !t.thumbs.is_empty());

        let hits = parse_suggested_hits(&answer(vec![song(
            "Canción",
            "wU26xVT_vBU",
            "One More Time",
            "860 M de reproducciones",
        )]));
        let Target::Song(t) = &hits[0].target else {
            panic!("a song plays")
        };
        assert_eq!(
            t.artists
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>(),
            ["Daft Punk"]
        );

        assert!(
            parse_suggested_hits(
                &json!({"contents": [{"searchSuggestionsSectionRenderer": {"contents": []}}]})
            )
            .is_empty()
        );
    }

    const SEARCH_ROW: &str = r#"{"musicResponsiveListItemRenderer":{"thumbnail":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[{"url":"https://yt3.googleusercontent.com/JzRduI","width":60,"height":60}]}}},"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Blinding Lights","navigationEndpoint":{"watchEndpoint":{"videoId":"_l3v7ZyJZUI"}}}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Emily Dawn","navigationEndpoint":{"browseEndpoint":{"browseId":"UCpTBon3nXs5Y4OuFVr2q6Ug","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}},{"text":", "},{"text":"Vive","navigationEndpoint":{"browseEndpoint":{"browseId":"UCZOyQvwe70uoAMFSoUyWJWw","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}},{"text":" & "},{"text":"Sandy Beach","navigationEndpoint":{"browseEndpoint":{"browseId":"UCgWx_rcbegYfQuvrkwqKdEw","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}},{"text":" • "},{"text":"Blinding Lights","navigationEndpoint":{"browseEndpoint":{"browseId":"MPREb_91LK9pVGLhy","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ALBUM"}}}}},{"text":" • "},{"text":"2:52"}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"2.8K plays"}]}}}],"playlistItemData":{"videoId":"_l3v7ZyJZUI"}}}"#;
    const PLAYLIST_ROW: &str = r#"{"musicResponsiveListItemRenderer":{"thumbnail":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[{"url":"https://yt3.googleusercontent.com/Xl4q7A","width":60,"height":60}]}}},"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Universe...","navigationEndpoint":{"watchEndpoint":{"videoId":"F9apex1lPEw","playlistId":"RDCLAK5uy_mPolD_J22gS1SKxufARWcTZd1UrAH_0ZI"}}}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"R3HAB","navigationEndpoint":{"browseEndpoint":{"browseId":"UCjpBcfMn2g8afa3XIZmS3mw","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}},{"text":" & "},{"text":"Jason Stephenson"}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"259K plays"}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Dream inside a dream…","navigationEndpoint":{"browseEndpoint":{"browseId":"MPREb_t6uDCi8Ljsr","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ALBUM"}}}}}]}}}],"fixedColumns":[{"musicResponsiveListItemFixedColumnRenderer":{"text":{"runs":[{"text":"1:52"}]}}}],"playlistItemData":{"videoId":"F9apex1lPEw"}}}"#;
    const ALBUM_ROW: &str = r#"{"musicResponsiveListItemRenderer":{"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Alone Again","navigationEndpoint":{"watchEndpoint":{"videoId":"JH398xAYpZA","playlistId":"OLAK5uy_l4UqNJCpAF3kNaV37LHdRc_A07MmVdiSU"}}}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"54M plays"}]}}}],"fixedColumns":[{"musicResponsiveListItemFixedColumnRenderer":{"text":{"runs":[{"text":"4:11"}]}}}],"playlistItemData":{"videoId":"JH398xAYpZA"},"index":{"runs":[{"text":"1"}]}}}"#;
    const QUICK_PICK: &str = r#"{"musicResponsiveListItemRenderer":{"thumbnail":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[{"url":"https://yt3.googleusercontent.com/r6AM19","width":60,"height":60}]}}},"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"地味な色 - Sober Color","navigationEndpoint":{"watchEndpoint":{"videoId":"ccOWvt_7Xig","playlistId":"RDAMVMccOWvt_7Xig"}}}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"mei ehara","navigationEndpoint":{"browseEndpoint":{"browseId":"UC6E1po8d95GkLmZD2azY9Ig","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}},{"text":" • "},{"text":"37K plays"}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Sway","navigationEndpoint":{"browseEndpoint":{"browseId":"MPREb_ZVsoTQ0vbS4","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ALBUM"}}}}}]}}}],"playlistItemData":{"videoId":"ccOWvt_7Xig"}}}"#;
    const PANEL_ITEM: &str = r#"{"playlistPanelVideoRenderer":{"title":{"runs":[{"text":"Resonance"}]},"longBylineText":{"runs":[{"text":"Home","navigationEndpoint":{"browseEndpoint":{"browseId":"UCfWnoT0YX8RfjFaXmg2Eq5g","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}},{"text":" • "},{"text":"Odyssey","navigationEndpoint":{"browseEndpoint":{"browseId":"MPREb_83fMW9gQPxu","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ALBUM"}}}}},{"text":" • "},{"text":"2014"}]},"thumbnail":{"thumbnails":[{"url":"https://yt3.googleusercontent.com/S6e6T4","width":60,"height":60}]},"lengthText":{"runs":[{"text":"3:33"}]},"navigationEndpoint":{"watchEndpoint":{"videoId":"aBhrEv5Z7uc","playlistId":"RDAMVMJ7p4bzqLvCw","index":3}},"videoId":"aBhrEv5Z7uc"}}"#;
    const ARTIST_ROW: &str = r#"{"musicResponsiveListItemRenderer":{"thumbnail":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[{"url":"https://lh3.googleusercontent.com/U-SAmN","width":60,"height":60}]}}},"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"The Weeknd"}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Artist"},{"text":" • "},{"text":"239M monthly audience"}]}}}],"navigationEndpoint":{"browseEndpoint":{"browseId":"UClYV6hHlupm_S_ObS1W-DYw","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}}}"#;

    fn row(s: &str) -> Value {
        serde_json::from_str::<Value>(s).unwrap()["musicResponsiveListItemRenderer"].clone()
    }

    fn names(t: &Track) -> Vec<&str> {
        t.artists.iter().map(|a| a.name.as_str()).collect()
    }

    #[test]
    fn search_row_has_artists_album_length_and_plays() {
        let t = list_item(&row(SEARCH_ROW)).unwrap();
        assert_eq!(names(&t), ["Emily Dawn", "Vive", "Sandy Beach"]);
        assert!(t.artists.iter().all(|a| a.id.is_some()));
        assert_eq!(
            t.album.as_ref().map(|a| a.name.as_str()),
            Some("Blinding Lights")
        );
        assert_eq!(t.duration, Some(172));
        assert_eq!(t.plays, Some(2_800));
    }

    #[test]
    fn search_pages_carry_their_rows_and_the_next_token() {
        let item = || json!({"musicResponsiveListItemRenderer": row(SEARCH_ROW)});

        let first = json!({"contents": {"tabbedSearchResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [{"musicShelfRenderer": {
            "contents": [item(), item()],
            "continuations": [{"nextContinuationData": {"continuation": "P2"}}],
        }}]}}}}]}}});
        let page = track_page(&first);
        assert_eq!(page.tracks.len(), 2);
        assert_eq!(page.continuation.as_deref(), Some("P2"));

        let more = json!({"continuationContents": {"musicShelfContinuation": {
            "contents": [item()],
            "continuations": [{"nextContinuationData": {"continuation": "P3"}}],
        }}});
        let page = track_page(&more);
        assert_eq!(page.tracks.len(), 1);
        assert_eq!(page.continuation.as_deref(), Some("P3"));

        let appended = json!({"onResponseReceivedActions": [{"appendContinuationItemsAction": {"continuationItems": [
            item(),
            {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "P4"}}}},
        ]}}]});
        let page = track_page(&appended);
        assert_eq!(page.tracks.len(), 1);
        assert_eq!(page.continuation.as_deref(), Some("P4"));

        let last =
            json!({"continuationContents": {"musicShelfContinuation": {"contents": [item()]}}});
        let page = track_page(&last);
        assert_eq!(page.tracks.len(), 1);
        assert_eq!(page.continuation, None);
    }

    #[test]
    fn playlist_row_keeps_unlinked_artists() {
        let t = list_item(&row(PLAYLIST_ROW)).unwrap();
        assert_eq!(names(&t), ["R3HAB", "Jason Stephenson"]);
        assert_eq!(t.artists[0].id.as_deref(), Some("UCjpBcfMn2g8afa3XIZmS3mw"));
        assert_eq!(t.artists[1].id, None);
        assert_eq!(
            t.album.as_ref().and_then(|a| a.id.as_deref()),
            Some("MPREb_t6uDCi8Ljsr")
        );
        assert_eq!((t.duration, t.plays), (Some(112), Some(259_000)));
    }

    #[test]
    fn album_row_has_number_and_no_artists() {
        let t = list_item(&row(ALBUM_ROW)).unwrap();
        assert_eq!(
            (t.title.as_str(), t.track_nr, t.duration),
            ("Alone Again", Some(1), Some(251))
        );
        assert!(t.artists.is_empty());
    }

    fn liked_row(id: &str, liked: &str) -> Value {
        let watch = json!({"watchEndpoint": {"videoId": id, "watchEndpointMusicSupportedConfigs": {"watchEndpointMusicConfig": {"musicVideoType": "MUSIC_VIDEO_TYPE_ATV"}}}});
        let unlike = json!({"menuServiceItemRenderer": {"text": {"runs": [{"text": "Remove from playlist"}]}, "serviceEndpoint": {"likeEndpoint": {"status": "INDIFFERENT", "target": {"videoId": liked}}}}});
        json!({
            "playlistItemData": {"videoId": id, "playlistSetVideoId": "56B44F6D10557CC6"},
            "flexColumns": [
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Теплая ночь", "navigationEndpoint": watch}]}}},
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Гиксекот"}]}}}
            ],
            "overlay": {"musicItemThumbnailOverlayRenderer": {"content": {"musicPlayButtonRenderer": {"playNavigationEndpoint": watch}}}},
            "menu": {"menuRenderer": {"items": [unlike]}}
        })
    }

    #[test]
    fn a_liked_video_listed_as_its_song_knows_its_video() {
        let t = list_item(&liked_row("R5Wv-eZD1l8", "u6Pr452s_2s")).unwrap();
        assert_eq!(
            (t.id.as_str(), t.stands_for.as_deref()),
            ("R5Wv-eZD1l8", Some("u6Pr452s_2s"))
        );

        assert!(!t.has_video());
    }

    #[test]
    fn a_liked_song_stands_for_nothing_else() {
        assert_eq!(
            list_item(&liked_row("R5Wv-eZD1l8", "R5Wv-eZD1l8"))
                .unwrap()
                .stands_for,
            None
        );
    }

    #[test]
    fn quick_pick_artist_is_not_its_play_count() {
        let t = list_item(&row(QUICK_PICK)).unwrap();
        assert_eq!(names(&t), ["mei ehara"]);
        assert_eq!(t.plays, Some(37_000));
        assert_eq!(t.album.as_ref().map(|a| a.name.as_str()), Some("Sway"));
    }

    #[test]
    fn panel_item_parses_a_track() {
        let v: Value = serde_json::from_str(PANEL_ITEM).unwrap();
        let t = panel_item(&v["playlistPanelVideoRenderer"]).unwrap();
        assert!(!t.id.is_empty() && !t.title.is_empty());
        assert!(!t.artists.is_empty() && t.album.is_some() && t.duration.is_some());
    }

    #[test]
    fn artist_search_row_becomes_a_round_card() {
        let c = list_card(&row(ARTIST_ROW)).unwrap();
        assert_eq!(c.target, Target::Artist("UClYV6hHlupm_S_ObS1W-DYw".into()));
        assert_eq!(
            (c.title.as_str(), c.subtitle.as_str(), c.round),
            ("The Weeknd", "239M monthly audience", true)
        );
    }

    #[test]
    fn album_header() {
        let v = json!({"contents": {"twoColumnBrowseResultsRenderer": {
            "tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [{"musicResponsiveHeaderRenderer": {
                "title": {"runs": [{"text": "After Hours"}]},
                "subtitle": {"runs": [{"text": "Album"}, {"text": " • "}, {"text": "2020"}]},
                "straplineTextOne": {"runs": [{"text": "The Weeknd", "navigationEndpoint": {"browseEndpoint": {"browseId": "UCw"}}}]},
                "buttons": [{"musicPlayButtonRenderer": {"playNavigationEndpoint": {"watchPlaylistEndpoint": {"playlistId": "OLAK5uy_x"}}}}]
            }}]}}}}],
            "secondaryContents": {"sectionListRenderer": {"contents": [{"musicShelfRenderer": {"contents": [serde_json::from_str::<Value>(ALBUM_ROW).unwrap()]}}]}}
        }}});
        let (a, videos) = parse_album(&v, "MPREb_x").unwrap();
        assert!(videos.is_empty());
        assert_eq!(a.subtitle, "Album • The Weeknd • 2020");
        assert_eq!(a.save_id.as_deref(), Some("OLAK5uy_x"));
        let t = &a.tracks[0];
        assert_eq!(t.artists[0].name, "The Weeknd");
        assert_eq!(
            t.album.as_ref().and_then(|l| l.id.as_deref()),
            Some("MPREb_x")
        );
    }

    fn album_row(id: &str, title: &str, kind: &str) -> Value {
        let watch = json!({"watchEndpoint": {"videoId": id, "watchEndpointMusicSupportedConfigs": {"watchEndpointMusicConfig": {"musicVideoType": kind}}}});
        json!({"musicResponsiveListItemRenderer": {
            "flexColumns": [{"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": title, "navigationEndpoint": watch}]}}}],
            "playlistItemData": {"videoId": id},
        }})
    }

    fn album_page(rows: &[(&str, &str, &str)]) -> Value {
        let rows: Vec<Value> = rows
            .iter()
            .map(|(id, title, kind)| album_row(id, title, kind))
            .collect();
        json!({"contents": {"twoColumnBrowseResultsRenderer": {
            "tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [{"musicResponsiveHeaderRenderer": {
                "title": {"runs": [{"text": "Whenever You Need Somebody"}]},
                "buttons": [{"musicPlayButtonRenderer": {"playNavigationEndpoint": {"watchPlaylistEndpoint": {"playlistId": "OLAK5uy_x"}}}}]
            }}]}}}}],
            "secondaryContents": {"sectionListRenderer": {"contents": [{"musicShelfRenderer": {"contents": rows}}]}}
        }}})
    }

    fn vr_album(title: &str, songs: &[(&str, &str, &str)]) -> Value {
        let contents: Vec<Value> = songs
            .iter()
            .map(|(id, t, len)| json!({"playlistPanelVideoRenderer": {"videoId": id, "title": {"runs": [{"text": t}]}, "lengthText": {"runs": [{"text": len}]}}}))
            .collect();
        json!({"contents": {"singleColumnWatchNextResults": {"playlist": {"playlist": {"title": title, "contents": contents}}}}})
    }

    const RICK_ROWS: [(&str, &str, &str); 3] = [
        (
            "dQw4w9WgXcQ",
            "Never Gonna Give You Up",
            "MUSIC_VIDEO_TYPE_OMV",
        ),
        (
            "BeyEGebJ1l4",
            "Whenever You Need Somebody",
            "MUSIC_VIDEO_TYPE_OMV",
        ),
        ("d0t04zd918U", "The Love Has Gone", "MUSIC_VIDEO_TYPE_ATV"),
    ];
    const RICK_SONGS: [(&str, &str, &str); 3] = [
        ("lYBUbBu4W08", "Never Gonna Give You Up", "3:34"),
        ("raBobo3GZYA", "Whenever You Need Somebody", "3:54"),
        ("d0t04zd918U", "The Love Has Gone", "4:21"),
    ];

    fn swapped(rows: &[(&str, &str, &str)], vr: &Value) -> Vec<String> {
        let (mut a, videos) = parse_album(&album_page(rows), "MPREb_x").unwrap();
        if let Some(songs) = album_songs(vr).filter(|s| s.len() == a.tracks.len()) {
            swap_songs(&mut a, &videos, &songs, None);
        }
        a.tracks.into_iter().map(|t| t.id).collect()
    }

    #[test]
    fn album_music_videos_become_the_albums_songs() {
        let (mut a, videos) = parse_album(&album_page(&RICK_ROWS), "MPREb_x").unwrap();
        assert_eq!(videos, [0, 1]);
        let songs =
            album_songs(&vr_album("Album - Whenever You Need Somebody", &RICK_SONGS)).unwrap();
        assert_eq!(swap_songs(&mut a, &videos, &songs, None), 2);
        assert_eq!(
            a.tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["lYBUbBu4W08", "raBobo3GZYA", "d0t04zd918U"]
        );

        assert_eq!(
            (a.tracks[1].title.as_str(), a.tracks[1].duration),
            ("Whenever You Need Somebody", Some(234))
        );
    }

    #[test]
    fn album_in_another_language_is_matched_by_its_english_titles() {
        let rows = [
            (
                "34Na4j8AVgA",
                "スターボーイ（feat. ダフト・パンク）",
                "MUSIC_VIDEO_TYPE_OMV",
            ),
            (
                "diW6jXhLE0E",
                "パーティー・モンスター",
                "MUSIC_VIDEO_TYPE_OMV",
            ),
        ];
        let songs = album_songs(&vr_album(
            "Album - Starboy",
            &[
                ("aaaaaaaaaaa", "Starboy", "3:50"),
                ("bbbbbbbbbbb", "Party Monster", "4:09"),
            ],
        ))
        .unwrap();
        let (mut a, videos) = parse_album(&album_page(&rows), "MPREb_x").unwrap();
        assert_eq!(swap_songs(&mut a, &videos, &songs, None), 0);
        let english = [
            "Starboy (feat. Daft Punk)".to_owned(),
            "Party Monster".to_owned(),
        ];
        assert_eq!(swap_songs(&mut a, &videos, &songs, Some(&english)), 2);

        assert_eq!(
            (a.tracks[0].id.as_str(), a.tracks[0].title.as_str()),
            ("aaaaaaaaaaa", "スターボーイ（feat. ダフト・パンク）")
        );
    }

    #[test]
    fn album_songs_change_nothing_unless_they_line_up() {
        let vr = vr_album("Album - Whenever You Need Somebody", &RICK_SONGS);
        let listed = ["dQw4w9WgXcQ", "BeyEGebJ1l4", "d0t04zd918U"];

        assert_eq!(swapped(&RICK_ROWS[..2], &vr), listed[..2]);

        let mut renamed = RICK_ROWS;
        renamed[1].1 = "Whenever You Need Somebody (Radio Edit)";
        assert_eq!(
            swapped(&renamed, &vr),
            ["lYBUbBu4W08", "BeyEGebJ1l4", "d0t04zd918U"]
        );

        let mut other = RICK_SONGS;
        other[2].0 = "elsewhere";
        assert_eq!(
            swapped(
                &RICK_ROWS,
                &vr_album("Album - Whenever You Need Somebody", &other)
            )[2],
            "d0t04zd918U"
        );

        let top = vr_album("Song - Rick Astley", &RICK_SONGS);
        assert_eq!(album_songs(&top), None);
        assert_eq!(swapped(&RICK_ROWS, &top), listed);

        let mut broken = vr.clone();
        broken["contents"]["singleColumnWatchNextResults"]["playlist"]["playlist"]["contents"][1] =
            json!({"automixPreviewVideoRenderer": {}});
        assert_eq!(album_songs(&broken), None);
    }

    #[test]
    fn titles_match_but_for_case_and_punctuation() {
        assert!(same_title(
            "The Less I Know The Better",
            "The Less I Know the Better"
        ));
        assert!(same_title("Don't Say Goodbye", "dont say goodbye"));
        assert!(same_title("Für Elise", "für  elise"));
        assert!(same_title("Levitating (feat. DaBaby)", "Levitating"));
        assert!(same_title("Stan [Featuring Dido]", "stan"));
        assert!(same_title("LOYALTY. (ft. Rihanna)", "LOYALTY."));
        assert!(!same_title("Levitating (Remix)", "Levitating"));
        assert!(!same_title("Mitwa", "Tere Mere Honthon Pe - Mitwa"));
        assert!(!same_title("", ""));
    }

    #[test]
    fn a_guest_credited_in_another_language_is_harmless() {
        assert!(qualifiers_agree("Wake Me Up (avec Justice)", "Wake Me Up"));
        assert!(qualifiers_agree(
            "Tití Me Preguntó (con Bad Bunny)",
            "Tití Me Preguntó"
        ));
        assert!(!qualifiers_agree("Wake Me Up (Remix)", "Wake Me Up"));
        assert!(
            !qualifiers_agree("Song (Part 2)", "Song")
                && !qualifiers_agree("Song (Part 1)", "Song (Part 2)")
        );
    }

    #[tokio::test]
    #[ignore]
    async fn song_plays_live() {
        let api = crate::ytmapi::Api::new(&std::env::temp_dir().join("Joker Tool-song-plays-test"));
        let artist = |name: &str| {
            vec![Link {
                name: name.into(),
                id: None,
            }]
        };
        let song = |id: &str, title: &str, by: &str| Track {
            id: id.into(),
            title: title.into(),
            artists: artist(by),
            ..Default::default()
        };
        for t in [song(
            "L3XPdkm2F9Q",
            "独り言 - Hitori Goto",
            "Asagaya Romantics",
        )] {
            let plays = song_plays(&api, &t).await.unwrap();
            println!("{} {}: {plays:?}", t.id, t.title);
            assert!(
                plays.is_some_and(|n| n > 0),
                "{} should have plays",
                t.title
            );
        }
    }

    #[tokio::test]
    #[ignore]
    async fn links_live() {
        let api = crate::ytmapi::Api::new(&std::env::temp_dir().join("Joker Tool-links-test"));
        assert_eq!(
            super::song(&api, "lYBUbBu4W08", false)
                .await
                .unwrap()
                .unwrap()
                .title,
            "Never Gonna Give You Up"
        );
        assert_eq!(super::song(&api, "zzzzzzzzzzz", false).await.unwrap(), None);
        assert_eq!(
            resolve(&api, "https://music.youtube.com/@RickAstleyYT")
                .await
                .unwrap(),
            Some(Target::Artist("UCuAXFkgsw1L7xaCfnd5JJOw".into()))
        );
        let album =
            "https://music.youtube.com/playlist?list=OLAK5uy_nmDUsWOMoEcz0SsVqUwir0oxu-k1oUyXE";
        assert_eq!(
            resolve(&api, album).await.unwrap(),
            Some(Target::Album("MPREb_dcYZhAh5urI".into()))
        );
        assert_eq!(
            resolve(&api, "https://music.youtube.com/@doesnotexist123456789xyz")
                .await
                .unwrap(),
            None
        );
    }

    #[tokio::test]
    #[ignore]
    async fn album_songs_live() {
        let api =
            crate::ytmapi::Api::new(&std::env::temp_dir().join("Joker Tool-album-songs-test"));
        let a = album(&api, "MPREb_dcYZhAh5urI").await.unwrap();
        println!(
            "{:?}",
            a.tracks
                .iter()
                .map(|t| (&t.id, &t.title, t.duration))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            a.tracks[0].id, "lYBUbBu4W08",
            "Never Gonna Give You Up should be the song, not the music video"
        );
    }

    #[test]
    fn playlist_header_owner_count_and_next_page() {
        let v = json!({"contents": {"twoColumnBrowseResultsRenderer": {
            "tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [{"musicResponsiveHeaderRenderer": {
                "title": {"runs": [{"text": "Official Videos"}]},
                "secondSubtitle": {"runs": [{"text": "22M views"}, {"text": " • "}, {"text": "1,046 tracks"}]},
                "facepile": {"avatarStackViewModel": {"text": {"content": "The Weeknd"}, "rendererContext": {"commandContext": {"onTap": {"innertubeCommand": {"browseEndpoint": {"browseId": "UC0"}}}}}}}
            }}]}}}}],
            "secondaryContents": {"sectionListRenderer": {"contents": [{"musicPlaylistShelfRenderer": {"contents": [
                serde_json::from_str::<Value>(PLAYLIST_ROW).unwrap(),
                {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "NEXT"}}}}
            ]}}]}}
        }}});
        let (p, token, count) = parse_playlist(&v, "PLx").unwrap();
        assert_eq!(count, Some(1046));
        assert_eq!(p.byline(), "The Weeknd • 1046 bài hát");
        assert_eq!(p.artists[0].id.as_deref(), Some("UC0"));
        assert_eq!(p.tracks.len(), 1);
        assert_eq!(token.as_deref(), Some("NEXT"));
    }

    #[test]
    fn artist_songs_from_your_library() {
        let song = |id: &str, title: &str| {
            json!({"musicTwoRowItemRenderer": {
                "title": {"runs": [{"text": title}]},
                "subtitle": {"runs": [{"text": "Song"}, {"text": " • "}, {"text": "Ashe", "navigationEndpoint": {"browseEndpoint": {"browseId": "UCa",
                    "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ARTIST"}}}}}]},
                "navigationEndpoint": {"watchEndpoint": {"videoId": id, "watchEndpointMusicSupportedConfigs": {"watchEndpointMusicConfig": {"musicVideoType": "MUSIC_VIDEO_TYPE_ATV"}}}}
            }})
        };
        let shelf = |title: Value, items: Vec<Value>| json!({"musicCarouselShelfRenderer": {"header": {"musicCarouselShelfBasicHeaderRenderer": {"title": title}}, "contents": items}});

        let library = json!({"runs": [{"text": "Aus deiner Mediathek", "navigationEndpoint": {"browseEndpoint": {"browseId": "MPLAUCa", "params": "ggMCCAI%3D"}}}]});
        let v = json!({
            "header": {"musicImmersiveHeaderRenderer": {"title": {"runs": [{"text": "Ashe"}]}}},
            "contents": {"singleColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [
                shelf(json!({"runs": [{"text": "Videos"}]}), vec![song("vvvvvvvvvvv", "A video")]),
                shelf(library, vec![song("aaaaaaaaaaa", "Moral of the Story"), song("bbbbbbbbbbb", "Till Forever Falls Apart")]),
            ]}}}}]}}
        });
        let page = parse_artist(&v, "UCa").unwrap();
        let ids: Vec<&str> = page
            .library
            .iter()
            .filter_map(|c| {
                if let Target::Song(t) = &c.target {
                    Some(t.id.as_str())
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(ids, ["aaaaaaaaaaa", "bbbbbbbbbbb"]);
        assert_eq!(page.library[0].title, "Moral of the Story");
        assert_eq!(
            page.library[0].links.first().and_then(|l| l.id.as_deref()),
            Some("UCa")
        );

        assert_eq!(page.videos.len(), 1);
        assert_eq!(page.videos[0].title, "A video");
        assert!(page.albums.is_empty() && page.playlists.is_empty() && page.similar.is_empty());

        let mut out = v.clone();
        out["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"].as_array_mut().unwrap().pop();
        assert!(parse_artist(&out, "UCa").unwrap().library.is_empty());
    }

    #[test]
    fn counts_and_lengths() {
        assert_eq!(count("3.6B plays"), Some(3_600_000_000));
        assert_eq!(count("40.1M"), Some(40_100_000));
        assert_eq!(count("1,234 views"), Some(1_234));
        assert_eq!(parse_duration("1:02:03"), Some(3723));
        assert!(!looks_like_duration("Blinding Lights"));
    }

    #[test]
    fn counts_in_other_languages() {
        assert_eq!(count("再生回数 966万 回"), Some(9_660_000));
        assert_eq!(count("月間視聴者数: 1.56億 人"), Some(156_000_000));
        assert_eq!(count("1968回視聴"), Some(1_968));
        assert_eq!(count("조회수 3.2만회"), Some(32_000));
        assert_eq!(count("1,2 Mio. Aufrufe"), Some(1_200_000));
        assert_eq!(count("12.345 Aufrufe"), Some(12_345));
        assert_eq!(count("3,4 Md lectures"), Some(3_400_000_000));
        assert_eq!(count("Tocou 13 mi vezes"), Some(13_000_000));
        assert_eq!(count("3,82 тыс."), Some(3_820));
        assert_eq!(count("2,5 mil M reproducciones"), Some(2_500_000_000));
        assert_eq!(count("12 mil reproducciones"), Some(12_000));
        assert_eq!(count("103 rb subscriber"), Some(103_000));
        assert_eq!(count("7,22\u{a0}jt"), Some(7_220_000));
        assert_eq!(count("1,2 jt kali ditonton"), Some(1_200_000));
        assert_eq!(count("1,2\u{a0}M pemutaran"), Some(1_200_000_000));
        assert_eq!(count("1,8\u{a0}M x ditonton"), Some(1_800_000_000));
        assert_eq!(count("2,5 mlr kali ditonton"), Some(2_500_000_000));

        assert_eq!(count("1.5"), None);
    }

    #[test]
    fn years_and_song_counts_in_other_languages() {
        assert!(is_year("2020") && is_year("2024年") && is_year("2024년"));
        assert!(!is_year("20245") && !is_year("2020s") && !is_year("3:05") && !is_year("2024!"));
        let subtitle = |parts: &[&str]| json!({"runs": parts.iter().map(|t| json!({"text": t})).collect::<Vec<_>>()});
        assert_eq!(
            song_count(&subtitle(&["39 曲", " • ", "2 時間 28 分"])),
            Some(39)
        );
        assert_eq!(
            song_count(&subtitle(&[
                "1.2K views",
                " • ",
                "39 songs",
                " • ",
                "2+ hours"
            ])),
            Some(39)
        );
        assert_eq!(
            song_count(&subtitle(&[
                "12 k vues",
                " • ",
                "1 234 titres",
                " • ",
                "3 heures"
            ])),
            Some(1_234)
        );
        assert_eq!(
            song_count(&subtitle(&["عدد الأغاني: 125", " • ", "أكثر من 6 ساعة"])),
            Some(125)
        );
    }

    #[test]
    fn artists_joined_by_a_word_in_another_language() {
        let artist = |name: &str| {
            json!({"text": name, "navigationEndpoint": {"browseEndpoint": {"browseId": format!("UC{name}"),
            "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ARTIST"}}}}})
        };
        let names = |v: Vec<Link>| v.into_iter().map(|l| l.name).collect::<Vec<_>>();
        for joiner in [" und ", " et ", " 및 ", "、", " & "] {
            let strap = json!({"runs": [artist("A"), {"text": joiner}, artist("B")]});
            assert_eq!(names(links(&strap)), ["A", "B"], "{joiner}");
        }

        assert_eq!(
            names(links(
                &json!({"runs": [artist("A"), {"text": ", "}, {"text": "B"}, {"text": " & "}, artist("C")]})
            )),
            ["A", "B", "C"]
        );
    }

    #[test]
    fn japanese_song_row_has_its_plays() {
        let r = json!({
            "flexColumns": [
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "咲き誇れ", "navigationEndpoint": {"watchEndpoint": {"videoId": "aaaaaaaaaaa",
                    "watchEndpointMusicSupportedConfigs": {"watchEndpointMusicConfig": {"musicVideoType": "MUSIC_VIDEO_TYPE_ATV"}}}}}]}}},
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "LE SSERAFIM", "navigationEndpoint": {"browseEndpoint": {"browseId": "UCx",
                    "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ARTIST"}}}}}, {"text": "、"}, {"text": "YOASOBI", "navigationEndpoint": {"browseEndpoint": {"browseId": "UCy",
                    "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ARTIST"}}}}}]}}},
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "再生回数 966万 回"}]}}}
            ]
        });
        let t = list_item(&r).unwrap();
        assert_eq!(names(&t), ["LE SSERAFIM", "YOASOBI"]);
        assert_eq!(t.plays, Some(9_660_000));
    }

    #[test]
    fn japanese_artist_search_row_drops_its_kind() {
        let r = row(&ARTIST_ROW
            .replace("\"Artist\"", "\"アーティスト\"")
            .replace("239M monthly audience", "月間視聴者数: 4260万 人"));
        assert_eq!(list_card(&r).unwrap().subtitle, "月間視聴者数: 4260万 人");
    }

    #[test]
    fn listen_again_is_told_by_the_accounts_channel() {
        let card = json!({"musicTwoRowItemRenderer": {"title": {"runs": [{"text": "Mellow"}]}, "navigationEndpoint": {"browseEndpoint": {"browseId": "VLRDCLAK5uy_x",
            "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_PLAYLIST"}}}}}});
        let shelf_with = |on_tap: Value| {
            json!({"musicCarouselShelfRenderer": {"header": {"musicCarouselShelfBasicHeaderRenderer": {
            "title": {"runs": [{"text": "もう一度聴く"}]}, "thumbnail": {"musicThumbnailRenderer": {"onTap": on_tap}}}}, "contents": [card.clone()]}})
        };
        let channel = json!({"browseEndpoint": {"browseId": "UCme", "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_USER_CHANNEL"}}}});
        assert!(shelf(&shelf_with(channel)).unwrap().own);
        assert!(!shelf(&shelf_with(Value::Null)).unwrap().own);
    }

    fn song(title: &str, artists: &[&str], secs: u32) -> Track {
        Track {
            id: title.into(),
            title: title.into(),
            artists: artists
                .iter()
                .map(|a| Link {
                    name: a.to_string(),
                    id: None,
                })
                .collect(),
            duration: Some(secs),
            ..Default::default()
        }
    }

    fn video(title: &str, artists: &[&str], secs: u32) -> Track {
        Track {
            music_video: true,
            ..song(title, artists, secs)
        }
    }

    #[test]
    fn lyrics_are_looked_up_by_the_bare_title_and_first_artist() {
        let v = video(
            "Dua Lipa - Levitating (feat. DaBaby) (Official Music Video)",
            &["Dua Lipa", "DaBaby"],
            203,
        );
        assert_eq!(
            lyrics_names(&v),
            ("Levitating".to_owned(), "Dua Lipa".to_owned())
        );

        assert_eq!(
            lyrics_names(&song(
                "Together Forever (2022 Remaster)",
                &["Rick Astley"],
                200
            ))
            .0,
            "Together Forever (2022 Remaster)"
        );
    }

    #[test]
    fn a_music_video_title_loses_its_video_markings() {
        assert_eq!(
            song_title("Ghostbusters (Official HD Video)"),
            "Ghostbusters"
        );
        assert_eq!(song_title("Take On Me (Official Video) [4K]"), "Take On Me");
        assert_eq!(song_title("Bad Guy | Official Lyric Video"), "Bad Guy");
        assert_eq!(
            song_title("\"Jaan-E-Zigar Jaaneman\" Lyrical Video"),
            "\"Jaan-E-Zigar Jaaneman"
        );
        assert_eq!(
            song_title("Hothon Se Chhu Lo Tum (From \"Prem Geet\")"),
            "Hothon Se Chhu Lo Tum (From \"Prem Geet\")"
        );
        assert_eq!(
            song_title("Together Forever (2022 Remaster)"),
            "Together Forever (2022 Remaster)"
        );

        assert_eq!(song_title("Official Video"), "Official Video");
        assert_eq!(
            song_title("Ça Plane Pour Moi (Clip Officiel)"),
            "Ça Plane Pour Moi"
        );
    }

    #[test]
    fn the_song_of_a_music_video_is_found_by_a_sure_match_only() {
        assert!(same_song(
            &video("Never Gonna Give You Up", &["Rick Astley"], 214),
            &song("Never Gonna Give You Up", &["Rick Astley"], 214)
        ));
        assert!(same_song(
            &video("Kisi Nazar Ko Tera Intezar", &["Asha Bhosle"], 452),
            &song(
                "Kisi Nazar Ko Tera Intezar",
                &["Asha Bhosle", "Bhupinder Singh"],
                404
            )
        ));
        assert!(same_song(
            &video(
                "Saagar Jaisi Aankhonwali (From \"Saagar\")",
                &["Kishore Kumar"],
                270
            ),
            &song(
                "Saagar Jaisi Aankhonwali (From \"Saagar\")",
                &["Kishore Kumar", "R. D. Burman"],
                304
            )
        ));
        assert!(same_song(
            &video("Ghostbusters (Official HD Video)", &["Ray Parker Jr."], 246),
            &song("Ghostbusters", &["Ray Parker Jr."], 240)
        ));

        assert!(same_song(
            &video("Together Forever", &["Rick Astley"], 204),
            &song("Together Forever (2022 Remaster)", &["Rick Astley"], 206)
        ));

        assert!(!same_song(
            &video("Mitwa", &["Lata Mangeshkar"], 289),
            &song("Tere Mere Honthon Pe - Mitwa", &["Lata Mangeshkar"], 334)
        ));

        let take_on_me = video("Take On Me (Official Video)", &["a-ha"], 244);
        for (hit, why) in [
            (
                song("Take On Me (Live)", &["a-ha"], 240),
                "a live recording",
            ),
            (
                song("Take On Me - Live from MTV Unplugged", &["a-ha"], 240),
                "an unplugged one",
            ),
            (song("Take On Me (Remix)", &["a-ha"], 244), "a remix"),
            (song("Take On Me", &["Weezer"], 244), "a cover"),
            (
                song("Take On Me (Acoustic Version)", &["a-ha"], 244),
                "an acoustic version",
            ),
            (
                song("Take On Me", &["a-ha"], 500),
                "a much longer recording",
            ),
            (song("Take On Me", &["a-ha"], 190), "a much shorter one"),
            (
                Track {
                    duration: None,
                    ..song("Take On Me", &["a-ha"], 0)
                },
                "an unknown length",
            ),
            (video("Take On Me", &["a-ha"], 244), "another music video"),
            (song("Take", &["a-ha"], 244), "a shorter title"),
        ] {
            assert!(!same_song(&take_on_me, &hit), "{why} isn't the song");
        }
        assert!(
            !same_song(
                &video("Love Story", &["Taylor Swift"], 236),
                &song("Love Story (Taylor's Version)", &["Taylor Swift"], 235)
            ),
            "a re-recording isn't the song"
        );

        assert!(
            !same_song(
                &video("Take On Me | Radio Edit", &["a-ha"], 225),
                &song("Take On Me", &["a-ha"], 226)
            ),
            "a radio edit isn't the song"
        );
        assert!(
            !same_song(
                &video("Take On Me", &[], 244),
                &song("Take On Me", &["a-ha"], 244)
            ),
            "no artist to compare"
        );

        assert!(same_song(
            &video("Funky Town", &["Lipps Inc."], 237),
            &song("Funky Town", &["Lipps Inc."], 471)
        ));

        assert!(!same_song(
            &video("Ae Mere Humsafar", &["Alka Yagnik", "Udit Narayan"], 314),
            &song("Ae Mere Humsafar", &["Vinod Rathod", "Alka Yagnik"], 454)
        ));

        assert!(same_song(
            &video(
                "Michael Sembello - Maniac (From \"Flashdance\") (Official Audio)",
                &["Michael Sembello"],
                245
            ),
            &song("Maniac", &["Michael Sembello"], 245)
        ));
        assert!(
            !same_song(
                &video("Daft Punk - Maniac", &["Michael Sembello"], 245),
                &song("Maniac", &["Michael Sembello"], 245)
            ),
            "a lead that isn't the artist stays"
        );

        assert!(!same_song(
            &video("Song | Acoustic Version", &["A"], 200),
            &song("Song", &["A"], 200)
        ));
        assert!(!same_song(
            &video("Song (Official Acoustic Video)", &["A"], 200),
            &song("Song", &["A"], 200)
        ));
        assert!(!same_song(
            &video("Song (Foo Remix)", &["A"], 200),
            &song("Song (Bar Remix)", &["A"], 200)
        ));
        assert!(!same_song(
            &video("Bad Guy (Remix Official Video)", &["Billie Eilish"], 207),
            &song("Bad Guy", &["Billie Eilish"], 195)
        ));
        assert!(!same_song(
            &video("WAP (Clean)", &["Cardi B"], 187),
            &song("WAP (Explicit)", &["Cardi B"], 187)
        ));
        assert!(!same_song(
            &video("Running Up That Hill", &["Kate Bush"], 296),
            &song(
                "Running Up That Hill (A Deal With God)",
                &["Kate Bush"],
                299
            )
        ));

        assert!(!same_song(
            &video("Bohemian Rhapsody", &["Queen"], 355),
            &song("Bohemian Rhapsody", &["Queen Tribute Band"], 355)
        ));
        assert!(!same_song(
            &video("Duet", &["Singer A", "Singer B"], 200),
            &song("Duet", &["Singer A", "Singer C"], 200)
        ));

        let linked = |name: &str| Link {
            name: name.into(),
            id: Some("UCx".into()),
        };
        assert!(same_song(
            &Track {
                artists: vec![linked("Ray Parker Jr.")],
                ..video("Ghostbusters", &[], 246)
            },
            &Track {
                artists: vec![linked("Ray Parker, Jr.")],
                ..song("Ghostbusters", &[], 240)
            }
        ));

        assert!(same_song(
            &video("Kisi Nazar Ko Tera Intezar", &["Asha Bhosle"], 452),
            &song(
                "Kisi Nazar Ko Tera Intezar",
                &["Asha Bhosle | Bhupinder"],
                405
            )
        ));
        assert!(
            !same_song(
                &video("Take On Me", &["a"], 244),
                &song("Take On Me", &["a-ha"], 244)
            ),
            "only whole names count"
        );
    }

    #[test]
    fn the_music_video_of_a_song_is_found_by_a_sure_match_only() {
        let song_of = song("Take On Me", &["a-ha"], 226);
        let official = video("a-ha - Take On Me (Official Video) [4K]", &["a-ha"], 244);
        let not_official = Track {
            music_video: false,
            video: true,
            ..official.clone()
        };
        assert_eq!(
            sure_video(&song_of, vec![not_official.clone(), official.clone()]).map(|v| v.id),
            Some(official.id.clone())
        );

        assert_eq!(sure_video(&song_of, vec![not_official]), None);

        assert_eq!(
            sure_video(
                &song_of,
                vec![video(
                    "Take On Me (Live From MTV Unplugged)",
                    &["a-ha"],
                    240
                )]
            ),
            None
        );
        assert_eq!(
            sure_video(
                &song_of,
                vec![video("The Sun Always Shines on T.V.", &["a-ha"], 300)]
            ),
            None
        );
        let others = (0..5).map(|i| video(&format!("Other {i}"), &["a-ha"], 244));
        assert_eq!(
            sure_video(&song_of, others.chain([official]).collect()),
            None
        );

        assert_eq!(
            sure_video(
                &song("Duet", &["Singer A"], 200),
                vec![video("Duet", &["Singer A", "Singer B"], 200)]
            ),
            None
        );
        assert!(
            sure_video(
                &song("Duet", &["Singer A", "Singer B"], 200),
                vec![video("Duet", &["Singer A"], 200)]
            )
            .is_some()
        );
    }

    #[test]
    fn a_move_names_the_entry_after_it_except_at_the_end() {
        assert_eq!(
            move_action("a", Some("b")),
            json!({"action": "ACTION_MOVE_VIDEO_BEFORE", "setVideoId": "a", "movedSetVideoIdSuccessor": "b"})
        );
        assert_eq!(
            move_action("a", None),
            json!({"action": "ACTION_MOVE_VIDEO_BEFORE", "setVideoId": "a"})
        );
    }

    #[test]
    fn list_rows_say_whether_they_are_music_videos() {
        let row = |kind: &str| {
            list_item(&album_row("x", "Song", kind)["musicResponsiveListItemRenderer"])
                .unwrap()
                .music_video
        };
        assert!(row("MUSIC_VIDEO_TYPE_OMV"));
        assert!(!row("MUSIC_VIDEO_TYPE_ATV"));

        assert!(!row("MUSIC_VIDEO_TYPE_UGC"));

        let video = |kind: &str| {
            list_item(&album_row("x", "Song", kind)["musicResponsiveListItemRenderer"])
                .unwrap()
                .video
        };
        assert!(
            video("MUSIC_VIDEO_TYPE_OMV")
                && video("MUSIC_VIDEO_TYPE_UGC")
                && !video("MUSIC_VIDEO_TYPE_ATV")
        );
    }

    #[test]
    fn explicit_songs_are_marked_in_rows_and_cards() {
        let badge =
            |icon: &str| json!([{"musicInlineBadgeRenderer": {"icon": {"iconType": icon}}}]);
        let mut r =
            album_row("x", "Song", "MUSIC_VIDEO_TYPE_ATV")["musicResponsiveListItemRenderer"]
                .clone();
        assert!(!list_item(&r).unwrap().explicit);
        r["badges"] = badge("MUSIC_EXPLICIT_BADGE");
        assert!(list_item(&r).unwrap().explicit);

        r["badges"] = badge("OFFLINE_PIN");
        assert!(!list_item(&r).unwrap().explicit);
        let mut p =
            serde_json::from_str::<Value>(PANEL_ITEM).unwrap()["playlistPanelVideoRenderer"]
                .clone();
        assert!(!panel_item(&p).unwrap().explicit);
        p["badges"] = badge("MUSIC_EXPLICIT_BADGE");
        assert!(panel_item(&p).unwrap().explicit);
        let card = json!({"title": {"runs": [{"text": "Song"}]}, "navigationEndpoint": {"watchEndpoint": {"videoId": "x"}}, "subtitleBadges": badge("MUSIC_EXPLICIT_BADGE")});
        assert!(matches!(two_row(&card).unwrap().target, Target::Song(t) if t.explicit));
    }

    #[tokio::test]
    #[ignore]
    async fn searched_song_live() {
        let api =
            crate::ytmapi::Api::new(&std::env::temp_dir().join("Joker Tool-album-songs-test"));
        for v in [
            video("Never Gonna Give You Up", &["Rick Astley"], 214),
            video("Take On Me (Official Video)", &["a-ha"], 244),
            video("Kisi Nazar Ko Tera Intezar", &["Asha Bhosle"], 452),
            video("Bad Guy", &["Billie Eilish"], 207),
        ] {
            let found = searched_song(&api, &v, false).await.unwrap();
            println!(
                "{} -> {:?}",
                v.title,
                found
                    .as_ref()
                    .map(|s| (&s.id, &s.title, s.artist_line(), s.duration))
            );
        }
    }

    #[tokio::test]
    #[ignore]
    async fn searched_video_live() {
        let api =
            crate::ytmapi::Api::new(&std::env::temp_dir().join("Joker Tool-album-songs-test"));
        for s in [
            song("Never Gonna Give You Up", &["Rick Astley"], 214),
            song("Take On Me", &["a-ha"], 226),
            song("bad guy", &["Billie Eilish"], 195),
            song("Bohemian Rhapsody", &["Queen"], 355),
        ] {
            let found = searched_video(&api, &s).await.unwrap();
            println!(
                "{} -> {:?}",
                s.title,
                found
                    .as_ref()
                    .map(|v| (&v.id, &v.title, v.artist_line(), v.duration))
            );
        }
    }
}
