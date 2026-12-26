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
}

impl Filter {
    fn params(&self) -> &'static str {
        match self {
            Filter::Songs => "EgWKAQIIAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D",
            Filter::Albums => "EgWKAQIYAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D",
            Filter::Artists => "EgWKAQIgAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D",
            Filter::Playlists => "EgeKAQQoADgBahIQAxAEEAkQDhAKEAUQERAQEBU%3D",
            Filter::Community => "EgeKAQQoAEABahIQAxAEEAkQDhAKEAUQERAQEBU%3D",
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
    parse_album(&v, id).ok_or_else(|| anyhow::anyhow!("YouTube Music returned an empty album"))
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
    !base.is_empty()
        && base == base_title(&hit.title)
        && variants(title) == variants(&hit.title)
        && qualifiers_agree(title, &hit.title)
        && hit.artists.first().is_some_and(|a| same_artist(a, &credit))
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

fn parse_album(v: &Value, id: &str) -> Option<Collection> {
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
    let tracks = rows
        .filter_map(|i| list_item(&i["musicResponsiveListItemRenderer"]))
        .map(|t| album_song(t, &thumbs, &artists, &link))
        .collect();

    let a = Collection {
        id: id.to_owned(),
        is_album: true,
        title,
        subtitle,
        artists,
        description: text(&h["description"]["musicDescriptionShelfRenderer"]["description"]),
        thumbs,
        tracks,
        set_ids: Vec::new(),
        count: None,
        sorts: Vec::new(),
    };
    Some(a)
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
            title: text(&h["title"])?,
            subtitle: sub.join(" • "),
            count,
            artists: owners.into_iter().filter(|o| o.id.is_some()).collect(),
            description: text(&h["description"]["musicDescriptionShelfRenderer"]["description"]),
            thumbs: thumbs(thumb),
            tracks,
            set_ids,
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
        if video_title(&title) {
            continue;
        }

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
                Target::Song(_) => {}
            }
        }
    }
    Some(page)
}

pub fn lyrics_names(t: &Track) -> (String, String) {
    let title = without_artist(&song_title(&t.title), t);
    (
        without_guests(&title).to_owned(),
        t.artists.first().map_or_default(|a| a.name.clone()),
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
        .or(parts.get(usize::from(parts.len() == 3)))?;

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
    if video_title(&title) {
        return None;
    }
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
        if has_video(&[nav]) {
            return None;
        }
        Target::Song(Track {
            id: video_id.to_owned(),
            title: title.clone(),
            artists: artist_links(&r["subtitle"]),
            album: None,
            duration: None,
            thumbs: thumbs.clone(),
            track_nr: None,
            plays: None,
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

fn video_title(title: &str) -> bool {
    const WORDS: &[&str] = &[
        "видео",
        "ビデオ",
        "動画",
        "视频",
        "視頻",
        "影片",
        "비디오",
        "동영상",
    ];
    let plain: String = title
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            c => c,
        })
        .collect();
    plain.contains("video") || WORDS.iter().any(|w| plain.contains(w))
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
    if has_video(&parts) {
        return None;
    }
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

                None if plays.is_none() && id.is_none() => plays = lone_count(name),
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
    if has_video(&[&r["navigationEndpoint"]]) {
        return None;
    }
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
    while items.len() < limit {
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
    Ok(items)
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
    v.as_array().map_or_default(Vec::as_slice)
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
mod tests;
