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
mod tests;
