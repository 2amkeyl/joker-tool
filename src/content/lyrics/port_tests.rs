use super::*;
use serde_json::json;

const TTML: &str = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xml:lang="ja"><body><div>
<p begin="00:01.000" end="00:03.000" ttm:agent="v1"><span begin="00:01.000" end="00:01.500">Hel</span><span begin="00:01.500" end="00:02.000">lo</span> <span begin="00:02.000" end="00:03.000">world</span><span ttm:role="x-translation">Xin chao</span><span ttm:role="x-roman">konnichiwa</span></p>
<p begin="00:04.000" end="00:05.000">Plain line &amp; more</p>
</div></body></tt>"#;

#[test]
fn ttml_times_read_every_form() {
    assert_eq!(ttml_time("12.5s"), 12500);
    assert_eq!(ttml_time("1500ms"), 1500);
    assert_eq!(ttml_time("01:02.5"), 62500);
    assert_eq!(ttml_time("00:01:02.500"), 62500);
    assert_eq!(ttml_time(""), 0);
}

#[test]
fn ttml_gives_words_without_the_translation_layers() {
    let t = parse_ttml(TTML);
    assert_eq!(t.language.as_deref(), Some("ja"));
    assert!(t.word_synced);
    assert_eq!(t.lines.len(), 2);
    let first = &t.lines[0];
    assert_eq!(first.text, "Hello world");
    assert_eq!(first.start, 1000);
    assert_eq!(first.dur, 2000);
    assert_eq!(first.agent.as_deref(), Some("v1"));
    assert_eq!(first.parts.len(), 3);
    assert_eq!(first.parts[1].start, 1500);
    assert_eq!(t.lines[1].text, "Plain line & more");
    assert!(t.lines[1].parts.is_empty());
}

#[test]
fn unison_lrc_is_line_timed_and_plain_and_ttml_are_read() {
    let line = json!({"format": "lrc", "lyrics": "[00:01.00]first\n[00:03.00]second"});
    let got = from_unison(&line, 200_000);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].provider, Provider::UnisonSynced);
    assert_eq!(got[0].lines.len(), 2);
    let plain = json!({"format": "plain", "lyrics": "a\nb"});
    assert_eq!(from_unison(&plain, 0)[0].provider, Provider::UnisonPlain);
    let ttml = json!({"format": "ttml", "lyrics": TTML});
    assert_eq!(from_unison(&ttml, 0)[0].provider, Provider::UnisonWord);
    assert!(from_unison(&json!({"format": "srt", "lyrics": "x"}), 0).is_empty());
    assert!(from_unison(&json!(null), 0).is_empty());
}

#[test]
fn lrclib_takes_synced_within_three_seconds_and_refuses_other_lengths() {
    let hits = vec![
        json!({"duration": 240.0, "syncedLyrics": "[00:01.00]cover", "plainLyrics": "cover"}),
        json!({"duration": 201.0, "syncedLyrics": "[00:01.00]real", "plainLyrics": "real"}),
    ];
    let got = from_lrclib(&hits, 200_000);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].provider, Provider::LrclibSynced);
    assert_eq!(got[0].lines[0].text, "real");
    assert!(from_lrclib(&hits, 100_000).is_empty());
    let plain = vec![json!({"duration": 200.0, "syncedLyrics": null, "plainLyrics": "a\nb"})];
    assert_eq!(
        from_lrclib(&plain, 200_000)[0].provider,
        Provider::LrclibPlain
    );
}

#[test]
fn netease_picks_by_length_artist_and_title() {
    let songs = json!([
        {"id": 1, "name": "Lemon", "dt": 255000, "ar": [{"name": "Someone Else"}]},
        {"id": 2, "name": "Lemon", "dt": 290000, "ar": [{"name": "米津玄師", "alias": ["Kenshi Yonezu"]}]},
        {"id": 3, "name": "Lemon", "dt": 255500, "ar": [{"name": "米津玄師", "alias": ["Kenshi Yonezu"]}]},
    ]);
    assert_eq!(
        netease_pick(&songs, "Lemon", "Kenshi Yonezu", 255000),
        Some(3)
    );
    assert_eq!(netease_pick(&songs, "Lemon", "Kenshi Yonezu", 100000), None);
    assert_eq!(
        netease_pick(&songs, "Other Song", "Kenshi Yonezu", 255000),
        None
    );
    assert_eq!(netease_pick(&json!(null), "x", "y", 1000), None);
}

#[test]
fn netease_lyrics_are_timed_and_pure_music_is_skipped() {
    let v = json!({
        "lrc": {"lyric": "[00:01.00]夢ならばどれほどよかったでしょう\n[00:05.00]未だにあなたのことを夢にみる"},
        "romalrc": {"lyric": "[00:01.00]yume naraba\n[00:05.00]imada ni"}
    });
    let got = netease_lyrics(&v, 200_000);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].provider, Provider::NeteaseSynced);
    let plain = json!({"lrc": {"lyric": "no stamps here\nsecond line"}});
    assert_eq!(
        netease_lyrics(&plain, 0)[0].provider,
        Provider::NeteasePlain
    );
    let pure = json!({"lrc": {"lyric": "[00:00.00]纯音乐，请欣赏"}});
    assert!(netease_lyrics(&pure, 0).is_empty());
    assert!(netease_lyrics(&json!({}), 0).is_empty());
}

#[test]
fn provider_keys_are_unique_and_old_names_still_load() {
    let mut keys: Vec<_> = Provider::ALL.iter().map(|p| p.key()).collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), Provider::ALL.len());
    let old: Provider = serde_json::from_str("\"LrclibSynced\"").unwrap();
    assert_eq!(old, Provider::LrclibSynced);
}

#[test]
fn ttml_hides_the_romanization_and_translation_layers() {
    let ttml = r#"<tt xmlns:ttm="x"><body><div><p begin="1s" end="3s"><span begin="1s" end="2s">사랑</span><span begin="2s" end="3s">해</span><span ttm:role="x-roman">sarang hae</span><span ttm:role="x-translation">I love you</span></p></div></body></tt>"#;
    let got = parse_ttml(ttml);
    assert_eq!(got.lines[0].text, "사랑해");
}

#[test]
fn xml_attr_reads_quoted_values_like_the_old_regex() {
    let attrs = r#" begin="1.5s" ttm:agent="v1" end = "2s" data-begin="9s""#;
    assert_eq!(xml_attr(attrs, "begin").as_deref(), Some("1.5s"));
    assert_eq!(xml_attr(attrs, "agent").as_deref(), Some("v1"));
    assert_eq!(xml_attr(attrs, "end").as_deref(), Some("2s"));
    assert_eq!(xml_attr(attrs, "role"), None);
    assert_eq!(xml_attr(r#"x="a &amp; b""#, "x").as_deref(), Some("a & b"));
}

#[test]
fn partial_results_keep_synced_lyrics_only_in_provider_order() {
    let line = |start: i32, text: &str| Line {
        start,
        dur: 2000,
        text: text.into(),
        ..Default::default()
    };
    let one = |provider, text: &str| {
        Lyrics::new(
            provider,
            vec![line(1000, text), line(4000, "more")],
            None,
            vec![],
        )
        .into_iter()
        .collect::<Vec<_>>()
    };
    let mut results = Results::default();
    results.add(Found::Plain(
        3,
        "NetEase",
        Ok(one(Provider::NeteasePlain, "plain is never shown")),
    ));
    assert!(results.sources().is_empty());
    results.add(Found::Plain(
        3,
        "NetEase",
        Ok(one(Provider::NeteaseSynced, "from netease")),
    ));
    results.add(Found::Plain(
        2,
        "LRCLIB",
        Ok(one(Provider::LrclibSynced, "from lrclib")),
    ));
    let sources = results.sources();
    assert_eq!(sources.len(), 2);
    assert_eq!(sources[0].provider, Provider::LrclibSynced);
    assert_eq!(sources[1].provider, Provider::NeteaseSynced);
    assert!(results.all_ok);
    results.add(Found::Plain(1, "Unison", Err(anyhow::anyhow!("down"))));
    assert!(!results.all_ok);
}

#[test]
fn netease_json_credit_lines_become_text_and_are_dropped_from_plain_lyrics() {
    let credits = r#"{"t":-1,"c":[{"tx":"作词: "},{"tx":"someone"}]}"#;
    assert_eq!(netease_text(credits), "作词: someone");
    let timed = r#"{"t":65430,"c":[{"tx":"hello "},{"tx":"world"}]}"#;
    assert_eq!(netease_text(timed), "[01:05.43]hello world");
    assert_eq!(netease_text("plain line"), "plain line");

    let only_credits = json!({"lrc": {"lyric": format!("{credits}\n{credits}")}});
    assert!(netease_lyrics(&only_credits, 100_000).is_empty());
}

#[test]
fn leftover_json_lines_are_stripped_from_saved_lyrics() {
    let lines = vec![
        Line {
            text: r#"{"t":-1,"c":[{"tx":"作词: "}]}"#.into(),
            ..Default::default()
        },
        Line {
            text: "real words".into(),
            ..Default::default()
        },
    ];
    let mut set = LyricsSet {
        sources: Lyrics::new(Provider::NeteasePlain, lines, None, vec![])
            .into_iter()
            .collect(),
    };
    assert!(strip_json_lines(&mut set));
    assert_eq!(set.sources[0].lines.len(), 1);
}
