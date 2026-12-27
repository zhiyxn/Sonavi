use std::path::PathBuf;

use parking_lot::RwLock;
use reqwest::redirect::Policy as RedirectPolicy;
use reqwest::{Client, Proxy};
use url::Url;

use crate::models::{
    NetworkSettings, NetworkSettingsUpdateResult, PlaybackPolicyMode, PlaybackSeekMode,
    PlaybackStreamMode, ProxyMode, ProxyPolicy,
};

const DIRECT_PLAYBACK_TYPES: &[&str] = &[
    "audio/aac",
    "audio/flac",
    "audio/mp4",
    "audio/mpeg",
    "audio/ogg",
    "audio/wav",
    "audio/webm",
    "audio/x-flac",
    "audio/x-wav",
    "audio/alac",
    "audio/aiff",
    "audio/x-aiff",
];

#[derive(Debug, Clone)]
pub struct PlaybackPlan {
    pub stream_mode: PlaybackStreamMode,
    pub seek_mode: PlaybackSeekMode,
    pub reason: String,
    pub max_bit_rate: Option<u32>,
    pub fallback_to_transcode: bool,
}

pub fn normalize_manual_proxy(raw_url: &str) -> Result<String, String> {
    let parsed = Url::parse(raw_url.trim()).map_err(|_| "手动代理地址不是有效 URL。".to_string())?;
    let scheme = parsed.scheme();
    if !matches!(scheme, "http" | "https" | "socks" | "socks4" | "socks5") {
        return Err("手动代理仅支持 HTTP、HTTPS、SOCKS4 或 SOCKS5。".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("手动代理暂不接受 URL 内嵌账号或密码。".to_string());
    }
    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| "手动代理必须包含主机和端口，且不能包含路径。".to_string())?;
    let port = parsed
        .port()
        .ok_or_else(|| "手动代理必须包含主机和端口，且不能包含路径。".to_string())?;
    if parsed.path() != "/" && !parsed.path().is_empty() {
        return Err("手动代理必须包含主机和端口，且不能包含路径。".to_string());
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err("手动代理不能包含查询参数或片段。".to_string());
    }
    Ok(format!("{scheme}://{host}:{port}"))
}

fn validate_settings(raw: NetworkSettings) -> Result<NetworkSettings, String> {
    if !matches!(raw.playback.max_bit_rate, 128 | 192 | 256 | 320) {
        return Err("不支持的转码码率。".to_string());
    }
    let proxy = match raw.proxy.mode {
        ProxyMode::System => ProxyPolicy {
            mode: ProxyMode::System,
            manual_url: None,
        },
        ProxyMode::Direct => ProxyPolicy {
            mode: ProxyMode::Direct,
            manual_url: None,
        },
        ProxyMode::Manual => {
            let url = raw
                .proxy
                .manual_url
                .as_deref()
                .ok_or_else(|| "手动代理需要地址。".to_string())?;
            ProxyPolicy {
                mode: ProxyMode::Manual,
                manual_url: Some(normalize_manual_proxy(url)?),
            }
        }
    };
    Ok(NetworkSettings {
        playback: raw.playback,
        proxy,
    })
}

pub fn build_http_client(proxy: &ProxyPolicy) -> Result<Client, String> {
    let mut builder = Client::builder()
        .redirect(RedirectPolicy::none())
        .pool_max_idle_per_host(16)
        .user_agent(concat!("Sonavi/", env!("CARGO_PKG_VERSION")));

    match proxy.mode {
        ProxyMode::System => {
            // reqwest uses system/env proxy by default
        }
        ProxyMode::Direct => {
            builder = builder.no_proxy();
        }
        ProxyMode::Manual => {
            let raw = proxy
                .manual_url
                .as_deref()
                .ok_or_else(|| "手动代理需要地址。".to_string())?;
            let normalized = normalize_manual_proxy(raw)?;
            let proxy_cfg = Proxy::all(&normalized)
                .map_err(|_| "无法应用手动代理配置。".to_string())?;
            builder = builder.proxy(proxy_cfg);
        }
    }

    builder
        .build()
        .map_err(|e| format!("初始化网络客户端失败: {e}"))
}

struct NetworkState {
    settings: NetworkSettings,
    api_client: Client,
    cover_client: Client,
    audio_client: Client,
}

pub struct NetworkPolicyService {
    settings_path: PathBuf,
    state: RwLock<NetworkState>,
}

impl NetworkPolicyService {
    pub fn new(user_data_dir: PathBuf) -> Result<Self, String> {
        let settings_path = user_data_dir.join("network-settings.json");
        let loaded = std::fs::read_to_string(&settings_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<NetworkSettings>(&raw).ok())
            .and_then(|s| validate_settings(s).ok())
            .unwrap_or_default();
        let api_client = build_http_client(&loaded.proxy)?;
        let cover_client = build_http_client(&loaded.proxy)?;
        let audio_client = build_http_client(&loaded.proxy)?;
        Ok(Self {
            settings_path,
            state: RwLock::new(NetworkState {
                settings: loaded,
                api_client,
                cover_client,
                audio_client,
            }),
        })
    }

    pub fn get_settings(&self) -> NetworkSettings {
        self.state.read().settings.clone()
    }

    pub fn get_proxy_mode(&self) -> ProxyMode {
        self.state.read().settings.proxy.mode
    }

    /// Dedicated HTTP client pool for fast JSON API calls (ping, scrobble, search, lyrics, etc.)
    /// isolated from long-lived backpressured audio streams to avoid HTTP/2 connection starvation.
    pub fn http_client(&self) -> Client {
        self.state.read().api_client.clone()
    }

    /// Dedicated HTTP client pool for cover art fetches.
    pub fn cover_http_client(&self) -> Client {
        self.state.read().cover_client.clone()
    }

    /// Dedicated HTTP client pool for long-lived audio streaming.
    pub fn audio_http_client(&self) -> Client {
        self.state.read().audio_client.clone()
    }

    pub fn create_playback_plan(
        &self,
        content_type: Option<&str>,
        supports_transcode_offset: bool,
    ) -> PlaybackPlan {
        let playback = self.state.read().settings.playback.clone();
        match playback.mode {
            PlaybackPolicyMode::Original => PlaybackPlan {
                stream_mode: PlaybackStreamMode::Original,
                seek_mode: PlaybackSeekMode::Native,
                reason: "按设置请求原始音频，不进行转码。".to_string(),
                max_bit_rate: None,
                fallback_to_transcode: false,
            },
            PlaybackPolicyMode::Compatible => PlaybackPlan {
                stream_mode: PlaybackStreamMode::Transcode,
                seek_mode: if supports_transcode_offset {
                    PlaybackSeekMode::TranscodeOffset
                } else {
                    PlaybackSeekMode::Unavailable
                },
                reason: format!("请求 MP3 兼容转码，最高 {} kbps。", playback.max_bit_rate),
                max_bit_rate: Some(playback.max_bit_rate),
                fallback_to_transcode: false,
            },
            PlaybackPolicyMode::Automatic => {
                let normalized = content_type
                    .and_then(|ct| ct.split(';').next())
                    .map(|ct| ct.trim().to_ascii_lowercase());
                let supported_direct = normalized
                    .as_deref()
                    .map(|ct| DIRECT_PLAYBACK_TYPES.contains(&ct))
                    .unwrap_or(false);
                if !supported_direct {
                    PlaybackPlan {
                        stream_mode: PlaybackStreamMode::Transcode,
                        seek_mode: if supports_transcode_offset {
                            PlaybackSeekMode::TranscodeOffset
                        } else {
                            PlaybackSeekMode::Unavailable
                        },
                        reason: format!(
                            "自动策略未确认该格式可直接播放，使用 MP3 兼容转码，最高 {} kbps。",
                            playback.max_bit_rate
                        ),
                        max_bit_rate: Some(playback.max_bit_rate),
                        fallback_to_transcode: false,
                    }
                } else {
                    PlaybackPlan {
                        stream_mode: PlaybackStreamMode::Original,
                        seek_mode: PlaybackSeekMode::Native,
                        reason: "自动策略优先使用已知媒体类型的原始音频；解码失败时仅重试一次兼容转码。"
                            .to_string(),
                        max_bit_rate: Some(playback.max_bit_rate),
                        fallback_to_transcode: true,
                    }
                }
            }
        }
    }

    pub fn update(&self, raw: NetworkSettings) -> Result<NetworkSettingsUpdateResult, String> {
        let next = validate_settings(raw)?;
        let (connections_reset, playback_changed, next_clients) = {
            let guard = self.state.read();
            let prev = &guard.settings;
            let connections_reset = prev.proxy != next.proxy;
            let playback_changed = prev.playback != next.playback;
            let clients = if connections_reset {
                Some((
                    build_http_client(&next.proxy)?,
                    build_http_client(&next.proxy)?,
                    build_http_client(&next.proxy)?,
                ))
            } else {
                None
            };
            (connections_reset, playback_changed, clients)
        };

        self.persist(&next)?;

        let mut guard = self.state.write();
        guard.settings = next.clone();
        if let Some((api, cover, audio)) = next_clients {
            guard.api_client = api;
            guard.cover_client = cover;
            guard.audio_client = audio;
        }

        Ok(NetworkSettingsUpdateResult {
            settings: next,
            connections_reset,
            playback_changed,
        })
    }

    pub fn reset_connections(&self) {
        let mut guard = self.state.write();
        if let (Ok(api), Ok(cover), Ok(audio)) = (
            build_http_client(&guard.settings.proxy),
            build_http_client(&guard.settings.proxy),
            build_http_client(&guard.settings.proxy),
        ) {
            guard.api_client = api;
            guard.cover_client = cover;
            guard.audio_client = audio;
        }
    }

    fn persist(&self, settings: &NetworkSettings) -> Result<(), String> {
        if let Some(parent) = self.settings_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let temp = self
            .settings_path
            .with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        let content = format!(
            "{}\n",
            serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?
        );
        std::fs::write(&temp, content).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&temp, &self.settings_path).map_err(|e| {
            let _ = std::fs::remove_file(&temp);
            e.to_string()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn rejects_embedded_proxy_credentials_and_paths() {
        assert!(normalize_manual_proxy("http://user:pass@127.0.0.1:8080").is_err());
        assert!(normalize_manual_proxy("http://127.0.0.1:8080/path").is_err());
        assert_eq!(
            normalize_manual_proxy("socks5://127.0.0.1:1080").unwrap(),
            "socks5://127.0.0.1:1080"
        );
    }

    #[test]
    fn updates_settings_and_persists() {
        let dir = tempdir().unwrap();
        let service = NetworkPolicyService::new(dir.path().to_path_buf()).unwrap();
        let updated = service
            .update(NetworkSettings {
                playback: crate::models::PlaybackPolicy {
                    mode: PlaybackPolicyMode::Compatible,
                    max_bit_rate: 192,
                },
                proxy: ProxyPolicy {
                    mode: ProxyMode::Direct,
                    manual_url: None,
                },
            })
            .unwrap();
        assert!(updated.connections_reset);
        assert!(updated.playback_changed);
        let reloaded = NetworkPolicyService::new(dir.path().to_path_buf()).unwrap();
        assert_eq!(reloaded.get_proxy_mode(), ProxyMode::Direct);
    }
}
