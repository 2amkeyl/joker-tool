use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use serde_json::Value;
use sha2::{Digest, Sha256};

const DIST: &str = "https://nodejs.org/dist";

const MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);

struct Build {
    key: &'static str,
    platform: &'static str,
}

#[cfg(target_arch = "x86_64")]
const BUILD: Option<Build> = Some(Build {
    key: "win-x64-zip",
    platform: "win-x64",
});
#[cfg(target_arch = "aarch64")]
const BUILD: Option<Build> = Some(Build {
    key: "win-arm64-zip",
    platform: "win-arm64",
});
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
const BUILD: Option<Build> = None;

const EXE: &str = "node.exe";

static FETCHING: AtomicBool = AtomicBool::new(false);

fn bin(data_dir: &Path) -> PathBuf {
    data_dir.join("node").join(EXE)
}

fn version_file(data_dir: &Path) -> PathBuf {
    data_dir.join("node").join("version")
}

fn replaced(data_dir: &Path) -> PathBuf {
    data_dir.join("node").join("node.old.exe")
}

pub fn installed(http: &reqwest::Client, data_dir: &Path) -> Option<PathBuf> {
    let bin = bin(data_dir);
    if !bin.is_file() {
        return None;
    }
    {
        let old = replaced(data_dir);
        if old.exists() {
            let _ = std::fs::remove_file(old);
        }
    }
    let checked = std::fs::metadata(version_file(data_dir))
        .and_then(|m| m.modified())
        .ok();
    if checked.is_none_or(|t| SystemTime::now().duration_since(t).unwrap_or_default() > MAX_AGE) {
        fetch_later(http, data_dir);
    }
    Some(bin)
}

pub fn fetch_later(http: &reqwest::Client, data_dir: &Path) {
    if BUILD.is_none() || FETCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    let (http, data_dir) = (http.clone(), data_dir.to_owned());
    tokio::spawn(async move {
        match fetch(&http, &data_dir).await {
            Ok(v) => log::info!("node: {v} ready"),
            Err(e) => log::warn!("node: couldn't fetch it: {e:#}"),
        }
        FETCHING.store(false, Ordering::SeqCst);
    });
}

async fn fetch(http: &reqwest::Client, data_dir: &Path) -> anyhow::Result<String> {
    let build = BUILD
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("no Node build for this platform"))?;
    let get = |url: String, secs: u64| async move {
        http.get(url)
            .timeout(Duration::from_secs(secs))
            .send()
            .await?
            .error_for_status()
    };
    let index: Value = get(format!("{DIST}/index.json"), 30).await?.json().await?;
    let version = newest_lts(&index, build.key)
        .ok_or_else(|| anyhow::anyhow!("no LTS release has {}", build.key))?;
    let dir = data_dir.join("node");
    let bin = bin(data_dir);
    let have = std::fs::read_to_string(version_file(data_dir)).unwrap_or_default();
    if have.trim() == version && bin.is_file() {
        std::fs::write(version_file(data_dir), &version)?;
        return Ok(version);
    }
    let file = archive_name(&version, build);
    let sums = get(format!("{DIST}/{version}/SHASUMS256.txt"), 30)
        .await?
        .text()
        .await?;
    let want =
        sha256_of(&sums, &file).ok_or_else(|| anyhow::anyhow!("{file} isn't in SHASUMS256.txt"))?;
    log::info!("node: downloading {file}");

    let bytes = get(format!("{DIST}/{version}/{file}"), 900)
        .await?
        .bytes()
        .await?;
    let got = format!("{:x}", Sha256::digest(&bytes));
    anyhow::ensure!(got == want, "{file}'s SHA-256 is {got}, not {want}");
    let node = tokio::task::spawn_blocking({
        let (version, platform) = (version.clone(), build.platform);
        move || extract(&bytes, &format!("node-{version}-{platform}"))
    })
    .await??;
    std::fs::create_dir_all(&dir)?;
    let tmp = bin.with_extension("part");
    std::fs::write(&tmp, &node)?;
    if bin.exists() {
        let old = replaced(data_dir);
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&bin, &old)?;
    }
    std::fs::rename(&tmp, &bin)?;
    std::fs::write(version_file(data_dir), &version)?;
    Ok(version)
}

fn newest_lts(index: &Value, key: &str) -> Option<String> {
    index
        .as_array()?
        .iter()
        .find(|r| {
            r["lts"].is_string()
                && r["files"]
                    .as_array()
                    .is_some_and(|f| f.iter().any(|f| f == key))
        })
        .and_then(|r| r["version"].as_str())
        .map(str::to_owned)
}

fn archive_name(version: &str, build: &Build) -> String {
    format!("node-{version}-{}.zip", build.platform)
}

fn sha256_of(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        l.split_once("  ")
            .filter(|(_, f)| f.trim() == file)
            .map(|(h, _)| h.trim().to_ascii_lowercase())
    })
}

fn extract(archive: &[u8], top: &str) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(archive))?;
    z.by_name(&format!("{top}/node.exe"))?
        .read_to_end(&mut out)?;
    anyhow::ensure!(
        out.len() > 10_000_000,
        "node binary looks truncated ({} bytes)",
        out.len()
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_newest_lts_with_this_build() {
        let index: Value = serde_json::json!([
            { "version": "v27.0.0", "lts": false, "files": ["win-x64-zip", "linux-x64"] },
            { "version": "v26.13.1", "lts": "Lithium", "files": ["linux-x64", "osx-arm64-tar"] },
            { "version": "v26.13.0", "lts": "Lithium", "files": ["win-x64-zip", "linux-x64"] },
        ]);
        assert_eq!(
            newest_lts(&index, "win-x64-zip").as_deref(),
            Some("v26.13.0")
        );
        assert_eq!(newest_lts(&index, "aix-ppc64"), None);
    }

    #[test]
    fn finds_a_files_sum() {
        let sums = "aec2514ea1  node-v26.13.1-darwin-arm64.tar.gz\nAB12  node-v26.13.1-win-x64.zip\nf5109  win-x64/node.exe\n";
        assert_eq!(
            sha256_of(sums, "node-v26.13.1-win-x64.zip").as_deref(),
            Some("ab12")
        );
        assert_eq!(sha256_of(sums, "node-v26.13.1-darwin-arm64.tar.xz"), None);

        assert_eq!(
            format!("{:x}", Sha256::digest(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn archive_names_match_nodejs_org() {
        let b = Build {
            key: "win-x64-zip",
            platform: "win-x64",
        };
        assert_eq!(archive_name("v26.13.1", &b), "node-v26.13.1-win-x64.zip");
    }

    #[test]
    #[ignore]
    fn node_fetch_into_the_data_folder() {
        let dir = std::env::temp_dir().join("Joker Tool-node-fetch-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let http = reqwest::Client::new();
            assert!(installed(&http, &dir).is_none());
            let t = std::time::Instant::now();
            let version = fetch(&http, &dir).await.unwrap();
            println!("fetched {version} in {:.1} s", t.elapsed().as_secs_f64());
            let node = installed(&http, &dir).expect("installed after the fetch");
            let out = std::process::Command::new(&node)
                .arg("--version")
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), version);

            let running = || {
                std::process::Command::new(&node)
                    .args(["-e", "setTimeout(() => {}, 120000)"])
                    .spawn()
                    .unwrap()
            };

            let old = SystemTime::now() - MAX_AGE - Duration::from_secs(60);
            std::fs::File::options()
                .write(true)
                .open(version_file(&dir))
                .unwrap()
                .set_modified(old)
                .unwrap();
            let mut song = running();
            let t = std::time::Instant::now();
            assert_eq!(fetch(&http, &dir).await.unwrap(), version);
            println!("checked again in {:.1} s", t.elapsed().as_secs_f64());
            let age = SystemTime::now()
                .duration_since(
                    std::fs::metadata(version_file(&dir))
                        .unwrap()
                        .modified()
                        .unwrap(),
                )
                .unwrap();
            assert!(age < Duration::from_secs(60), "not marked fresh");

            std::fs::write(version_file(&dir), "v0.0.0").unwrap();
            assert_eq!(fetch(&http, &dir).await.unwrap(), version);
            let out = std::process::Command::new(&node)
                .arg("--version")
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), version);
            let _ = song.kill();
            let _ = song.wait();

            installed(&http, &dir).unwrap();
            assert!(!replaced(&dir).exists(), "the replaced Node stays");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore]
    fn node_downloads_unpack() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let http = reqwest::Client::new();
            let index: Value = http
                .get(format!("{DIST}/index.json"))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            for build in [
                Build {
                    key: "win-x64-zip",
                    platform: "win-x64",
                },
                Build {
                    key: "win-arm64-zip",
                    platform: "win-arm64",
                },
            ] {
                let version = newest_lts(&index, build.key).unwrap();
                let file = archive_name(&version, &build);
                let sums = http
                    .get(format!("{DIST}/{version}/SHASUMS256.txt"))
                    .send()
                    .await
                    .unwrap()
                    .text()
                    .await
                    .unwrap();
                let bytes = http
                    .get(format!("{DIST}/{version}/{file}"))
                    .send()
                    .await
                    .unwrap()
                    .bytes()
                    .await
                    .unwrap();
                assert_eq!(
                    format!("{:x}", Sha256::digest(&bytes)),
                    sha256_of(&sums, &file).unwrap(),
                    "{file}"
                );
                let node = extract(&bytes, &format!("node-{version}-{}", build.platform)).unwrap();
                println!(
                    "{file}: {:.1} MB download, node {:.1} MB",
                    bytes.len() as f64 / 1e6,
                    node.len() as f64 / 1e6
                );
                {
                    let dir = std::env::temp_dir().join("Joker Tool-node-test");
                    std::fs::create_dir_all(&dir).unwrap();
                    let exe = dir.join("node.exe");
                    std::fs::write(&exe, &node).unwrap();
                    let out = std::process::Command::new(&exe)
                        .arg("--version")
                        .output()
                        .unwrap();
                    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), version);
                    let _ = std::fs::remove_dir_all(&dir);
                }
            }
        });
    }
}
