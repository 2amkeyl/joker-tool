use super::*;

fn used_ids() -> Vec<(String, String)> {
    fn walk(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs")
                && !p.ends_with("i18n.rs")
                && !p.ends_with("i18n/tests.rs")
            {
                let src = std::fs::read_to_string(&p).unwrap();
                for (i, _) in src.match_indices("tr!(") {
                    if src[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let Some(rest) = src[i + 4..].trim_start().strip_prefix('"') else {
                        continue;
                    };
                    let id = &rest[..rest.find('"').unwrap()];
                    out.push((id.to_owned(), p.display().to_string()));
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut out,
    );

    out.extend(crate::locale::LANGUAGES.iter().map(|l| {
        (
            format!("content-language-{}", l.0.to_ascii_lowercase()),
            "src/locale.rs".to_owned(),
        )
    }));
    out.extend(crate::locale::COUNTRIES.iter().map(|c| {
        (
            format!("content-country-{}", c.0.to_ascii_lowercase()),
            "src/locale.rs".to_owned(),
        )
    }));
    out
}

fn defined_ids(lang: &str) -> Vec<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("locales")
        .join(lang);
    let mut ids = Vec::new();
    for e in std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .flatten()
    {
        let src = std::fs::read_to_string(e.path()).unwrap();

        for line in src.lines() {
            if let Some((id, _)) = line.split_once(" =")
                && line.starts_with(|c: char| c.is_ascii_alphabetic())
            {
                ids.push(id.trim().to_owned());
            }
        }
    }
    ids
}

#[test]
fn every_id_used_is_in_english_and_every_english_id_is_used() {
    let used = used_ids();
    let english = defined_ids("en-US");
    let missing: Vec<_> = used
        .iter()
        .filter(|(id, _)| !english.contains(id))
        .collect();
    assert!(missing.is_empty(), "not in locales/en-US: {missing:?}");
    let unused: Vec<_> = english
        .iter()
        .filter(|id| !used.iter().any(|(u, _)| u == *id))
        .collect();
    assert!(
        unused.is_empty(),
        "in locales/en-US but not used: {unused:?}"
    );
    let mut seen = std::collections::HashSet::new();
    let twice: Vec<_> = english.iter().filter(|id| !seen.insert(*id)).collect();
    assert!(
        twice.is_empty(),
        "defined twice in locales/en-US: {twice:?}"
    );
}

#[test]
fn every_languages_files_read_as_written() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
    for lang in std::fs::read_dir(&root).unwrap().flatten() {
        for file in std::fs::read_dir(lang.path()).unwrap().flatten() {
            let src = std::fs::read_to_string(file.path()).unwrap();
            if let Err((_, errors)) = fluent_templates::fluent_bundle::FluentResource::try_new(src)
            {
                panic!("{}: {errors:?}", file.path().display());
            }
        }
    }
    assert_eq!(LOCALES.lookup(&english(), "settings-lyrics"), "Lyrics");
}

#[test]
fn interface_language_is_always_vietnamese() {
    assert_eq!(resolve(Some("en-US")), "vi-VN");
    assert_eq!(resolve(Some("ja-JP")), "vi-VN");
}

#[test]
fn english_fallback_and_vietnamese_locale_are_available() {
    assert_eq!(LOCALES.lookup(&english(), "settings-lyrics"), "Lyrics");
    let vi = fluent_templates::langid!("vi-VN");
    assert_eq!(LOCALES.lookup(&vi, "settings-lyrics"), "Lời bài hát");
}

#[test]
fn decimals_use_vietnamese_separator() {
    assert_eq!(decimal_in("vi", "1.5"), "1,5");
    assert_eq!(decimal_in("en", "1.5"), "1.5");
    assert_eq!(decimal_in("vi", "12"), "12");
}

#[test]
fn pseudo_is_longer_and_bracketed() {
    let p = pseudo("Keep on top");
    assert!(
        p.starts_with('[') && p.ends_with(']') && p.chars().count() > "Keep on top".len() + 4,
        "{p}"
    );
    assert!(!p.contains('K'));
}
