use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use serde_json::Value;
use sha2::{Digest, Sha256};

const BIN: &str = "yt-dlp.exe";
#[cfg(not(target_arch = "aarch64"))]
const ASSET: &str = "yt-dlp.exe";
#[cfg(target_arch = "aarch64")]
const ASSET: &str = "yt-dlp_arm64.exe";

const REPO: &str = "yt-dlp/yt-dlp";

const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

const QJS: &str = "qjs.exe";
#[cfg(target_arch = "x86")]
const QJS_ASSET: &str = "qjs-windows-x86.exe";
#[cfg(not(target_arch = "x86"))]
const QJS_ASSET: &str = "qjs-windows-x86_64.exe";

const QJS_REPO: &str = "quickjs-ng/quickjs";

const QJS_MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    File,
    SafariHls,
}

pub struct Stream {
    pub url: String,
    pub size: u64,
    pub duration_ms: u64,
    pub user_agent: String,
}

async fn ensure(
    http: &reqwest::Client,
    data_dir: &Path,
    name: &str,
    repo: &str,
    asset: &str,
    max_age: Duration,
) -> anyhow::Result<PathBuf> {
    let bin = data_dir.join(name);
    let fresh = std::fs::metadata(&bin)
        .and_then(|m| m.modified())
        .is_ok_and(|t| SystemTime::now().duration_since(t).unwrap_or_default() < max_age);
    if fresh {
        return Ok(bin);
    }
    match fetch(http, &bin, repo, asset).await {
        Err(e) if bin.is_file() => {
            log::warn!("couldn't fetch a newer {name}, using the one here: {e:#}")
        }
        r => r?,
    }
    Ok(bin)
}

async fn fetch(http: &reqwest::Client, bin: &Path, repo: &str, asset: &str) -> anyhow::Result<()> {
    let get = |url: String, secs: u64| async move {
        http.get(url)
            .timeout(Duration::from_secs(secs))
            .send()
            .await?
            .error_for_status()
    };
    let release: Value = github_api(
        http,
        &format!("https://api.github.com/repos/{repo}/releases/latest"),
    )
    .await?
    .json()
    .await?;
    let (url, want) = download_of(&release, asset)
        .ok_or_else(|| anyhow::anyhow!("{repo}'s latest release has no {asset} with a SHA-256"))?;
    log::info!("downloading {asset}");
    let bytes = get(url, 120).await?.bytes().await?;
    let got = format!("{:x}", Sha256::digest(&bytes));
    anyhow::ensure!(got == want, "{asset}'s SHA-256 is {got}, not {want}");
    let tmp = bin.with_extension("part");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, bin)?;
    Ok(())
}

fn download_of(release: &Value, asset: &str) -> Option<(String, String)> {
    let a = release["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"] == asset)?;
    Some((
        a["browser_download_url"].as_str()?.to_owned(),
        asset_sha256(a)?,
    ))
}

fn asset_sha256(asset: &Value) -> Option<String> {
    asset["digest"]
        .as_str()?
        .strip_prefix("sha256:")
        .map(str::to_ascii_lowercase)
}

async fn github_api(http: &reqwest::Client, url: &str) -> anyhow::Result<reqwest::Response> {
    const TOKEN_VAR: &str = "YTM_GITHUB_TOKEN";
    let token = std::env::var(TOKEN_VAR)
        .ok()
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty() && url.starts_with("https://api.github.com/"));
    let mut request = http.get(url).timeout(Duration::from_secs(60));
    if let Some(token) = &token {
        request = request.bearer_auth(token);
    }
    let response = request.send().await?;
    let status = response.status();
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        anyhow::bail!("GitHub rate limit reached while looking up yt-dlp or QuickJS");
    }
    if status == reqwest::StatusCode::UNAUTHORIZED && token.is_some() {
        anyhow::bail!("GitHub didn't accept the token in {TOKEN_VAR}");
    }
    if status == reqwest::StatusCode::FORBIDDEN {
        let body = response.text().await.unwrap_or_default();
        if body.to_ascii_lowercase().contains("rate limit") {
            anyhow::bail!("GitHub rate limit reached while looking up yt-dlp or QuickJS");
        }
        anyhow::bail!("{status} from {url}: {body}");
    }
    Ok(response.error_for_status()?)
}

fn has_runtime() -> bool {
    let exe = |name: &str| format!("{name}.exe");
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path)
        .any(|dir| ["node", "deno"].iter().any(|n| dir.join(exe(n)).is_file()))
}

pub async fn resolve(
    http: &reqwest::Client,
    data_dir: &Path,
    video_id: &str,
    format: Format,
) -> anyhow::Result<Stream> {
    let bin = ensure(http, data_dir, BIN, REPO, ASSET, MAX_AGE).await?;

    let runtime = if has_runtime() {
        None
    } else if let Some(node) = crate::node::installed(http, data_dir) {
        Some(format!("node:{}", node.display()))
    } else {
        crate::node::fetch_later(http, data_dir);
        match ensure(http, data_dir, QJS, QJS_REPO, QJS_ASSET, QJS_MAX_AGE).await {
            Ok(p) => Some(format!("quickjs:{}", p.display())),
            Err(e) => {
                log::warn!("no Node or Deno, and QuickJS couldn't be fetched: {e:#}");
                None
            }
        }
    };
    let video_id = video_id.to_owned();
    let mut s =
        tokio::task::spawn_blocking(move || run(&bin, runtime.as_deref(), &video_id, format))
            .await??;

    if format == Format::File && s.size == 0 {
        let head = http
            .head(&s.url)
            .header("User-Agent", &s.user_agent)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(reqwest::Error::without_url)?;

        let len = head
            .headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
        s.size = len
            .filter(|&n| n > 0)
            .ok_or_else(|| anyhow::anyhow!("unknown stream size"))?;
    }
    Ok(s)
}

fn run(
    bin: &Path,
    runtime: Option<&str>,
    video_id: &str,
    format: Format,
) -> anyhow::Result<Stream> {
    let mut cmd = Command::new(bin);
    let selector = match format {
        Format::File => "140/bestaudio[ext=m4a]",
        Format::SafariHls => {
            cmd.args(["--extractor-args", "youtube:player_client=web_safari"]);

            "worst[protocol^=m3u8][acodec=mp4a.40.2]"
        }
    };

    cmd.args([
        "--js-runtimes",
        "node",
        "--no-playlist",
        "--no-cache-dir",
        "--color",
        "never",
        "-f",
        selector,
        "-j",
    ])
    .args(runtime.into_iter().flat_map(|r| ["--js-runtimes", r]))
    .args(crate::proxy::ytdlp_args())
    .arg(format!("https://music.youtube.com/watch?v={video_id}"));
    crate::proxy::ytdlp_env(&mut cmd);
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let child = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    let (pid, done) = (
        child.id(),
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
    );
    let watch = done.clone();
    std::thread::spawn(move || {
        for _ in 0..90 {
            std::thread::sleep(Duration::from_secs(1));
            if watch.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
        }
        log::warn!("yt-dlp took too long; stopping it");
        {
            use std::os::windows::process::CommandExt;
            let mut kill = Command::new("taskkill");
            kill.args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            kill.creation_flags(0x0800_0000);
            let _ = kill.status();
        }
    });
    let out = child.wait_with_output();
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    let out = out?;
    let err = String::from_utf8_lossy(&out.stderr);

    for w in warnings(&err) {
        log::info!("yt-dlp: {w}");
    }
    if !out.status.success() {
        let line = error(&err);

        if line.contains("Requested format is not available") && runtime.is_none() && !has_runtime()
        {
            anyhow::bail!("this song needs Node.js (nodejs.org) installed to play");
        }
        anyhow::bail!("{}", line.trim());
    }
    let v: Value = serde_json::from_slice(&out.stdout)?;

    Ok(Stream {
        url: v["url"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("yt-dlp returned no URL"))?
            .to_owned(),
        size: v["filesize"].as_u64().unwrap_or(0),
        duration_ms: v["duration"].as_f64().map_or(0, |d| (d * 1000.0) as u64),
        user_agent: v["http_headers"]["User-Agent"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    })
}

fn error(stderr: &str) -> &str {
    stderr
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix("ERROR: "))
        .unwrap_or("yt-dlp failed")
}

const TOLD: [&str; 11] = [
    "The provided YouTube account cookies are no longer valid",
    "Login with password is not supported",
    "No supported JavaScript runtime could be found",
    "n challenge solving failed",
    "Signature solving failed",
    "require a GVS PO Token which was not provided",
    "Unable to fetch GVS PO Token",
    "but missing Data Sync ID for account",
    "formats have been skipped as they are DRM protected",
    "formats have been skipped as they are missing a URL",
    "formats are possibly damaged",
];

fn warnings(stderr: &str) -> Vec<String> {
    let all = stderr.lines().filter_map(|l| l.strip_prefix("WARNING: "));
    let (mut out, mut others) = (Vec::new(), 0);
    for w in all {
        match TOLD.iter().find(|t| w.contains(*t)) {
            Some(t) => out.push(format!("…{t}…")),
            None => others += 1,
        }
    }
    if others > 0 {
        out.push(format!(
            "{others} other warning(s), not shown: they can quote a secret"
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_warnings_are_picked_out_of_stderr() {
        let stderr = "[youtube] Extracting URL\nWARNING: [youtube] The provided YouTube account cookies are no longer valid.\nERROR: [youtube] x: Video unavailable\n";
        assert_eq!(
            warnings(stderr),
            ["…The provided YouTube account cookies are no longer valid…"]
        );
        assert!(warnings("").is_empty());
        let challenge = "WARNING: [youtube] abc: n challenge solving failed: Some formats may be missing. Ensure you have a supported JavaScript runtime\n";
        assert_eq!(warnings(challenge), ["…n challenge solving failed…"]);

        let netrc = "WARNING: [youtube] parsing .netrc: bad follower token 'n challenge solving failed secret' (/home/u/.netrc, line 3)\n";
        assert_eq!(warnings(netrc), ["…n challenge solving failed…"]);

        let secrets = concat!(
            "WARNING: skipping cookie file entry due to invalid length 8: '.youtube.com\\tTRUE\\t/\\tTRUE\\t0\\tSAPISID\\tsecret\\n'\n",
            "WARNING: [youtube] Invalid po_token configuration format. Expected \"CLIENT.CONTEXT+PO_TOKEN\", got \"x=\"&pot=secret\"\n",
            "secret\"\n",
            "WARNING: [youtube] parsing .netrc: bad follower token 'pa\\'!ss\"secret' (/home/u/.netrc, line 3)\n",
            "WARNING: [youtube] Malformed storyboard 1: 48#27#100#10#10#0#default#rs$secret\n",
        );
        assert_eq!(
            warnings(secrets),
            ["4 other warning(s), not shown: they can quote a secret"]
        );

        assert_eq!(error(stderr), "[youtube] x: Video unavailable");
        assert_eq!(
            error("WARNING: parsing .netrc: bad follower token 'ERROR secret'\n"),
            "yt-dlp failed"
        );
    }

    #[test]
    fn a_release_says_where_its_asset_is_and_its_hash() {
        let release = serde_json::json!({ "assets": [
            { "name": "yt-dlp", "browser_download_url": "https://example.com/yt-dlp", "digest": "sha256:11" },
            { "name": "yt-dlp_linux", "browser_download_url": "https://example.com/yt-dlp_linux", "digest": "sha256:AB12" },
            { "name": "yt-dlp_macos", "browser_download_url": "https://example.com/yt-dlp_macos", "digest": null },
        ] });
        assert_eq!(
            download_of(&release, "yt-dlp_linux"),
            Some((
                "https://example.com/yt-dlp_linux".to_owned(),
                "ab12".to_owned()
            ))
        );

        assert_eq!(download_of(&release, "yt-dlp_macos"), None);
        assert_eq!(download_of(&release, "yt-dlp.exe"), None);
    }

    #[test]
    #[ignore]
    fn ytdlp_and_quickjs_fetch() {
        let dir = std::env::temp_dir().join("Joker Tool-ytdlp-fetch-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let http = reqwest::Client::builder()
                .user_agent("Joker Tool")
                .build()
                .unwrap();
            for (name, repo, asset, flag) in [
                (BIN, REPO, ASSET, "--version"),
                (QJS, QJS_REPO, QJS_ASSET, "--help"),
            ] {
                let bin = ensure(&http, &dir, name, repo, asset, MAX_AGE)
                    .await
                    .unwrap();
                let out = std::process::Command::new(&bin).arg(flag).output().unwrap();
                println!(
                    "{name}: {}",
                    String::from_utf8_lossy(&out.stdout)
                        .lines()
                        .next()
                        .unwrap_or_default()
                );
                assert!(!out.stdout.is_empty(), "{name} didn't run");
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
