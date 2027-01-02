use crate::model::Target;

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Song { id: String, list: Option<String> },
    Page(Target),
    Resolve(String),
    Elsewhere(String),
}

pub fn parse(text: &str) -> Option<Link> {
    text.split_whitespace().find_map(parse_one)
}

pub fn pasted(events: &[egui::Event]) -> Option<Link> {
    events.iter().find_map(|e| {
        if let egui::Event::Paste(text) = e {
            parse(text)
        } else {
            None
        }
    })
}

fn parse_one(word: &str) -> Option<Link> {
    let word = word.trim_matches(['<', '>', '(', ')', '"', '\'', ',', '.', '!', ';']);
    let rest = match word.split_once("://") {
        Some((scheme, rest)) => (scheme.eq_ignore_ascii_case("https")
            || scheme.eq_ignore_ascii_case("http"))
        .then_some(rest)?,
        None => word,
    };
    let rest = rest.split('#').next()?;
    let (address, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (host, path) = address.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let host = host
        .strip_prefix("www.")
        .or(host.strip_prefix("m."))
        .unwrap_or(&host);
    let mut path = path.split('/');
    let (first, second) = (path.next()?, path.next().unwrap_or(""));
    let param = |name: &str| {
        query
            .split('&')
            .find_map(|p| p.strip_prefix(name)?.strip_prefix('='))
    };
    let list = param("list").filter(|id| is_id(id));
    let full = address.split_once('/').map_or("", |(_, path)| path);
    if crate::elsewhere::source(host, full, query).is_some() {
        return Some(Link::Elsewhere(format!("https://{host}/{full}?{query}")));
    }
    match (host, first) {
        ("youtu.be", id) => song(id, list),
        ("youtube.com" | "music.youtube.com", "watch") if param("v").is_some() => {
            song(param("v")?, list)
        }
        ("youtube.com" | "music.youtube.com", "watch" | "playlist") => list.map(playlist),
        ("youtube.com" | "music.youtube.com", "shorts" | "live" | "embed") => song(second, None),
        ("youtube.com" | "music.youtube.com", "browse" | "channel") => page(second).map(Link::Page),
        ("youtube.com" | "music.youtube.com", handle)
            if handle.len() > 1 && handle.starts_with('@') =>
        {
            Some(Link::Resolve(format!("https://music.youtube.com/{handle}")))
        }
        _ => None,
    }
}

pub fn page(id: &str) -> Option<Target> {
    if !is_id(id) {
        return None;
    }
    let owned = id.to_owned();
    match id {
        _ if id.starts_with("MPRE") => Some(Target::Album(owned)),
        _ if id.starts_with("UC") => Some(Target::Artist(owned)),
        _ => id
            .strip_prefix("VL")
            .map(|list| Target::Playlist(list.to_owned())),
    }
}

pub fn playlist(id: &str) -> Link {
    if id.starts_with("OLAK5uy_") {
        return Link::Resolve(format!("https://music.youtube.com/playlist?list={id}"));
    }
    Link::Page(Target::Playlist(
        id.strip_prefix("VL").unwrap_or(id).to_owned(),
    ))
}

fn song(id: &str, list: Option<&str>) -> Option<Link> {
    let list = list.filter(|l| {
        ["PL", "OLAK5uy_", "RDCLAK5uy_"]
            .iter()
            .any(|kind| l.starts_with(kind))
    });
    (id.len() == 11 && is_id(id)).then(|| Link::Song {
        id: id.to_owned(),
        list: list.map(str::to_owned),
    })
}

fn is_id(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests;
