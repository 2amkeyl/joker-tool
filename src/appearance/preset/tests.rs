use super::*;

#[test]
fn themes_are_complete() {
    let mut ids = std::collections::HashSet::new();
    for (file, json) in FILES {
        let p: Preset = serde_json::from_str(json).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(p.id, *file, "{file}: id differs from the file name");
        assert!(ids.insert(p.id.clone()), "duplicate id {}", p.id);
        assert!(
            !p.name.is_empty()
                && !p.creators.is_empty()
                && !p.blurb.is_empty()
                && !p.source.is_empty(),
            "{file} lacks name/creators/blurb/source"
        );
        assert!(
            matches!(p.accent.as_str(), "cover" | "system") || hex(&p.accent).is_some(),
            "{file} accent {}",
            p.accent
        );
        for c in [&p.background.solid, &p.app.text_dim] {
            assert!(hex(c).is_some(), "{file}: bad colour {c}");
        }
        let l = &p.lyrics;
        assert!(
            l.font_rem.windows(2).all(|w| w[0][0] < w[1][0]),
            "{file}: font_rem out of order"
        );
        assert!(
            !l.font_rem.is_empty() || l.font_vw.is_some(),
            "{file}: no lyric size"
        );
        assert!(
            p.cover.spin_secs > 0.0 && l.rem > 0.0,
            "{file}: zero rem or spin"
        );
    }
    assert_eq!(all().len(), 1);
    assert_eq!(get("nope").id, DEFAULT_ID);
    assert_eq!(all()[0].id, DEFAULT_ID);
}

#[test]
fn themes_have_covers() {
    for p in all() {
        assert!(cover(&p.id).is_some(), "{} has no cover", p.id);
    }
}

#[test]
fn nothing_branches_on_a_theme() {
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut stack = vec![std::path::PathBuf::from(src)];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let path = e.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|x| x == "rs") && !path.ends_with("preset.rs")
                // This file names the things it looks for.
                && !path.ends_with("preset/tests.rs")
            {
                let text = std::fs::read_to_string(&path).unwrap();
                for (file, _) in FILES {
                    assert!(
                        !text.contains(&format!("id == \"{file}\"")),
                        "{} branches on the theme {file}",
                        path.display()
                    );
                }
                assert!(
                    !text.contains("has_light"),
                    "{} has a per-theme switch",
                    path.display()
                );
                assert!(
                    !text.contains("default_theme")
                        || path.parent().is_some_and(|d| d.ends_with("ui"))
                            && path.ends_with("mod.rs"),
                    "{} has a per-theme switch",
                    path.display()
                );
            }
        }
    }
}

#[test]
fn weight_keys_round_trip() {
    for w in Weight::ALL {
        assert!(Weight::from_key(w.key()) == Some(w));
        assert!(serde_json::from_str::<Weight>(&format!("\"{}\"", w.key())).ok() == Some(w));
    }
    assert!(Weight::from_key("").is_none());
}

#[test]
fn a_light_colour_is_derived_when_a_theme_has_none() {
    let l = derived_light(Color32::from_rgb(0, 0, 0));
    assert!(l.r() >= 243 && l.g() >= 243 && l.b() >= 243);
    assert_eq!(hex("#ff0000"), Some(Color32::from_rgb(255, 0, 0)));
}
