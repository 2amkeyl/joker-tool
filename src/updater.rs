use base64::Engine;
use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::time::Duration;

const REPO: &str = "2amkeyl/joker-tool";
const EXE_ASSET: &str = "JokerTool.exe";
const SIG_ASSET: &str = "JokerTool.exe.sig";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Base64 of the 32-byte Ed25519 public key that release builds are signed with
/// (generate the pair with `tools/gen_signing_key.py`). While this is empty, in-app installation is
/// refused and updates must be downloaded manually from the Releases page.
const UPDATE_PUBLIC_KEY: &str = "";

const MAX_EXE_BYTES: u64 = 150 * 1024 * 1024;
const MAX_SIG_BYTES: usize = 1024;

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub sig_url: Option<String>,
}

pub fn is_prerelease(v: &str) -> bool { v.trim_start_matches(['v', 'V']).contains('-') }

fn split_ver(s: &str) -> (Vec<u64>, Option<String>) {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let s = s.split('+').next().unwrap_or(s);
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p.to_string())),
        None => (s, None),
    };
    let nums = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect();
    (nums, pre)
}

fn cmp_pre(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut ia, mut ib) = (a.split('.'), b.split('.'));
    loop {
        match (ia.next(), ib.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let o = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(nx), Ok(ny)) => nx.cmp(&ny),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if o != Ordering::Equal { return o; }
            }
        }
    }
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    let ((mut a, pa), (mut b, pb)) = (split_ver(remote), split_ver(local));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    if a != b { return a > b; }
    match (pa, pb) {
        (None, None) => false,
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (Some(x), Some(y)) => cmp_pre(&x, &y) == std::cmp::Ordering::Greater,
    }
}

fn client(timeout: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("JokerTool-updater/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(timeout))
        .build()
        .map_err(|e| e.to_string())
}

pub async fn check() -> Result<Option<UpdateInfo>, String> {
    let want_pre = is_prerelease(CURRENT);
    let http = client(15)?;
    let url = if want_pre {
        format!("https://api.github.com/repos/{}/releases?per_page=20", REPO)
    } else {
        format!("https://api.github.com/repos/{}/releases/latest", REPO)
    };
    let resp = http.get(url).header("accept", "application/vnd.github+json").send().await.map_err(|e| format!("Không kết nối được GitHub: {}", e))?;
    if resp.status().as_u16() == 404 && !want_pre { return Ok(None); }
    if !resp.status().is_success() { return Err(format!("GitHub trả về mã {}", resp.status().as_u16())); }
    
    let body: Value = resp.json().await.map_err(|e| e.to_string())?;
    let releases: Vec<Value> = match body {
        Value::Array(a) => a,
        other => vec![other],
    };

    let mut best: Option<&Value> = None;
    for r in &releases {
        if r["draft"].as_bool().unwrap_or(false) { continue; }
        if !want_pre && r["prerelease"].as_bool().unwrap_or(false) { continue; }
        let tag = r["tag_name"].as_str().unwrap_or_default();
        if tag.is_empty() { continue; }
        let better = match best {
            None => true,
            Some(b) => is_newer(tag, b["tag_name"].as_str().unwrap_or_default()),
        };
        if better { best = Some(r); }
    }

    let Some(rel) = best else { return Ok(None) };
    let tag = rel["tag_name"].as_str().unwrap_or_default().to_string();
    if !is_newer(&tag, CURRENT) { return Ok(None); }
    
    let asset = rel["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"].as_str() == Some(EXE_ASSET)))
        .ok_or_else(|| format!("Bản {} chưa có file {}", tag, EXE_ASSET))?;
    let url = asset["browser_download_url"].as_str().ok_or("Thiếu link tải")?.to_string();
    let sig_url = rel["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"].as_str() == Some(SIG_ASSET)))
        .and_then(|x| x["browser_download_url"].as_str())
        .map(str::to_string);
    Ok(Some(UpdateInfo { version: tag, url, sig_url }))
}

/// The exact bytes that are signed. Binding the version stops a validly signed older build from being
/// re-labelled as a newer release; binding the hash stops a swapped file from reusing a signature.
/// Must match `signed_message` in tools/sign_release.py.
fn signed_message(version: &str, sha256_hex: &str) -> Vec<u8> {
    format!("joker-tool-update-v1\nversion={}\nsha256={}\n", version.trim().trim_start_matches(['v', 'V']), sha256_hex).into_bytes()
}

/// Checks that `exe` is the file the maintainer signed for `version`.
fn verify_release(public_key_b64: &str, version: &str, exe: &[u8], sig_b64: &str) -> Result<(), String> {
    let b64 = base64::engine::general_purpose::STANDARD;
    let key_bytes: [u8; 32] = b64
        .decode(public_key_b64.trim())
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or("Khoá công khai nhúng trong app không hợp lệ.")?;
    let key = VerifyingKey::from_bytes(&key_bytes).map_err(|_| "Khoá công khai nhúng trong app không hợp lệ.")?;
    let sig_bytes: [u8; 64] = b64
        .decode(sig_b64.trim())
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or("File chữ ký (.sig) không hợp lệ.")?;
    let sha256_hex: String = Sha256::digest(exe).iter().map(|b| format!("{:02x}", b)).collect();
    key.verify_strict(&signed_message(version, &sha256_hex), &Signature::from_bytes(&sig_bytes))
        .map_err(|_| "Chữ ký không khớp, đã huỷ cập nhật để an toàn.".to_string())
}

async fn fetch_limited(url: &str, limit: u64, timeout: u64) -> Result<Vec<u8>, String> {
    let resp = client(timeout)?.get(url).send().await.map_err(|e| format!("Tải thất bại: {}", e))?;
    if !resp.status().is_success() { return Err(format!("Tải thất bại (mã {})", resp.status().as_u16())); }
    if resp.content_length().is_some_and(|n| n > limit) { return Err("File tải về quá lớn, đã huỷ.".into()); }
    let bytes = resp.bytes().await.map_err(|e| format!("Tải thất bại: {}", e))?;
    if bytes.len() as u64 > limit { return Err("File tải về quá lớn, đã huỷ.".into()); }
    Ok(bytes.to_vec())
}

pub async fn download_and_install(info: &UpdateInfo) -> Result<(), String> {
    if UPDATE_PUBLIC_KEY.is_empty() {
        return Err("Cập nhật tự động đang tắt vì app chưa có khoá ký công khai. Hãy tải bản mới thủ công ở trang Releases.".into());
    }
    let Some(sig_url) = &info.sig_url else {
        return Err(format!("Bản {} chưa có chữ ký ({}), không cập nhật tự động.", info.version, SIG_ASSET));
    };

    let bytes = fetch_limited(&info.url, MAX_EXE_BYTES, 300).await?;
    if bytes.len() < 500_000 || &bytes[..2] != b"MZ" { return Err("File tải về không phải chương trình hợp lệ.".into()); }
    let sig = fetch_limited(sig_url, MAX_SIG_BYTES as u64, 30).await?;
    let sig = String::from_utf8(sig).map_err(|_| "File chữ ký (.sig) không hợp lệ.".to_string())?;
    verify_release(UPDATE_PUBLIC_KEY, &info.version, &bytes, &sig)?;

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let new_path = exe.with_extension("new");
    let old_path = exe.with_extension("old");
    std::fs::write(&new_path, &bytes).map_err(|e| format!("Không ghi được file mới: {}", e))?;
    let _ = std::fs::remove_file(&old_path);

    if let Err(e) = std::fs::rename(&exe, &old_path) {
        let _ = std::fs::remove_file(&new_path);
        return Err(format!("Không thay được file hiện tại: {}", e));
    }
    if let Err(e) = std::fs::rename(&new_path, &exe) {
        if let Err(rb_err) = std::fs::rename(&old_path, &exe) {
            return Err(format!("Thay file mới thất bại: {}. Rollback cũng thất bại: {}", e, rb_err));
        }
        return Err(format!("Không đặt được file mới (đã rollback): {}", e));
    }
    Ok(())
}

pub fn restart() -> ! {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--restarted").spawn();
    }
    std::process::exit(0);
}

pub fn cleanup_old() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("old"));
    }
}

#[cfg(test)]
mod tests {
    use super::{is_newer, verify_release};

    // Produced by tools/sign_release.py with a throw-away key (never a release key), so these
    // cases also prove the Python signer and the Rust verifier agree on the manifest format.
    const TEST_PUBLIC_KEY: &str = "8PWjsKs6d7a3mfbaIJIhoVME5Z+DVp5Kmioou/1S8ps=";
    const OTHER_PUBLIC_KEY: &str = "Y7uhtfXRrxzpYVSiGwrnxAW+xCrInZvuoCuyAhUaxSM=";
    const TEST_EXE: &[u8] = b"MZ joker-tool signed-update test payload";
    const TEST_SIG: &str = "E736Nv0PC66v6R2YLZw67voRgglXSX2XOqXu5w4vEblQNXWdCmnfvMrH/5Y+GB/oxvRb37Njn6EeRo1xwQhADQ==";

    #[test]
    fn accepts_the_signed_release() {
        assert!(verify_release(TEST_PUBLIC_KEY, "v2.0.1", TEST_EXE, TEST_SIG).is_ok());
        assert!(verify_release(TEST_PUBLIC_KEY, "2.0.1", TEST_EXE, &format!("{TEST_SIG}\n")).is_ok());
    }

    #[test]
    fn rejects_tampered_or_mislabelled_releases() {
        let mut swapped = TEST_EXE.to_vec();
        swapped[5] ^= 1;
        assert!(verify_release(TEST_PUBLIC_KEY, "2.0.1", &swapped, TEST_SIG).is_err());
        assert!(verify_release(TEST_PUBLIC_KEY, "2.0.2", TEST_EXE, TEST_SIG).is_err(), "version is part of the signature");
        assert!(verify_release(TEST_PUBLIC_KEY, "1.9.0", TEST_EXE, TEST_SIG).is_err(), "no relabelling as another version");
        assert!(verify_release(OTHER_PUBLIC_KEY, "2.0.1", TEST_EXE, TEST_SIG).is_err(), "a different key must not verify");
    }

    #[test]
    fn rejects_malformed_inputs() {
        assert!(verify_release("", "2.0.1", TEST_EXE, TEST_SIG).is_err());
        assert!(verify_release("not base64!", "2.0.1", TEST_EXE, TEST_SIG).is_err());
        assert!(verify_release(TEST_PUBLIC_KEY, "2.0.1", TEST_EXE, "").is_err());
        assert!(verify_release(TEST_PUBLIC_KEY, "2.0.1", TEST_EXE, "AAAA").is_err());
        let truncated = &TEST_SIG[..TEST_SIG.len() - 4];
        assert!(verify_release(TEST_PUBLIC_KEY, "2.0.1", TEST_EXE, truncated).is_err());
    }

    #[test]
    fn stable_ordering() {
        assert!(is_newer("v1.3.0", "1.2.0"));
        assert!(!is_newer("v1.2.0", "1.2.0"));
        assert!(is_newer("1.2.1", "1.2.0"));
        assert!(!is_newer("1.1.9", "1.2.0"));
    }

    #[test]
    fn prerelease_ordering() {
        assert!(!is_newer("v1.3.0-beta.1", "1.3.0"));
        assert!(is_newer("v1.3.0", "1.3.0-beta.1"));
        assert!(is_newer("v1.3.0-beta.2", "1.3.0-beta.1"));
        assert!(is_newer("v1.3.0-beta.10", "1.3.0-beta.2"));
        assert!(is_newer("v1.3.0-rc.1", "1.3.0-beta.9"));
        assert!(!is_newer("v1.3.0-beta.1", "1.3.0-beta.1"));
        assert!(is_newer("v1.3.0-beta.1", "1.2.0"));
        assert!(!is_newer("v1.2.9", "1.3.0-beta.1"));
    }
}