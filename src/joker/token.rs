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

/// Moves a token saved under the old service name to the current one.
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

/// Normalizes a token pasted from a browser or password manager. Discord's
/// Authorization value must not contain surrounding quotes, a Bearer prefix,
/// or clipboard line breaks. Internal whitespace is removed as well.
pub fn normalize(secret: &str) -> String {
    let mut value = secret
        .trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .trim()
        .to_owned();
    if value
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("Bearer "))
    {
        value = value[7..].trim().to_owned();
    }
    value = value
        .trim_matches(|c| c == '"' || c == '\'')
        .trim()
        .to_owned();
    value.retain(|c| !c.is_ascii_whitespace());
    value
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
    fn pasted_token_is_normalized() {
        assert_eq!(normalize("  Bearer \"abc.def.ghi\"\r\n"), "abc.def.ghi");
        assert_eq!(normalize("ab c\ndef"), "abcdef");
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
