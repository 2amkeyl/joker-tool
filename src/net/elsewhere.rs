//! Turns a Spotify or Apple Music link into the names of its songs, which are then
//! looked up on YouTube Music.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::Value;

/// Enough for a long playlist without flooding YouTube with searches.
pub const MAX_SONGS: usize = 100;
const MAX_PAGE: usize = 4 << 20;
const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                     (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

#[derive(Debug, PartialEq)]
pub enum Source {
    Spotify { kind: &'static str, id: String },
    AppleSong { id: String, country: String },
    AppleAlbum { id: String, country: String },
    ApplePlaylist { url: String },
}

/// Reads the host and path of a link. Only these two services are ever fetched from.
pub fn source(host: &str, path: &str, query: &str) -> Option<Source> {
    let parts: Vec<&str> = path
        .split('/')
        .filter(|p| !p.is_empty() && !p.starts_with("intl-") && *p != "embed")
        .collect();
    let plain = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-%".contains(&b))
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    match host {
        "open.spotify.com" => {
            let [kind, id] = parts[..] else { return None };
            let kind = ["track", "album", "playlist"]
                .into_iter()
                .find(|k| *k == kind)?;
            (id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| {
                Source::Spotify {
                    kind,
                    id: id.to_owned(),
                }
            })
        }
        "music.apple.com" => {
            if !parts.iter().all(|p| plain(p)) {
                return None;
            }
            let (country, rest) = match parts.split_first()? {
                (cc, rest) if cc.len() == 2 => (cc.to_ascii_lowercase(), rest),
                _ => ("us".to_owned(), &parts[..]),
            };
            let (kind, id) = (*rest.first()?, rest.last()?.to_string());
            let song = query
                .split('&')
                .find_map(|p| p.strip_prefix("i="))
                .filter(|i| digits(i));
            match kind {
                "song" if digits(&id) => Some(Source::AppleSong { id, country }),
                "album" if digits(&id) => Some(match song {
                    Some(song) => Source::AppleSong {
                        id: song.to_owned(),
                        country,
                    },
                    None => Source::AppleAlbum { id, country },
                }),
                "playlist" if id.starts_with("pl.") => Some(Source::ApplePlaylist {
                    url: format!("https://music.apple.com/{}", parts.join("/")),
                }),
                _ => None,
            }
        }
        _ => None,
    }
}

async fn get(url: &str) -> Result<String> {
    let redirects = reqwest::redirect::Policy::custom(|attempt| {
        let known = matches!(
            attempt.url().host_str(),
            Some("open.spotify.com" | "music.apple.com" | "itunes.apple.com")
        );
        if known && attempt.previous().len() < 5 {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });
    let client = crate::proxy::apply(reqwest::Client::builder())
        .user_agent(AGENT)
        .https_only(true)
        .redirect(redirects)
        .timeout(Duration::from_secs(10))
        .build()?;
    let mut response = client.get(url).send().await?.error_for_status()?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > MAX_PAGE {
            bail!("the page is too large");
        }
        body.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// The JSON inside the script tag with this id.
fn script_json(page: &str, id: &str) -> Option<Value> {
    let tag = page.find(&format!("id=\"{id}\""))?;
    let start = tag + page[tag..].find('>')? + 1;
    let end = start + page[start..].find("</script>")?;
    serde_json::from_str(&page[start..end]).ok()
}

/// Every object in the tree that `pick` reads a song from, in page order.
fn collect(value: &Value, pick: &dyn Fn(&Value) -> Option<String>, out: &mut Vec<String>) {
    if let Some(song) = pick(value) {
        if !out.contains(&song) {
            out.push(song);
        }
        return;
    }
    match value {
        Value::Array(list) => list.iter().for_each(|v| collect(v, pick, out)),
        Value::Object(map) => map.values().for_each(|v| collect(v, pick, out)),
        _ => {}
    }
}

fn joined(title: Option<&str>, artist: &str) -> Option<String> {
    let title = title?.trim();
    (!title.is_empty()).then(|| format!("{title} {}", artist.trim()).trim().to_owned())
}

/// Search words for each song on a Spotify embed page.
fn spotify_songs(page: &Value) -> Vec<String> {
    let Some(entity) = page.pointer("/props/pageProps/state/data/entity") else {
        return Vec::new();
    };
    if let Some(list) = entity.get("trackList").and_then(Value::as_array) {
        return list
            .iter()
            .filter_map(|t| {
                let artist = t.get("subtitle").and_then(Value::as_str).unwrap_or("");
                joined(t.get("title").and_then(Value::as_str), artist)
            })
            .collect();
    }
    let artist = entity
        .pointer("/artists/0/name")
        .and_then(Value::as_str)
        .unwrap_or("");
    let title = entity.get("title").or_else(|| entity.get("name"));
    joined(title.and_then(Value::as_str), artist)
        .into_iter()
        .collect()
}

pub async fn songs(source: &Source) -> Result<Vec<String>> {
    let mut songs = match source {
        Source::Spotify { kind, id } => {
            let page = get(&format!("https://open.spotify.com/embed/{kind}/{id}")).await?;
            spotify_songs(&script_json(&page, "__NEXT_DATA__").context("no song list on the page")?)
        }
        Source::AppleSong { id, country } | Source::AppleAlbum { id, country } => {
            let entity = if matches!(source, Source::AppleAlbum { .. }) {
                "&entity=song&limit=100"
            } else {
                ""
            };
            let url = format!("https://itunes.apple.com/lookup?id={id}&country={country}{entity}");
            let found: Value = serde_json::from_str(&get(&url).await?)?;
            let mut out = Vec::new();
            collect(
                &found,
                &|v| {
                    let artist = v.get("artistName")?.as_str()?;
                    joined(v.get("trackName").and_then(Value::as_str), artist)
                },
                &mut out,
            );
            out
        }
        Source::ApplePlaylist { url } => {
            let page = get(url).await?;
            let data = script_json(&page, "serialized-server-data").context("no song list")?;
            let mut out = Vec::new();
            collect(
                &data,
                &|v| {
                    // Rows of songs carry a length; headers and shelves do not.
                    v.get("duration")?;
                    let artist = v.get("artistName")?.as_str()?;
                    joined(v.get("title").and_then(Value::as_str), artist)
                },
                &mut out,
            );
            out
        }
    };
    songs.truncate(MAX_SONGS);
    if songs.is_empty() {
        bail!("no songs found at the link");
    }
    Ok(songs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_recognised() {
        let id = "4uLU6hMCjMI75M1A2tKUQC";
        assert_eq!(
            source("open.spotify.com", &format!("intl-vi/playlist/{id}"), ""),
            Some(Source::Spotify {
                kind: "playlist",
                id: id.to_owned()
            })
        );
        assert_eq!(
            source("music.apple.com", "vn/album/name/123", "i=456"),
            Some(Source::AppleSong {
                id: "456".to_owned(),
                country: "vn".to_owned()
            })
        );
        assert_eq!(source("example.com", "track/1", ""), None);
    }

    #[test]
    fn spotify_lists_become_search_words() {
        let page = serde_json::json!({"props": {"pageProps": {"state": {"data": {"entity": {
            "trackList": [{"title": "One", "subtitle": "A"}, {"title": " "}]
        }}}}}});
        assert_eq!(spotify_songs(&page), ["One A"]);
    }
}
