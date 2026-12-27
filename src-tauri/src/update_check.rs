use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde::Deserialize;

use crate::models::UpdateCheckResult;
use crate::network::NetworkPolicyService;

pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/zhiyxn/Sonavi/releases?per_page=20";
pub const RELEASES_PAGE_URL: &str = "https://github.com/zhiyxn/Sonavi/releases";
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedVersion {
    major: u64,
    minor: u64,
    patch: u64,
    rc: Option<u64>,
}

impl Ord for ParsedVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.rc, other.rc) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => a.cmp(&b),
            })
    }
}

impl PartialOrd for ParsedVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn parse_version(raw: &str) -> Option<ParsedVersion> {
    let trimmed = raw.strip_prefix('v').unwrap_or(raw);
    let (core, rc_part) = match trimmed.split_once("-rc.") {
        Some((c, r)) => (c, Some(r)),
        None => (trimmed, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let rc = match rc_part {
        Some(r) => Some(r.parse::<u64>().ok()?),
        None => None,
    };
    Some(ParsedVersion {
        major,
        minor,
        patch,
        rc,
    })
}

pub fn get_update_artifact_name(version: &str) -> Option<String> {
    parse_version(version)?;
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    return Some(format!("Sonavi-{version}-win-x64.exe"));
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    return Some(format!("Sonavi-{version}-mac-x64.dmg"));
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    return Some(format!("Sonavi-{version}-mac-arm64.dmg"));
    #[cfg(not(any(
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64")
    )))]
    return None;
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    state: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

async fn fetch_releases(
    request: reqwest::RequestBuilder,
    deadline: Duration,
) -> Result<Vec<u8>, String> {
    use futures_util::StreamExt;
    tokio::time::timeout(deadline, async {
        let response = request.send().await.map_err(|_| "更新服务暂时不可用。")?;
        let json = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.to_ascii_lowercase().contains("application/json"));
        if !response.status().is_success() || !json {
            return Err("更新服务暂时不可用。".to_string());
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_RESPONSE_BYTES as u64)
        {
            return Err("更新响应超过大小限制。".to_string());
        }
        let mut stream = response.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| "读取更新响应失败。")?;
            if chunk.len() > MAX_RESPONSE_BYTES - bytes.len() {
                return Err("更新响应超过大小限制。".to_string());
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    })
    .await
    .map_err(|_| "更新检查超时。".to_string())?
}

pub struct UpdateCheckService {
    network_policy: Arc<NetworkPolicyService>,
    last_download_url: Mutex<Option<String>>,
}

impl UpdateCheckService {
    pub fn new(network_policy: Arc<NetworkPolicyService>) -> Self {
        Self {
            network_policy,
            last_download_url: Mutex::new(None),
        }
    }

    pub fn get_download_url(&self) -> Option<String> {
        self.last_download_url.lock().clone()
    }

    pub async fn check(&self, current_version: &str) -> Result<UpdateCheckResult, String> {
        *self.last_download_url.lock() = None;
        let current = parse_version(current_version)
            .ok_or_else(|| "当前应用版本格式不受支持。".to_string())?;
        let client = self.network_policy.http_client();
        let request = client
            .get(RELEASES_API_URL)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        let bytes = fetch_releases(request, Duration::from_secs(10)).await?;
        let releases: Vec<GithubRelease> =
            serde_json::from_slice(&bytes).map_err(|_| "更新响应格式无效。".to_string())?;

        let mut best: Option<(ParsedVersion, String, String, bool)> = None;
        for release in releases {
            if release.draft || (current.rc.is_none() && release.prerelease) {
                continue;
            }
            let Some(ver) = parse_version(&release.tag_name) else {
                continue;
            };
            if ver.rc.is_some() != release.prerelease {
                continue;
            }
            if ver <= current {
                continue;
            }
            let is_newer = best.as_ref().map(|b| ver > b.0).unwrap_or(true);
            if is_newer {
                let label = release
                    .tag_name
                    .strip_prefix('v')
                    .unwrap_or(&release.tag_name)
                    .to_string();
                let artifact = get_update_artifact_name(&label);
                let uploaded: HashSet<&str> = release
                    .assets
                    .iter()
                    .filter(|a| a.state == "uploaded")
                    .map(|a| a.name.as_str())
                    .collect();
                let download_available = artifact
                    .as_deref()
                    .map(|name| uploaded.contains(name))
                    .unwrap_or(false);
                best = Some((ver, label, release.tag_name, download_available));
            }
        }

        let Some((_, label, tag, download_available)) = best else {
            return Ok(UpdateCheckResult::UpToDate);
        };
        if download_available {
            if let Some(artifact) = get_update_artifact_name(&label) {
                *self.last_download_url.lock() =
                    Some(format!("{RELEASES_PAGE_URL}/download/{tag}/{artifact}"));
            }
        }
        Ok(UpdateCheckResult::Available {
            version: label,
            download_available,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn bounds_chunked_and_stalled_release_bodies() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        for oversized in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let request = client.get(format!("http://{}/", listener.local_addr().unwrap()));
            let server = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let _ = socket.read(&mut [0u8; 1024]).await.unwrap();
                socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n1\r\n[\r\n").await.unwrap();
                if oversized {
                    socket.write_all(b"100000\r\n").await.unwrap();
                    let _ = socket.write_all(&vec![b' '; MAX_RESPONSE_BYTES]).await;
                    let _ = socket.write_all(b"\r\n").await;
                }
                std::future::pending::<()>().await;
            });
            let timeout = if oversized {
                Duration::from_secs(5)
            } else {
                Duration::from_millis(300)
            };
            let error = fetch_releases(request, timeout).await.unwrap_err();
            server.abort();
            assert_eq!(
                error,
                if oversized {
                    "更新响应超过大小限制。"
                } else {
                    "更新检查超时。"
                }
            );
        }
    }

    #[test]
    fn compares_rc_and_stable_versions() {
        let rc8 = parse_version("0.1.0-rc.8").unwrap();
        let rc9 = parse_version("v0.1.0-rc.9").unwrap();
        let stable = parse_version("v0.1.0").unwrap();
        assert!(rc9 > rc8);
        assert!(stable > rc9);
    }
}
