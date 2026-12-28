use std::time::{Duration, Instant};

use md5::{Digest, Md5};
use rand::RngCore;
use reqwest::Client;
use serde::Deserialize;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::diagnostics::{DiagnosticRecordInput, NetworkDiagnosticRecorder};
use crate::models::{
    LyricLine, LyricsPayload, LyricsVariant, MusicFolderSummary, PlaylistSummary, ProxyMode,
    ServerInfo,
};

pub const SUBSONIC_PROTOCOL_VERSION: &str = "1.16.1";
pub const SUBSONIC_CLIENT_NAME: &str = "Sonavi";

const RESPONSE_TIMEOUT_MS: u64 = 12_000;
const LARGE_SEARCH3_TIMEOUT_MS: u64 = 25_000;
const SCROBBLE_RESPONSE_TIMEOUT_MS: u64 = 20_000;
const ARTISTS_RESPONSE_TIMEOUT_MS: u64 = 45_000;
const PLAYLISTS_RESPONSE_TIMEOUT_MS: u64 = 45_000;
const DEFAULT_MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const LARGE_SEARCH3_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const LARGE_LIBRARY_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

fn default_timeout_ms(endpoint: &str) -> u64 {
    match endpoint {
        "getArtists" => ARTISTS_RESPONSE_TIMEOUT_MS,
        "getPlaylists" | "getPlaylist" => PLAYLISTS_RESPONSE_TIMEOUT_MS,
        "scrobble" => SCROBBLE_RESPONSE_TIMEOUT_MS,
        _ => RESPONSE_TIMEOUT_MS,
    }
}

fn default_max_response_bytes(endpoint: &str) -> usize {
    match endpoint {
        "getArtists" | "getPlaylists" | "getPlaylist" => LARGE_LIBRARY_RESPONSE_BYTES,
        _ => DEFAULT_MAX_RESPONSE_BYTES,
    }
}

#[derive(Debug, Clone)]
pub struct ConnectionFailure {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl ConnectionFailure {
    pub fn new(code: impl Into<String>, message: impl Into<String>, retryable: bool) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            retryable,
        }
    }
}

pub fn normalize_server_url(
    input: &str,
    allow_insecure_http: bool,
) -> Result<String, ConnectionFailure> {
    let mut parsed = Url::parse(input.trim())
        .map_err(|_| ConnectionFailure::new("invalid-input", "服务器地址不是有效 URL。", false))?;
    match parsed.scheme() {
        "https" => {}
        "http" => {
            if !allow_insecure_http {
                return Err(ConnectionFailure::new(
                    "insecure-http",
                    "HTTP 不会加密凭据，请明确允许后再连接。",
                    false,
                ));
            }
        }
        _ => {
            return Err(ConnectionFailure::new(
                "invalid-input",
                "服务器地址只支持 HTTPS 或 HTTP。",
                false,
            ));
        }
    }

    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(ConnectionFailure::new(
            "invalid-input",
            "服务器地址不能包含账号、查询参数或片段。",
            false,
        ));
    }

    let trimmed_path = parsed.path().trim_end_matches('/');
    let next_path = trimmed_path
        .strip_suffix("/rest")
        .unwrap_or(trimmed_path)
        .to_string();
    parsed.set_path(&next_path);

    Ok(parsed.as_str().trim_end_matches('/').to_string())
}

pub fn create_authentication_token(password: &str, salt: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(password.as_bytes());
    hasher.update(salt.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn generate_salt() -> String {
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub fn build_endpoint_url(
    base_url: &str,
    endpoint: &str,
    username: &str,
    password: &str,
    params: &[(&str, String)],
) -> Result<Url, ConnectionFailure> {
    let mut url = Url::parse(base_url)
        .map_err(|_| ConnectionFailure::new("invalid-input", "服务器地址不是有效 URL。", false))?;
    let base_path = url.path().trim_end_matches('/');
    url.set_path(&format!("{base_path}/rest/{endpoint}.view"));

    let salt = generate_salt();
    let token = create_authentication_token(password, &salt);

    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("u", username);
        pairs.append_pair("t", &token);
        pairs.append_pair("s", &salt);
        pairs.append_pair("v", SUBSONIC_PROTOCOL_VERSION);
        pairs.append_pair("c", SUBSONIC_CLIENT_NAME);
        pairs.append_pair("f", "json");
        for (key, value) in params {
            pairs.append_pair(key, value);
        }
    }

    Ok(url)
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum StringOrNumber {
    Str(String),
    Int(i64),
    Uint(u64),
    Float(f64),
}

impl StringOrNumber {
    fn into_string(self) -> String {
        match self {
            Self::Str(s) => s,
            Self::Int(n) => n.to_string(),
            Self::Uint(n) => n.to_string(),
            Self::Float(f) => f.to_string(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct SubsonicEnvelope {
    #[serde(rename = "subsonic-response")]
    subsonic_response: SubsonicResponse,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicResponse {
    status: String,
    version: String,
    #[serde(rename = "type")]
    server_type: Option<String>,
    server_version: Option<String>,
    open_subsonic: Option<bool>,
    error: Option<SubsonicError>,
    open_subsonic_extensions: Option<Vec<SubsonicExtension>>,
    music_folders: Option<SubsonicMusicFolders>,
    album_list2: Option<SubsonicAlbumList2>,
    album: Option<SubsonicAlbumDetail>,
    song: Option<SubsonicTrack>,
    artists: Option<SubsonicArtists>,
    artist: Option<SubsonicArtistDetail>,
    search_result3: Option<SubsonicSearchResult3>,
    starred2: Option<SubsonicStarred2>,
    playlists: Option<SubsonicPlaylists>,
    playlist: Option<SubsonicPlaylistDetail>,
    lyrics_list: Option<SubsonicLyricsList>,
    lyrics: Option<SubsonicLegacyLyrics>,
}

#[derive(Debug, Deserialize)]
struct SubsonicError {
    code: i32,
}

#[derive(Debug, Deserialize)]
struct SubsonicExtension {
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicMusicFolders {
    #[serde(default)]
    music_folder: Vec<SubsonicMusicFolder>,
}

#[derive(Debug, Deserialize)]
struct SubsonicMusicFolder {
    id: StringOrNumber,
    name: String,
}

#[derive(Debug, Deserialize)]
struct SubsonicAlbumList2 {
    #[serde(default)]
    album: Vec<SubsonicAlbum>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicAlbum {
    id: StringOrNumber,
    name: String,
    artist: Option<String>,
    year: Option<i32>,
    song_count: Option<u32>,
    duration: Option<f64>,
    cover_art: Option<StringOrNumber>,
    starred: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicAlbumDetail {
    id: StringOrNumber,
    name: String,
    artist: Option<String>,
    year: Option<i32>,
    song_count: Option<u32>,
    duration: Option<f64>,
    cover_art: Option<StringOrNumber>,
    starred: Option<String>,
    #[serde(default)]
    song: Vec<SubsonicTrack>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicTrack {
    id: StringOrNumber,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    duration: Option<f64>,
    track: Option<u32>,
    disc_number: Option<u32>,
    content_type: Option<String>,
    cover_art: Option<StringOrNumber>,
    starred: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicArtist {
    id: StringOrNumber,
    name: String,
    album_count: Option<u32>,
    cover_art: Option<StringOrNumber>,
    starred: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SubsonicArtists {
    #[serde(default)]
    index: Vec<SubsonicArtistIndex>,
}

#[derive(Debug, Deserialize)]
struct SubsonicArtistIndex {
    name: String,
    #[serde(default)]
    artist: Vec<SubsonicArtist>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicArtistDetail {
    id: StringOrNumber,
    name: String,
    album_count: Option<u32>,
    cover_art: Option<StringOrNumber>,
    starred: Option<String>,
    #[serde(default)]
    album: Vec<SubsonicAlbum>,
}

#[derive(Debug, Deserialize)]
struct SubsonicSearchResult3 {
    #[serde(default)]
    artist: Vec<SubsonicArtist>,
    #[serde(default)]
    album: Vec<SubsonicAlbum>,
    #[serde(default)]
    song: Vec<SubsonicTrack>,
}

#[derive(Debug, Deserialize)]
struct SubsonicStarred2 {
    #[serde(default)]
    artist: Vec<SubsonicArtist>,
    #[serde(default)]
    album: Vec<SubsonicAlbum>,
    #[serde(default)]
    song: Vec<SubsonicTrack>,
}

#[derive(Debug, Deserialize)]
struct SubsonicPlaylists {
    #[serde(default)]
    playlist: Vec<SubsonicPlaylist>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicPlaylist {
    id: StringOrNumber,
    name: String,
    owner: Option<String>,
    public: Option<bool>,
    song_count: Option<u32>,
    duration: Option<f64>,
    comment: Option<String>,
    created: Option<String>,
    changed: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicPlaylistDetail {
    id: StringOrNumber,
    name: String,
    owner: Option<String>,
    public: Option<bool>,
    song_count: Option<u32>,
    duration: Option<f64>,
    comment: Option<String>,
    created: Option<String>,
    changed: Option<String>,
    #[serde(default)]
    entry: Vec<SubsonicTrack>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicLyricsList {
    #[serde(default)]
    structured_lyrics: Vec<SubsonicStructuredLyrics>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicStructuredLyrics {
    display_artist: Option<String>,
    display_title: Option<String>,
    lang: Option<String>,
    #[serde(default)]
    offset: i64,
    synced: bool,
    #[serde(default)]
    line: Vec<SubsonicLyricLine>,
}

#[derive(Debug, Deserialize)]
struct SubsonicLyricLine {
    start: Option<u64>,
    value: String,
}

#[derive(Debug, Deserialize)]
struct SubsonicLegacyLyrics {
    artist: Option<String>,
    title: Option<String>,
    #[serde(default)]
    value: String,
}

#[derive(Debug, Clone)]
pub struct RawAlbum {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub year: Option<i32>,
    pub song_count: u32,
    pub duration: f64,
    pub cover_art_id: Option<String>,
    pub starred: bool,
}

#[derive(Debug, Clone)]
pub struct RawTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub content_type: Option<String>,
    pub cover_art_id: Option<String>,
    pub starred: bool,
}

#[derive(Debug, Clone)]
pub struct RawArtist {
    pub id: String,
    pub name: String,
    pub album_count: u32,
    pub cover_art_id: Option<String>,
    pub starred: bool,
}

#[derive(Debug, Clone)]
pub struct RawArtistIndex {
    pub name: String,
    pub artists: Vec<RawArtist>,
}

#[derive(Debug, Clone)]
pub struct RawArtistDetail {
    pub artist: RawArtist,
    pub albums: Vec<RawAlbum>,
}

#[derive(Debug, Clone)]
pub struct RawAlbumDetail {
    pub album: RawAlbum,
    pub tracks: Vec<RawTrack>,
}

#[derive(Debug, Clone)]
pub struct RawSearch3 {
    pub artists: Vec<RawArtist>,
    pub albums: Vec<RawAlbum>,
    pub tracks: Vec<RawTrack>,
}

#[derive(Debug, Clone)]
pub struct RawPlaylistDetail {
    pub summary: PlaylistSummary,
    pub tracks: Vec<RawTrack>,
}

#[derive(Debug, Clone)]
pub struct Search3Params {
    pub query: String,
    pub artist_offset: u32,
    pub album_offset: u32,
    pub track_offset: u32,
    pub artist_count: u32,
    pub album_count: u32,
    pub track_count: u32,
}

fn non_empty_cover_art(raw: Option<StringOrNumber>) -> Option<String> {
    raw.map(StringOrNumber::into_string)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn non_empty_cover_art_ref(raw: Option<&StringOrNumber>) -> Option<String> {
    raw.map(|c| match c {
        StringOrNumber::Str(s) => s.clone(),
        StringOrNumber::Int(n) => n.to_string(),
        StringOrNumber::Uint(n) => n.to_string(),
        StringOrNumber::Float(f) => f.to_string(),
    })
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty())
}

fn map_album(raw: SubsonicAlbum) -> RawAlbum {
    RawAlbum {
        id: raw.id.into_string(),
        name: raw.name,
        artist: raw.artist.unwrap_or_else(|| "未知艺术家".to_string()),
        year: raw.year,
        song_count: raw.song_count.unwrap_or(0),
        duration: raw.duration.unwrap_or(0.0).max(0.0),
        cover_art_id: non_empty_cover_art(raw.cover_art),
        starred: raw.starred.is_some(),
    }
}

fn map_track(raw: SubsonicTrack) -> RawTrack {
    RawTrack {
        id: raw.id.into_string(),
        title: raw.title,
        artist: raw.artist.unwrap_or_else(|| "未知艺术家".to_string()),
        album: raw.album.unwrap_or_else(|| "未知专辑".to_string()),
        duration: raw.duration.unwrap_or(0.0).max(0.0),
        track: raw.track.filter(|&v| v > 0),
        disc: raw.disc_number.filter(|&v| v > 0),
        content_type: raw.content_type,
        cover_art_id: non_empty_cover_art(raw.cover_art),
        starred: raw.starred.is_some(),
    }
}

fn map_artist(raw: SubsonicArtist) -> RawArtist {
    RawArtist {
        id: raw.id.into_string(),
        name: raw.name,
        album_count: raw.album_count.unwrap_or(0),
        cover_art_id: non_empty_cover_art(raw.cover_art),
        starred: raw.starred.is_some(),
    }
}

fn map_playlist(raw: SubsonicPlaylist) -> PlaylistSummary {
    PlaylistSummary {
        id: raw.id.into_string(),
        name: raw.name,
        owner: raw.owner.unwrap_or_default(),
        public: raw.public.unwrap_or(false),
        song_count: raw.song_count.unwrap_or(0),
        duration: raw.duration.unwrap_or(0.0).max(0.0),
        comment: raw.comment,
        created: raw.created,
        changed: raw.changed,
    }
}

fn map_protocol_error(error: Option<SubsonicError>) -> ConnectionFailure {
    match error.map(|e| e.code) {
        Some(40 | 44) => {
            ConnectionFailure::new("authentication", "用户名、密码或 API 凭据不正确。", false)
        }
        Some(41..=43) => ConnectionFailure::new(
            "authentication-method",
            "服务器不支持 Sonavi 使用的安全认证方式。",
            false,
        ),
        Some(50) => ConnectionFailure::new("permission", "当前账号无权执行此操作。", false),
        Some(20 | 30) => ConnectionFailure::new(
            "protocol-version",
            "客户端与服务器的 Subsonic 协议版本不兼容。",
            false,
        ),
        _ => ConnectionFailure::new("server-response", "服务器报告 Subsonic 请求失败。", false),
    }
}

fn can_degrade_capability_probe(err: &ConnectionFailure) -> bool {
    matches!(
        err.code.as_str(),
        "http-authentication"
            | "http-forbidden"
            | "server-response"
            | "unexpected-content"
            | "invalid-response"
    )
}

fn classify_reqwest_error(err: &reqwest::Error) -> (ConnectionFailure, &'static str) {
    let text = err.to_string().to_ascii_lowercase();
    if err.is_timeout() {
        return (
            ConnectionFailure::new("timeout", "服务器响应超时，请检查地址与网络。", true),
            "timeout",
        );
    }
    if text.contains("dns") || text.contains("failed to lookup address") {
        return (
            ConnectionFailure::new("dns", "无法解析服务器域名。", true),
            "network",
        );
    }
    if text.contains("connection refused") {
        return (
            ConnectionFailure::new("connection-refused", "服务器拒绝连接，请检查地址和端口。", true),
            "network",
        );
    }
    if text.contains("certificate") || text.contains("tls") || text.contains("ssl") {
        return (
            ConnectionFailure::new(
                "tls-certificate",
                "TLS 证书验证失败，Sonavi 不会绕过证书检查。",
                false,
            ),
            "certificate",
        );
    }
    (
        ConnectionFailure::new("network", "无法连接服务器，请检查网络与服务器地址。", true),
        "network",
    )
}

pub struct OpenSubsonicClient;

impl OpenSubsonicClient {
    #[allow(clippy::too_many_arguments)]
    async fn request(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        endpoint: &str,
        base_url: &str,
        username: &str,
        password: &str,
        params: &[(&str, String)],
        cancel: Option<CancellationToken>,
        request_context: Option<String>,
        attempt: Option<u32>,
    ) -> Result<SubsonicResponse, ConnectionFailure> {
        Self::request_with_limits(
            client,
            diagnostics,
            proxy_mode,
            endpoint,
            base_url,
            username,
            password,
            params,
            cancel,
            request_context,
            attempt,
            None,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn request_with_limits(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        endpoint: &str,
        base_url: &str,
        username: &str,
        password: &str,
        params: &[(&str, String)],
        cancel: Option<CancellationToken>,
        request_context: Option<String>,
        attempt: Option<u32>,
        timeout_override_ms: Option<u64>,
        max_bytes_override: Option<usize>,
    ) -> Result<SubsonicResponse, ConnectionFailure> {
        let url = build_endpoint_url(base_url, endpoint, username, password, params)?;
        let timeout_ms = timeout_override_ms.unwrap_or_else(|| default_timeout_ms(endpoint));
        let max_bytes =
            max_bytes_override.unwrap_or_else(|| default_max_response_bytes(endpoint));

        let started = Instant::now();
        let send_fut = client.get(url).header("Accept", "application/json").send();

        let response = tokio::select! {
            _ = async {
                if let Some(ref token) = cancel {
                    token.cancelled().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {
                diagnostics.record(DiagnosticRecordInput {
                    stage: "api".to_string(),
                    proxy_mode,
                    operation: Some(endpoint.to_string()),
                    request_context,
                    attempt,
                    event: None,
                    status: None,
                    content_type: None,
                    response_headers_ms: None,
                    response_bytes: None,
                    queue_ms: None,
                    upstream_ms: None,
                    error_category: "cancelled".to_string(),
                    error_name: Some("AbortError".to_string()),
                    error_detail: None,
                    duration_ms: started.elapsed().as_millis() as u64,
                });
                return Err(ConnectionFailure::new("timeout", "请求已取消。", true));
            }
            res = tokio::time::timeout(Duration::from_millis(timeout_ms), send_fut) => {
                match res {
                    Ok(Ok(resp)) => resp,
                    Ok(Err(err)) => {
                        let (failure, category) = classify_reqwest_error(&err);
                        diagnostics.record(DiagnosticRecordInput {
                            stage: "api".to_string(),
                            proxy_mode,
                            operation: Some(endpoint.to_string()),
                            request_context,
                            attempt,
                            event: None,
                            status: None,
                            content_type: None,
                            response_headers_ms: None,
                            response_bytes: None,
                            queue_ms: None,
                            upstream_ms: None,
                            error_category: category.to_string(),
                            error_name: Some("NetworkError".to_string()),
                            error_detail: Some(err.to_string()),
                            duration_ms: started.elapsed().as_millis() as u64,
                        });
                        return Err(failure);
                    }
                    Err(_) => {
                        diagnostics.record(DiagnosticRecordInput {
                            stage: "api".to_string(),
                            proxy_mode,
                            operation: Some(endpoint.to_string()),
                            request_context,
                            attempt,
                            event: None,
                            status: None,
                            content_type: None,
                            response_headers_ms: None,
                            response_bytes: None,
                            queue_ms: None,
                            upstream_ms: None,
                            error_category: "timeout".to_string(),
                            error_name: Some("TimeoutError".to_string()),
                            error_detail: Some("request headers timed out".to_string()),
                            duration_ms: started.elapsed().as_millis() as u64,
                        });
                        return Err(ConnectionFailure::new(
                            "timeout",
                            "服务器响应超时，请检查地址与网络。",
                            true,
                        ));
                    }
                }
            }
        };

        let headers_ms = started.elapsed().as_millis() as u64;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let cf_mitigated = response
            .headers()
            .get("cf-mitigated")
            .and_then(|v| v.to_str().ok())
            .map(|v| v.eq_ignore_ascii_case("challenge"))
            .unwrap_or(false);

        // Read bounded response body with remaining timeout
        let remaining_ms = timeout_ms.saturating_sub(headers_ms).max(100);
        let mut body_buf = Vec::new();
        let mut stream = response.bytes_stream();
        use futures_util::StreamExt;

        let read_result = tokio::time::timeout(Duration::from_millis(remaining_ms), async {
            while let Some(chunk_res) = stream.next().await {
                if let Some(ref token) = cancel {
                    if token.is_cancelled() {
                        return Err("cancelled");
                    }
                }
                let chunk = chunk_res.map_err(|_| "stream")?;
                if body_buf.len() + chunk.len() > max_bytes {
                    return Err("too-large");
                }
                body_buf.extend_from_slice(&chunk);
            }
            Ok(())
        })
        .await;

        match read_result {
            Ok(Ok(())) => {}
            Ok(Err("cancelled")) => {
                diagnostics.record(DiagnosticRecordInput {
                    stage: "api".to_string(),
                    proxy_mode,
                    operation: Some(endpoint.to_string()),
                    request_context,
                    attempt,
                    event: None,
                    status: Some(status),
                    content_type: (!content_type.is_empty()).then_some(content_type),
                    response_headers_ms: Some(headers_ms),
                    response_bytes: Some(body_buf.len() as u64),
                    queue_ms: None,
                    upstream_ms: None,
                    error_category: "cancelled".to_string(),
                    error_name: Some("AbortError".to_string()),
                    error_detail: None,
                    duration_ms: started.elapsed().as_millis() as u64,
                });
                return Err(ConnectionFailure::new("timeout", "请求已取消。", true));
            }
            Ok(Err("too-large")) => {
                diagnostics.record(DiagnosticRecordInput {
                    stage: "api".to_string(),
                    proxy_mode,
                    operation: Some(endpoint.to_string()),
                    request_context,
                    attempt,
                    event: None,
                    status: Some(status),
                    content_type: (!content_type.is_empty()).then_some(content_type),
                    response_headers_ms: Some(headers_ms),
                    response_bytes: Some(body_buf.len() as u64),
                    queue_ms: None,
                    upstream_ms: None,
                    error_category: "unexpected-content".to_string(),
                    error_name: Some("ResponseLimitError".to_string()),
                    error_detail: None,
                    duration_ms: started.elapsed().as_millis() as u64,
                });
                return Err(ConnectionFailure::new(
                    "response-too-large",
                    "服务器响应超过安全大小限制。",
                    false,
                ));
            }
            Ok(Err(_)) => {
                diagnostics.record(DiagnosticRecordInput {
                    stage: "api".to_string(),
                    proxy_mode,
                    operation: Some(endpoint.to_string()),
                    request_context,
                    attempt,
                    event: None,
                    status: Some(status),
                    content_type: (!content_type.is_empty()).then_some(content_type),
                    response_headers_ms: Some(headers_ms),
                    response_bytes: Some(body_buf.len() as u64),
                    queue_ms: None,
                    upstream_ms: None,
                    error_category: "network".to_string(),
                    error_name: Some("StreamError".to_string()),
                    error_detail: None,
                    duration_ms: started.elapsed().as_millis() as u64,
                });
                return Err(ConnectionFailure::new(
                    "network",
                    "读取服务器响应正文时网络中断。",
                    true,
                ));
            }
            Err(_) => {
                diagnostics.record(DiagnosticRecordInput {
                    stage: "api".to_string(),
                    proxy_mode,
                    operation: Some(endpoint.to_string()),
                    request_context,
                    attempt,
                    event: None,
                    status: Some(status),
                    content_type: (!content_type.is_empty()).then_some(content_type),
                    response_headers_ms: Some(headers_ms),
                    response_bytes: Some(body_buf.len() as u64),
                    queue_ms: None,
                    upstream_ms: None,
                    error_category: "timeout".to_string(),
                    error_name: Some("ResponseBodyTimeoutError".to_string()),
                    error_detail: Some("body read timed out after headers".to_string()),
                    duration_ms: started.elapsed().as_millis() as u64,
                });
                return Err(ConnectionFailure::new(
                    "timeout",
                    "服务器已返回响应头，但正文读取超时；请检查服务器负载与反向代理响应缓冲。",
                    true,
                ));
            }
        }

        let body_text = String::from_utf8_lossy(&body_buf).into_owned();
        let duration_ms = started.elapsed().as_millis() as u64;

        let parse_res = Self::parse_http_and_subsonic(status, &content_type, cf_mitigated, &body_text);
        let diag_category = match &parse_res {
            Ok(_) => "none",
            Err(err) => match err.code.as_str() {
                "http-authentication" => "http-authentication",
                "http-forbidden" => "http-forbidden",
                "unexpected-content" | "invalid-response" => "unexpected-content",
                "server-response" | "authentication" | "authentication-method" | "permission"
                | "protocol-version" => "server-response",
                _ => "http-status",
            },
        };

        diagnostics.record(DiagnosticRecordInput {
            stage: "api".to_string(),
            proxy_mode,
            operation: Some(endpoint.to_string()),
            request_context,
            attempt,
            event: None,
            status: Some(status),
            content_type: (!content_type.is_empty()).then_some(content_type),
            response_headers_ms: Some(headers_ms),
            response_bytes: Some(body_buf.len() as u64),
            queue_ms: None,
            upstream_ms: None,
            error_category: diag_category.to_string(),
            error_name: None,
            error_detail: None,
            duration_ms,
        });

        parse_res
    }

    fn parse_http_and_subsonic(
        status: u16,
        content_type: &str,
        cf_mitigated: bool,
        body: &str,
    ) -> Result<SubsonicResponse, ConnectionFailure> {
        if (300..400).contains(&status) {
            return Err(ConnectionFailure::new(
                "redirect",
                "服务器要求重定向；请直接填写最终服务器地址。",
                false,
            ));
        }
        if status == 401 {
            return Err(ConnectionFailure::new(
                "http-authentication",
                "上游 HTTP 认证拒绝了请求。",
                false,
            ));
        }
        if status == 403 {
            let msg = if cf_mitigated {
                "服务器前置防护要求浏览器挑战，桌面客户端无法完成该挑战。"
            } else {
                "服务器或反向代理拒绝了请求。"
            };
            return Err(ConnectionFailure::new("http-forbidden", msg, false));
        }
        if status >= 500 {
            return Err(ConnectionFailure::new(
                "server-error",
                "服务器暂时出错，请稍后重试。",
                true,
            ));
        }
        if !(200..300).contains(&status) {
            return Err(ConnectionFailure::new(
                "server-response",
                format!("服务器返回了 HTTP {status}。"),
                false,
            ));
        }

        let trimmed = body.trim_start();
        if content_type.to_ascii_lowercase().contains("text/html") || trimmed.starts_with('<') {
            return Err(ConnectionFailure::new(
                "unexpected-content",
                "服务器返回了网页而不是 Subsonic JSON。",
                false,
            ));
        }

        let envelope: SubsonicEnvelope = serde_json::from_str(body).map_err(|_| {
            ConnectionFailure::new("invalid-response", "服务器响应不符合 Subsonic 协议。", false)
        })?;
        let resp = envelope.subsonic_response;
        if resp.status == "failed" {
            return Err(map_protocol_error(resp.error));
        }
        if resp.status != "ok" || resp.version.is_empty() {
            return Err(ConnectionFailure::new(
                "invalid-response",
                "服务器响应不符合 Subsonic 协议。",
                false,
            ));
        }
        Ok(resp)
    }

    pub async fn test_connection(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
    ) -> Result<ServerInfo, ConnectionFailure> {
        let ping = Self::request(
            client,
            diagnostics,
            proxy_mode,
            "ping",
            base_url,
            username,
            password,
            &[],
            None,
            None,
            None,
        )
        .await?;

        let mut capability_status = "available".to_string();
        let mut extensions = Vec::new();
        match Self::request(
            client,
            diagnostics,
            proxy_mode,
            "getOpenSubsonicExtensions",
            base_url,
            username,
            password,
            &[],
            None,
            None,
            None,
        )
        .await
        {
            Ok(resp) => {
                extensions = resp
                    .open_subsonic_extensions
                    .unwrap_or_default()
                    .into_iter()
                    .map(|e| e.name)
                    .collect();
            }
            Err(err) if can_degrade_capability_probe(&err) => {
                capability_status = "unavailable".to_string();
            }
            Err(err) => return Err(err),
        }

        let folders_resp = Self::request(
            client,
            diagnostics,
            proxy_mode,
            "getMusicFolders",
            base_url,
            username,
            password,
            &[],
            None,
            None,
            None,
        )
        .await?;
        let music_folders = folders_resp
            .music_folders
            .map(|mf| {
                mf.music_folder
                    .into_iter()
                    .map(|f| MusicFolderSummary {
                        id: f.id.into_string(),
                        name: f.name,
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(ServerInfo {
            base_url: base_url.to_string(),
            protocol_version: ping.version,
            server_type: ping.server_type,
            server_version: ping.server_version,
            open_subsonic: ping.open_subsonic.unwrap_or(false),
            capability_status,
            extensions,
            music_folders,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn get_album_list2(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
        list_type: &str,
        offset: u32,
        size: u32,
        attempt: Option<u32>,
    ) -> Result<Vec<RawAlbum>, ConnectionFailure> {
        let page = offset / size.max(1) + 1;
        let ctx = format!("listType={list_type},page={page},size={size}");
        let resp = Self::request(
            client,
            diagnostics,
            proxy_mode,
            "getAlbumList2",
            base_url,
            username,
            password,
            &[
                ("type", list_type.to_string()),
                ("size", size.to_string()),
                ("offset", offset.to_string()),
            ],
            None,
            Some(ctx),
            attempt,
        )
        .await?;
        Ok(resp
            .album_list2
            .map(|a| a.album.into_iter().map(map_album).collect())
            .unwrap_or_default())
    }

    pub async fn get_album(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
        album_id: &str,
    ) -> Result<RawAlbumDetail, ConnectionFailure> {
        let resp = Self::request(
            client,
            diagnostics,
            proxy_mode,
            "getAlbum",
            base_url,
            username,
            password,
            &[("id", album_id.to_string())],
            None,
            None,
            None,
        )
        .await?;
        let album = resp.album.ok_or_else(|| {
            ConnectionFailure::new("invalid-response", "服务器未返回专辑详情。", false)
        })?;
        Ok(RawAlbumDetail {
            album: RawAlbum {
                id: album.id.into_string(),
                name: album.name,
                artist: album.artist.unwrap_or_else(|| "未知艺术家".to_string()),
                year: album.year,
                song_count: album.song_count.unwrap_or(0),
                duration: album.duration.unwrap_or(0.0).max(0.0),
                cover_art_id: non_empty_cover_art(album.cover_art),
                starred: album.starred.is_some(),
            },
            tracks: album.song.into_iter().map(map_track).collect(),
        })
    }

    pub async fn get_song(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
        song_id: &str,
    ) -> Result<RawTrack, ConnectionFailure> {
        let resp = Self::request(
            client,
            diagnostics,
            proxy_mode,
            "getSong",
            base_url,
            username,
            password,
            &[("id", song_id.to_string())],
            None,
            None,
            None,
        )
        .await?;
        let song = resp.song.ok_or_else(|| {
            ConnectionFailure::new("invalid-response", "服务器未返回歌曲详情。", false)
        })?;
        Ok(map_track(song))
    }

    pub async fn get_artists(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
    ) -> Result<Vec<RawArtistIndex>, ConnectionFailure> {
        let resp = Self::request(
            client,
            diagnostics,
            proxy_mode,
            "getArtists",
            base_url,
            username,
            password,
            &[],
            None,
            None,
            None,
        )
        .await?;
        Ok(resp
            .artists
            .map(|a| {
                a.index
                    .into_iter()
                    .map(|idx| RawArtistIndex {
                        name: idx.name,
                        artists: idx.artist.into_iter().map(map_artist).collect(),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn get_artist(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
        artist_id: &str,
    ) -> Result<RawArtistDetail, ConnectionFailure> {
        let resp = Self::request(
            client,
            diagnostics,
            proxy_mode,
            "getArtist",
            base_url,
            username,
            password,
            &[("id", artist_id.to_string())],
            None,
            None,
            None,
        )
        .await?;
        let artist = resp.artist.ok_or_else(|| {
            ConnectionFailure::new("invalid-response", "服务器未返回艺术家详情。", false)
        })?;
        Ok(RawArtistDetail {
            artist: RawArtist {
                id: artist.id.into_string(),
                name: artist.name,
                album_count: artist.album_count.unwrap_or(0),
                cover_art_id: non_empty_cover_art(artist.cover_art),
                starred: artist.starred.is_some(),
            },
            albums: artist.album.into_iter().map(map_album).collect(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn search3(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
        params: &Search3Params,
        cancel: CancellationToken,
    ) -> Result<RawSearch3, ConnectionFailure> {
        let is_large_batch = params
            .artist_count
            .saturating_add(params.album_count)
            .saturating_add(params.track_count)
            > 50;
        let has_query = !params.query.trim().is_empty();
        let (kind, offset, count) = match (
            params.track_count > 0,
            params.album_count > 0,
            params.artist_count > 0,
        ) {
            (true, false, false) => ("tracks", params.track_offset, params.track_count),
            (false, true, false) => ("albums", params.album_offset, params.album_count),
            (false, false, true) => ("artists", params.artist_offset, params.artist_count),
            _ => (
                "mixed",
                params
                    .track_offset
                    .max(params.album_offset)
                    .max(params.artist_offset),
                params
                    .track_count
                    .saturating_add(params.album_count)
                    .saturating_add(params.artist_count)
                    .clamp(1, 500),
            ),
        };
        let request_context =
            format!("kind={kind},offset={offset},count={count},hasQuery={has_query}");
        let resp = Self::request_with_limits(
            client,
            diagnostics,
            proxy_mode,
            "search3",
            base_url,
            username,
            password,
            &[
                ("query", params.query.clone()),
                ("artistCount", params.artist_count.to_string()),
                ("artistOffset", params.artist_offset.to_string()),
                ("albumCount", params.album_count.to_string()),
                ("albumOffset", params.album_offset.to_string()),
                ("songCount", params.track_count.to_string()),
                ("songOffset", params.track_offset.to_string()),
            ],
            Some(cancel),
            Some(request_context),
            None,
            is_large_batch.then_some(LARGE_SEARCH3_TIMEOUT_MS),
            is_large_batch.then_some(LARGE_SEARCH3_RESPONSE_BYTES),
        )
        .await?;
        let r = resp.search_result3;
        Ok(RawSearch3 {
            artists: r
                .as_ref()
                .map(|s| s.artist.iter().map(|a| RawArtist {
                    id: match &a.id {
                        StringOrNumber::Str(s) => s.clone(),
                        StringOrNumber::Int(n) => n.to_string(),
                        StringOrNumber::Uint(n) => n.to_string(),
                        StringOrNumber::Float(f) => f.to_string(),
                    },
                    name: a.name.clone(),
                    album_count: a.album_count.unwrap_or(0),
                    cover_art_id: non_empty_cover_art_ref(a.cover_art.as_ref()),
                    starred: a.starred.is_some(),
                }).collect())
                .unwrap_or_default(),
            albums: r
                .as_ref()
                .map(|s| s.album.iter().map(|a| RawAlbum {
                    id: match &a.id {
                        StringOrNumber::Str(s) => s.clone(),
                        StringOrNumber::Int(n) => n.to_string(),
                        StringOrNumber::Uint(n) => n.to_string(),
                        StringOrNumber::Float(f) => f.to_string(),
                    },
                    name: a.name.clone(),
                    artist: a.artist.clone().unwrap_or_else(|| "未知艺术家".to_string()),
                    year: a.year,
                    song_count: a.song_count.unwrap_or(0),
                    duration: a.duration.unwrap_or(0.0).max(0.0),
                    cover_art_id: non_empty_cover_art_ref(a.cover_art.as_ref()),
                    starred: a.starred.is_some(),
                }).collect())
                .unwrap_or_default(),
            tracks: r
                .map(|s| s.song.into_iter().map(map_track).collect())
                .unwrap_or_default(),
        })
    }

    pub async fn get_starred2(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
    ) -> Result<RawSearch3, ConnectionFailure> {
        let resp = Self::request(
            client,
            diagnostics,
            proxy_mode,
            "getStarred2",
            base_url,
            username,
            password,
            &[],
            None,
            None,
            None,
        )
        .await?;
        match resp.starred2 {
            Some(s) => Ok(RawSearch3 {
                artists: s.artist.into_iter().map(map_artist).collect(),
                albums: s.album.into_iter().map(map_album).collect(),
                tracks: s.song.into_iter().map(map_track).collect(),
            }),
            None => Ok(RawSearch3 {
                artists: Vec::new(),
                albums: Vec::new(),
                tracks: Vec::new(),
            }),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn set_starred(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
        target_type: &str,
        target_id: &str,
        starred: bool,
    ) -> Result<(), ConnectionFailure> {
        let param_name = match target_type {
            "track" => "id",
            "album" => "albumId",
            "artist" => "artistId",
            _ => return Err(ConnectionFailure::new("invalid-input", "无效的收藏类型。", false)),
        };
        Self::request(
            client,
            diagnostics,
            proxy_mode,
            if starred { "star" } else { "unstar" },
            base_url,
            username,
            password,
            &[(param_name, target_id.to_string())],
            None,
            None,
            None,
        )
        .await?;
        Ok(())
    }

    pub async fn get_playlists(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
    ) -> Result<Vec<PlaylistSummary>, ConnectionFailure> {
        let resp = Self::request(
            client,
            diagnostics,
            proxy_mode,
            "getPlaylists",
            base_url,
            username,
            password,
            &[],
            None,
            None,
            None,
        )
        .await?;
        Ok(resp
            .playlists
            .map(|p| p.playlist.into_iter().map(map_playlist).collect())
            .unwrap_or_default())
    }

    pub async fn get_playlist(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
        playlist_id: &str,
    ) -> Result<RawPlaylistDetail, ConnectionFailure> {
        let resp = Self::request(
            client,
            diagnostics,
            proxy_mode,
            "getPlaylist",
            base_url,
            username,
            password,
            &[("id", playlist_id.to_string())],
            None,
            None,
            None,
        )
        .await?;
        let p = resp.playlist.ok_or_else(|| {
            ConnectionFailure::new("invalid-response", "服务器未返回歌单详情。", false)
        })?;
        Ok(RawPlaylistDetail {
            summary: PlaylistSummary {
                id: p.id.into_string(),
                name: p.name,
                owner: p.owner.unwrap_or_default(),
                public: p.public.unwrap_or(false),
                song_count: p.song_count.unwrap_or(0),
                duration: p.duration.unwrap_or(0.0).max(0.0),
                comment: p.comment,
                created: p.created,
                changed: p.changed,
            },
            tracks: p.entry.into_iter().map(map_track).collect(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_playlist(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
        name: &str,
        song_ids: &[String],
    ) -> Result<(), ConnectionFailure> {
        let mut params = vec![("name", name.to_string())];
        for id in song_ids {
            params.push(("songId", id.clone()));
        }
        Self::request(
            client,
            diagnostics,
            proxy_mode,
            "createPlaylist",
            base_url,
            username,
            password,
            &params,
            None,
            None,
            None,
        )
        .await?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_playlist(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
        playlist_id: &str,
        name: Option<&str>,
        comment: Option<&str>,
        public: Option<bool>,
        song_ids_to_add: Option<&[String]>,
        song_indexes_to_remove: Option<&[u32]>,
    ) -> Result<(), ConnectionFailure> {
        let mut params = vec![("playlistId", playlist_id.to_string())];
        if let Some(n) = name {
            params.push(("name", n.to_string()));
        }
        if let Some(c) = comment {
            params.push(("comment", c.to_string()));
        }
        if let Some(p) = public {
            params.push(("public", p.to_string()));
        }
        if let Some(adds) = song_ids_to_add {
            for id in adds {
                params.push(("songIdToAdd", id.clone()));
            }
        }
        if let Some(removes) = song_indexes_to_remove {
            for idx in removes {
                params.push(("songIndexToRemove", idx.to_string()));
            }
        }
        Self::request(
            client,
            diagnostics,
            proxy_mode,
            "updatePlaylist",
            base_url,
            username,
            password,
            &params,
            None,
            None,
            None,
        )
        .await?;
        Ok(())
    }

    pub async fn delete_playlist(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
        playlist_id: &str,
    ) -> Result<(), ConnectionFailure> {
        Self::request(
            client,
            diagnostics,
            proxy_mode,
            "deletePlaylist",
            base_url,
            username,
            password,
            &[("id", playlist_id.to_string())],
            None,
            None,
            None,
        )
        .await?;
        Ok(())
    }

    pub async fn get_lyrics_by_song_id(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
        track_id: &str,
    ) -> Result<LyricsPayload, ConnectionFailure> {
        let resp = Self::request(
            client,
            diagnostics,
            proxy_mode,
            "getLyricsBySongId",
            base_url,
            username,
            password,
            &[("id", track_id.to_string())],
            None,
            None,
            None,
        )
        .await?;
        let variants: Vec<LyricsVariant> = resp
            .lyrics_list
            .map(|list| {
                list.structured_lyrics
                    .into_iter()
                    .map(|item| {
                        let language = item
                            .lang
                            .filter(|l| !l.is_empty() && l != "xxx" && l != "und");
                        LyricsVariant {
                            display_artist: item.display_artist.filter(|s| !s.is_empty()),
                            display_title: item.display_title.filter(|s| !s.is_empty()),
                            language,
                            offset_ms: item.offset,
                            synced: item.synced,
                            lines: item
                                .line
                                .into_iter()
                                .map(|l| LyricLine {
                                    start_ms: l.start,
                                    value: l.value,
                                })
                                .collect(),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(LyricsPayload {
            source: if variants.is_empty() {
                "none".to_string()
            } else {
                "structured".to_string()
            },
            variants,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn get_legacy_lyrics(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
        artist: &str,
        title: &str,
    ) -> Result<LyricsPayload, ConnectionFailure> {
        let resp = Self::request(
            client,
            diagnostics,
            proxy_mode,
            "getLyrics",
            base_url,
            username,
            password,
            &[("artist", artist.to_string()), ("title", title.to_string())],
            None,
            None,
            None,
        )
        .await?;
        let Some(lyrics) = resp.lyrics else {
            return Ok(LyricsPayload {
                source: "none".to_string(),
                variants: Vec::new(),
            });
        };
        if lyrics.value.is_empty() {
            return Ok(LyricsPayload {
                source: "none".to_string(),
                variants: Vec::new(),
            });
        }
        Ok(LyricsPayload {
            source: "legacy".to_string(),
            variants: vec![LyricsVariant {
                display_artist: lyrics.artist.filter(|s| !s.is_empty()),
                display_title: lyrics.title.filter(|s| !s.is_empty()),
                language: None,
                offset_ms: 0,
                synced: false,
                lines: lyrics
                    .value
                    .lines()
                    .map(|l| LyricLine {
                        start_ms: None,
                        value: l.to_string(),
                    })
                    .collect(),
            }],
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn scrobble(
        client: &Client,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: ProxyMode,
        base_url: &str,
        username: &str,
        password: &str,
        track_id: &str,
        submission: bool,
        played_at_ms: u64,
    ) -> Result<(), ConnectionFailure> {
        Self::request(
            client,
            diagnostics,
            proxy_mode,
            "scrobble",
            base_url,
            username,
            password,
            &[
                ("id", track_id.to_string()),
                ("time", played_at_ms.to_string()),
                ("submission", submission.to_string()),
            ],
            None,
            None,
            None,
        )
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_urls_and_enforces_https_by_default() {
        assert_eq!(
            normalize_server_url("https://music.example.com/sub/rest/", false).unwrap(),
            "https://music.example.com/sub"
        );
        assert_eq!(
            normalize_server_url("http://127.0.0.1:4533", false)
                .unwrap_err()
                .code,
            "insecure-http"
        );
        assert_eq!(
            normalize_server_url("http://127.0.0.1:4533/", true).unwrap(),
            "http://127.0.0.1:4533"
        );
        assert!(normalize_server_url("https://user:pass@music.example.com", false).is_err());
    }

    #[test]
    fn creates_md5_token_and_never_embeds_plaintext_password() {
        let url = build_endpoint_url(
            "https://music.example.com",
            "ping",
            "alice",
            "my-secret",
            &[],
        )
        .unwrap();
        let raw = url.as_str();
        assert!(!raw.contains("my-secret"));
        assert!(!raw.contains("&p="));
        assert!(raw.contains("/rest/ping.view"));
        assert!(raw.contains("u=alice"));
    }

    #[test]
    fn raises_timeout_and_response_size_limits_for_playlist_endpoints() {
        assert_eq!(default_timeout_ms("getPlaylists"), 45_000);
        assert_eq!(default_timeout_ms("getPlaylist"), 45_000);
        assert_eq!(
            default_max_response_bytes("getPlaylists"),
            LARGE_LIBRARY_RESPONSE_BYTES
        );
        assert_eq!(
            default_max_response_bytes("getPlaylist"),
            LARGE_LIBRARY_RESPONSE_BYTES
        );
        assert_eq!(default_timeout_ms("ping"), RESPONSE_TIMEOUT_MS);
        assert_eq!(
            default_max_response_bytes("ping"),
            DEFAULT_MAX_RESPONSE_BYTES
        );
    }
}
