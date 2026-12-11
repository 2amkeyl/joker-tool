use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use fluent_templates::fluent_bundle::FluentValue;
use fluent_templates::{LanguageIdentifier, Loader};

fluent_templates::static_loader! {
    static LOCALES = {
        locales: "./locales",
        fallback_language: "en-US",

        customise: |bundle| bundle.set_use_isolating(false),
    };
}

pub struct Language {
    pub locale: &'static str,
    pub lyrics: &'static str,
}

const fn language(locale: &'static str, lyrics: &'static str) -> Language {
    Language { locale, lyrics }
}

pub const LANGUAGES: &[Language] = &[
    language("en-US", "en"),
    language("es-ES", "es"),
    language("de-DE", "de"),
    language("ja-JP", "ja"),
    language("fr-FR", "fr"),
    language("pt-BR", "pt"),
    language("pt-PT", "pt-PT"),
    language("ru-RU", "ru"),
    language("it-IT", "it"),
    language("nl-NL", "nl"),
    language("pl-PL", "pl"),
    language("uk-UA", "uk"),
    language("tr-TR", "tr"),
    language("ar", "ar"),
    language("hi-IN", "hi"),
    language("id-ID", "id"),
    language("vi-VN", "vi"),
    language("th-TH", "th"),
    language("ko-KR", "ko"),
    language("zh-CN", "zh-CN"),
    language("zh-TW", "zh-TW"),
];

const PSEUDO: &str = "YTM_PSEUDO_LOCALE";

struct Active {
    lang: LanguageIdentifier,
    pseudo: bool,
}

static ACTIVE: OnceLock<Active> = OnceLock::new();

pub fn init(_picked: Option<&str>) {
    let lang = "vi-VN";
    log::info!("language: {lang}");
    let _ = ACTIVE.set(Active {
        lang: lang.parse().unwrap_or_else(|_| english()),
        pseudo: std::env::var_os(PSEUDO).is_some(),
    });
}

fn english() -> LanguageIdentifier {
    fluent_templates::langid!("en-US")
}

fn active() -> &'static Active {
    ACTIVE.get_or_init(|| Active {
        lang: "vi-VN".parse().unwrap_or_else(|_| english()),
        pseudo: false,
    })
}

pub fn current() -> String {
    active().lang.to_string()
}

pub fn rtl() -> bool {
    matches!(
        active().lang.language.as_str(),
        "ar" | "fa" | "he" | "ur" | "ps" | "sd" | "ug" | "ckb" | "dv" | "yi"
    )
}

pub fn decimal(n: &str) -> String {
    decimal_in(active().lang.language.as_str(), n)
}

fn decimal_in(language: &str, n: &str) -> String {
    if matches!(
        language,
        "de" | "es" | "fr" | "id" | "it" | "nl" | "pl" | "pt" | "ru" | "tr" | "uk" | "vi"
    ) {
        n.replace('.', ",")
    } else {
        n.to_owned()
    }
}

pub fn name(lang: &str) -> String {
    let id: LanguageIdentifier = lang.parse().unwrap_or_else(|_| english());
    LOCALES.lookup(&id, "language-name")
}

pub fn lyrics_name(code: &str) -> Cow<'_, str> {
    LANGUAGES
        .iter()
        .find(|lang| lang.lyrics == code)
        .map_or(Cow::Borrowed(code), |lang| Cow::Owned(name(lang.locale)))
}

pub fn content_language_name(code: &str) -> String {
    shown(LOCALES.lookup(
        &active().lang,
        &format!("content-language-{}", code.to_ascii_lowercase()),
    ))
}

pub fn country_name(code: &str) -> String {
    shown(LOCALES.lookup(
        &active().lang,
        &format!("content-country-{}", code.to_ascii_lowercase()),
    ))
}

pub fn text(id: &'static str) -> &'static str {
    static KEPT: Mutex<Option<HashMap<&'static str, &'static str>>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let kept = kept.get_or_insert_with(HashMap::new);
    if let Some(t) = kept.get(id) {
        return t;
    }
    let t: &'static str = Box::leak(shown(LOCALES.lookup(&active().lang, id)).into_boxed_str());
    kept.insert(id, t);
    t
}

pub fn format(id: &'static str, args: &[(&'static str, FluentValue<'_>)]) -> String {
    let args: HashMap<Cow<'static, str>, FluentValue> = args
        .iter()
        .map(|(k, v)| (Cow::Borrowed(*k), v.clone()))
        .collect();
    shown(LOCALES.lookup_with_args(&active().lang, id, &args))
}

pub fn arg<'a>(v: impl Into<FluentValue<'a>>) -> FluentValue<'a> {
    v.into()
}

fn shown(t: String) -> String {
    if active().pseudo { pseudo(&t) } else { t }
}

fn pseudo(t: &str) -> String {
    const FROM: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    const TO: &str = "ȧƀçđéƒĝĥîĵķĺɱñŏƥǫŕšţûṽŵẋýžÅƁÇĐÉƑĜĤÎĴĶĹṀÑÖƤǪŔŠŢÛṼŴẊÝŽ";
    let body: String = t
        .chars()
        .map(|c| FROM.find(c).and_then(|i| TO.chars().nth(i)).unwrap_or(c))
        .collect();
    let pad = "~".repeat((t.chars().count() * 2 / 5).max(1));
    format!("[{body} {pad}]")
}

#[macro_export]
macro_rules! tr {
    ($id:literal) => {
        $crate::i18n::text($id)
    };
    ($id:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::i18n::format($id, &[$((stringify!($name), $crate::i18n::arg($value))),+])
    };
}

#[cfg(test)]
pub fn resolve(_picked: Option<&str>) -> &'static str {
    "vi-VN"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used_ids() -> Vec<(String, String)> {
        fn walk(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("i18n.rs") {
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
            .filter(|id| *id != "language-name" && !used.iter().any(|(u, _)| u == *id))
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
                if let Err((_, errors)) =
                    fluent_templates::fluent_bundle::FluentResource::try_new(src)
                {
                    panic!("{}: {errors:?}", file.path().display());
                }
            }
        }
        assert_eq!(LOCALES.lookup(&english(), "settings-lyrics"), "Lyrics");
    }

    #[test]
    fn offered_lyric_languages_have_unique_codes() {
        use std::collections::HashSet;
        let mut locales = HashSet::new();
        let mut lyrics = HashSet::new();
        for language in LANGUAGES {
            assert!(
                locales.insert(language.locale),
                "duplicate locale {}",
                language.locale
            );
            assert!(
                lyrics.insert(language.lyrics),
                "duplicate lyrics code {}",
                language.lyrics
            );
            assert!(!lyrics_name(language.lyrics).is_empty());
        }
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
}
