use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::backend::Backend;

const LATEST: &str = "https://api.github.com/repos/2amkeyl/joker-tool/releases/latest";

const DOWNLOAD_PREFIX: &str = "https://github.com/2amkeyl/joker-tool/releases/download/";
const MIN_INSTALLER_BYTES: usize = 1_000_000;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available {
        version: String,
        url: String,
    },
    Downloading(String),

    Launched,
    Failed(String),
}

#[derive(Clone, Default)]
pub struct Updater {
    status: Arc<Mutex<Status>>,
}

impl Updater {
    pub fn status(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn set(&self, ctx: &egui::Context, status: Status) {
        if let Ok(mut slot) = self.status.lock() {
            *slot = status;
        }
        ctx.request_repaint();
    }

    fn busy(&self) -> bool {
        matches!(
            self.status(),
            Status::Checking | Status::Downloading(_) | Status::Launched
        )
    }

    pub fn check(&self, backend: &Backend, ctx: &egui::Context, quiet: bool) {
        if self.busy() {
            return;
        }
        self.set(ctx, Status::Checking);
        let (this, ctx) = (self.clone(), ctx.clone());
        backend.spawn(async move {
            let status = match latest_release().await {
                Ok((version, url)) if is_newer(&version, &crate::version::build_version()) => {
                    Status::Available { version, url }
                }
                Ok(_) => Status::UpToDate,
                Err(error) => {
                    log::warn!("update check: {error:#}");
                    if quiet {
                        Status::Idle
                    } else {
                        Status::Failed(error.to_string())
                    }
                }
            };
            this.set(&ctx, status);
        });
    }

    pub fn install(&self, backend: &Backend, ctx: &egui::Context) {
        let Status::Available { version, url } = self.status() else {
            return;
        };
        self.set(ctx, Status::Downloading(version.clone()));
        let (this, ctx) = (self.clone(), ctx.clone());
        backend.spawn(async move {
            let status = match download_and_run(&version, &url).await {
                Ok(()) => Status::Launched,
                Err(error) => {
                    log::warn!("update install: {error:#}");
                    Status::Failed(error.to_string())
                }
            };
            this.set(&ctx, status);
        });
    }
}

async fn latest_release() -> anyhow::Result<(String, String)> {
    let client = reqwest::Client::builder()
        .user_agent(format!("JokerTool/{}", crate::version::build_version()))
        .timeout(std::time::Duration::from_secs(15))
        .build()?;
    let release: Value = client
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    parse_release(&release)
}

fn parse_release(release: &Value) -> anyhow::Result<(String, String)> {
    let tag = release
        .get("tag_name")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("release has no tag"))?;
    let installer = release
        .get("assets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|asset| asset.get("browser_download_url")?.as_str())
        .find(|url| url.to_ascii_lowercase().ends_with("setup.exe"))
        .ok_or_else(|| anyhow::anyhow!("release has no installer"))?;
    Ok((
        tag.trim_start_matches(['v', 'V']).to_owned(),
        installer.to_owned(),
    ))
}

async fn download_and_run(version: &str, url: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        url.starts_with(DOWNLOAD_PREFIX),
        "unexpected download address"
    );
    let client = reqwest::Client::builder()
        .user_agent(format!("JokerTool/{}", crate::version::build_version()))
        .timeout(std::time::Duration::from_secs(600))
        .build()?;
    let bytes = client
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    anyhow::ensure!(
        bytes.len() >= MIN_INSTALLER_BYTES,
        "the download is incomplete"
    );
    let path = std::env::temp_dir().join(format!("JokerTool-Setup-{version}.exe"));
    tokio::fs::write(&path, &bytes).await?;
    std::process::Command::new(&path).spawn()?;
    Ok(())
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    let parts = |version: &str| -> Vec<u64> {
        version
            .trim_start_matches(['v', 'V'])
            .split(['-', '+'])
            .next()
            .unwrap_or_default()
            .split('.')
            .map(|part| part.parse().unwrap_or(0))
            .collect()
    };
    let (mut a, mut b) = (parts(latest), parts(current));
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a > b
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn compares_versions_numerically() {
        assert!(is_newer("4.0.1", "4.0.0"));
        assert!(is_newer("4.10.0", "4.9.9"));
        assert!(is_newer("v5.0", "4.9.9"));
        assert!(!is_newer("4.0.0", "4.0.0"));
        assert!(!is_newer("4.0.0", "4.0.1"));
        assert!(!is_newer("4.0.0-beta", "4.0.0"));
    }

    #[test]
    fn reads_the_installer_from_a_release() {
        let release = json!({
            "tag_name": "v4.1.0",
            "assets": [
                {"browser_download_url": "https://github.com/2amkeyl/joker-tool/releases/download/v4.1.0/notes.txt"},
                {"browser_download_url": "https://github.com/2amkeyl/joker-tool/releases/download/v4.1.0/JokerTool-Setup.exe"}
            ]
        });
        let (version, url) = parse_release(&release).unwrap();
        assert_eq!(version, "4.1.0");
        assert!(url.ends_with("JokerTool-Setup.exe"));
        assert!(parse_release(&json!({"tag_name": "v1"})).is_err());
    }
}
