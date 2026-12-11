const SERVICE: &str = "joker-tool-discord";
const LEGACY_SERVICE: &str = "keyl-music-discord";

fn entry(account: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, account)
        .map_err(|_| crate::tr!("joker-keyring-open-error").to_owned())
}

pub fn load(account: &str) -> Result<String, String> {
    match entry(account)?.get_password() {
        Ok(secret) => Ok(secret),
        Err(keyring::Error::NoEntry) => migrate_legacy(account),
        Err(_) => Err(crate::tr!("joker-keyring-read-error").to_owned()),
    }
}

fn migrate_legacy(account: &str) -> Result<String, String> {
    let Ok(old) = keyring::Entry::new(LEGACY_SERVICE, account) else {
        return Ok(String::new());
    };
    let Ok(secret) = old.get_password() else {
        return Ok(String::new());
    };
    entry(account)?
        .set_password(&secret)
        .map_err(|_| crate::tr!("joker-keyring-save-error").to_owned())?;
    let _ = old.delete_credential();
    Ok(secret)
}

pub fn save(account: &str, secret: &str) -> Result<(), String> {
    entry(account)?
        .set_password(secret)
        .map_err(|_| crate::tr!("joker-keyring-save-error").to_owned())
}

pub fn delete(account: &str) -> Result<(), String> {
    if let Ok(old) = keyring::Entry::new(LEGACY_SERVICE, account) {
        let _ = old.delete_credential();
    }
    match entry(account)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(crate::tr!("joker-keyring-delete-error").to_owned()),
    }
}

pub fn normalize(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_matches(|c| matches!(c, '"' | '\'' | '`' | '\u{201c}' | '\u{201d}'));
    let cleaned: String = trimmed
        .chars()
        .filter(|c| {
            !c.is_whitespace()
                && !c.is_control()
                && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}')
        })
        .collect();
    if cleaned.is_empty() || !cleaned.chars().all(|c| c.is_ascii_graphic()) {
        return None;
    }
    Some(cleaned)
}

pub fn redact(text: &str, token: &str) -> String {
    if token.is_empty() {
        text.to_owned()
    } else {
        text.replace(token, "[REDACTED]")
    }
}

#[cfg(test)]
mod tests {
    use super::{normalize, redact};

    #[test]
    fn normalize_strips_pasted_noise_but_keeps_the_token() {
        assert_eq!(
            normalize("  abc.DEF-123_x\r\n").as_deref(),
            Some("abc.DEF-123_x")
        );
        assert_eq!(normalize("\"abc.def\"").as_deref(), Some("abc.def"));
        assert_eq!(
            normalize("abc\u{200b}.def\u{feff}").as_deref(),
            Some("abc.def")
        );
        assert_eq!(normalize("abc def").as_deref(), Some("abcdef"));
    }

    #[test]
    fn normalize_rejects_empty_and_non_ascii_values() {
        assert_eq!(normalize("   "), None);
        assert_eq!(normalize("\"\""), None);
        assert_eq!(normalize("tôken"), None);
    }

    #[test]
    fn token_is_removed_from_activity_text() {
        assert_eq!(
            redact("failed with secret-token", "secret-token"),
            "failed with [REDACTED]"
        );
    }

    #[test]
    fn empty_token_does_not_change_text() {
        assert_eq!(redact("ordinary status", ""), "ordinary status");
    }
}
