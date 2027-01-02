use super::*;

#[test]
fn prefers_line_synced_lrclib_lyrics_and_ignores_word_timestamps() {
    let hits = vec![serde_json::json!({
        "duration": 180.0,
        "instrumental": false,
        "syncedLyrics": "[00:01.00]Hello <00:01.20>world",
        "plainLyrics": "Plain fallback",
    })];
    let lyrics = from_lrclib(&hits, 180_000);
    assert_eq!(lyrics.len(), 1);
    assert_eq!(lyrics[0].provider, Provider::LrclibSynced);
    assert_eq!(lyrics[0].sync, Sync::Line);
    assert_eq!(lyrics[0].lines[0].text, "Hello world");
    assert!(lyrics[0].lines[0].parts.is_empty());
}

#[test]
fn better_lyrics_stream_parses_its_ttml() {
    let ttml = r#"<tt xmlns:ttm="x"><body><div><p begin="1s" end="3s"><span begin="1s" end="2s">사랑</span><span begin="2s" end="3s">해</span><span ttm:role="x-roman">sarang hae</span></p></div></body></tt>"#;
    let meta = serde_json::json!({"duration": "200"});
    let result = serde_json::json!({"provider": "golyrics", "results": {"lyrics": ttml}});
    let body = format!(
        "event: metadata\ndata: {meta}\n\nevent: result\ndata: {result}\n\nevent: done\ndata: {{}}\n\n"
    );
    assert!(stream_clean(&body));
    let got = from_stream(&body, 0);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].provider, Provider::BLyricsSynced);
    assert!(!stream_clean("event: error\ndata: {}\n\n"));
    assert!(from_stream("event: result\ndata: not json\n\n", 0).is_empty());
}

#[test]
fn netease_json_credit_lines_are_dropped() {
    let raw = "{\"t\":-1,\"c\":[{\"tx\":\"作词: \"},{\"tx\":\"x\"}]}\n[00:01.00]Hello";
    let lrc = parse_lrc(raw, 60_000);
    assert_eq!(lrc.len(), 1);
    assert_eq!(lrc[0].text, "Hello");
    let plain = parse_plain("{\"t\":-1,\"c\":[{\"tx\":\"作曲: \"}]}\nHello");
    assert_eq!(plain.len(), 1);
}

#[test]
fn falls_back_to_plain_when_synced_lrclib_text_is_empty() {
    let hits = vec![serde_json::json!({
        "duration": 180.0,
        "instrumental": false,
        "syncedLyrics": "[00:01.00]",
        "plainLyrics": "Plain fallback\nSecond line",
    })];
    let lyrics = from_lrclib(&hits, 180_000);
    assert_eq!(lyrics.len(), 1);
    assert_eq!(lyrics[0].provider, Provider::LrclibPlain);
    assert_eq!(lyrics[0].sync, Sync::None);
    assert_eq!(plain_words(&lyrics[0]), "Plain fallback\nSecond line");
}
