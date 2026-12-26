//! A playlist written out as CSV or JSON.

use std::path::Path;

use serde_json::json;

use crate::model::Track;

/// Writes the songs as JSON if the file name ends in `.json`, and as CSV otherwise.
pub fn playlist(path: &Path, name: &str, tracks: &[Track]) -> std::io::Result<()> {
    let is_json = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    let artists = |t: &Track| {
        let names: Vec<&str> = t.artists.iter().map(|a| a.name.as_str()).collect();
        names.join(", ")
    };
    let album = |t: &Track| {
        t.album
            .as_ref()
            .map_or_else(String::new, |a| a.name.clone())
    };
    let url = |t: &Track| format!("https://music.youtube.com/watch?v={}", t.id);
    let text = if is_json {
        let songs: Vec<_> = tracks
            .iter()
            .map(|t| {
                json!({"title": t.title, "artists": artists(t), "album": album(t),
                       "seconds": t.duration, "url": url(t)})
            })
            .collect();
        serde_json::to_string_pretty(&json!({"name": name, "songs": songs}))?
    } else {
        // The mark at the start makes Excel read it as UTF-8.
        let mut text = "\u{feff}title,artists,album,seconds,url\r\n".to_owned();
        for t in tracks {
            let seconds = t.duration.map_or_else(String::new, |s| s.to_string());
            let row = [t.title.clone(), artists(t), album(t), seconds, url(t)];
            text.push_str(&row.map(|c| cell(&c)).join(","));
            text.push_str("\r\n");
        }
        text
    };
    std::fs::write(path, text)
}

/// Quoted, and kept from being run as a formula by a spreadsheet.
fn cell(value: &str) -> String {
    let guard = if value.starts_with(['=', '+', '-', '@']) {
        "'"
    } else {
        ""
    };
    format!("\"{guard}{}\"", value.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    #[test]
    fn cells_are_quoted_and_not_formulas() {
        assert_eq!(super::cell("a \"b\", c"), "\"a \"\"b\"\", c\"");
        assert_eq!(super::cell("=1+1"), "\"'=1+1\"");
    }
}
