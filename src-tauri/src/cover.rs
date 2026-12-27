use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::connection::{ConnectedSession, ConnectionService};
use crate::diagnostics::{DiagnosticRecordInput, NetworkDiagnosticRecorder};
use crate::media_handles::{MediaHandle, MediaHandleRegistry};
use crate::models::CoverCacheInfo;
use crate::network::NetworkPolicyService;
use crate::opensubsonic::build_endpoint_url;

pub const DEFAULT_MAX_ACCOUNT_BYTES: u64 = 128 * 1024 * 1024;
pub const DEFAULT_MAX_ITEM_BYTES: u64 = 12 * 1024 * 1024;
pub const DEFAULT_COVER_SIZE: u32 = 600;
pub const MAX_CONCURRENT_COVER_FETCHES: usize = 6;

#[derive(Debug, Clone)]
pub struct CachedCover {
    pub bytes: Vec<u8>,
    pub content_type: String,
}

pub struct CoverCacheService {
    root_dir: PathBuf,
    max_bytes: u64,
    max_item_bytes: u64,
    mutation_lock: tokio::sync::Mutex<()>,
}

impl CoverCacheService {
    pub fn new(user_data_dir: PathBuf) -> Self {
        Self::with_limits(
            user_data_dir,
            DEFAULT_MAX_ACCOUNT_BYTES,
            DEFAULT_MAX_ITEM_BYTES,
        )
    }

    pub fn with_limits(user_data_dir: PathBuf, max_bytes: u64, max_item_bytes: u64) -> Self {
        Self {
            root_dir: user_data_dir.join("cover-cache"),
            max_bytes,
            max_item_bytes,
            mutation_lock: tokio::sync::Mutex::new(()),
        }
    }

    pub fn max_item_bytes(&self) -> u64 {
        self.max_item_bytes
    }

    pub fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    pub fn now_playing_dir(&self) -> PathBuf {
        self.root_dir.join("now-playing")
    }

    fn account_dir(&self, account_hash: &str) -> PathBuf {
        self.root_dir.join(account_hash)
    }

    fn item_paths(&self, account_hash: &str, resource_id: &str) -> (PathBuf, PathBuf, PathBuf) {
        let dir = self.account_dir(account_hash);
        let mut hasher = Sha256::new();
        hasher.update(resource_id.as_bytes());
        let key = hex::encode(hasher.finalize());
        let data = dir.join(format!("{key}.cover"));
        let meta = dir.join(format!("{key}.type"));
        (dir, data, meta)
    }

    pub async fn get(&self, account_hash: &str, resource_id: &str) -> Option<CachedCover> {
        let (_, data_path, meta_path) = self.item_paths(account_hash, resource_id);
        let meta_info = tokio::fs::metadata(&data_path).await.ok()?;
        let len = meta_info.len();
        if len == 0 || len > self.max_item_bytes {
            return None;
        }
        let bytes = tokio::fs::read(&data_path).await.ok()?;
        let content_type = tokio::fs::read_to_string(&meta_path).await.ok()?;
        if !content_type.to_ascii_lowercase().starts_with("image/") {
            return None;
        }
        // Touch mtime for LRU tracking (best effort)
        let _ = touch_file(&data_path);
        let _ = touch_file(&meta_path);
        Some(CachedCover {
            bytes,
            content_type,
        })
    }

    pub async fn put(
        &self,
        account_hash: &str,
        resource_id: &str,
        bytes: &[u8],
        content_type: &str,
    ) -> bool {
        if bytes.is_empty()
            || (bytes.len() as u64) > self.max_item_bytes
            || !content_type.to_ascii_lowercase().starts_with("image/")
        {
            return false;
        }

        let _guard = self.mutation_lock.lock().await;
        let (dir, data_path, meta_path) = self.item_paths(account_hash, resource_id);
        if tokio::fs::create_dir_all(&dir).await.is_err() {
            return false;
        }

        let id = Uuid::new_v4();
        let tmp_data = dir.join(format!("{id}.cover.tmp"));
        let tmp_meta = dir.join(format!("{id}.type.tmp"));
        if tokio::fs::write(&tmp_data, bytes).await.is_err()
            || tokio::fs::write(&tmp_meta, content_type.as_bytes())
                .await
                .is_err()
        {
            let _ = tokio::fs::remove_file(&tmp_data).await;
            let _ = tokio::fs::remove_file(&tmp_meta).await;
            return false;
        }

        if tokio::fs::rename(&tmp_data, &data_path).await.is_err()
            || tokio::fs::rename(&tmp_meta, &meta_path).await.is_err()
        {
            let _ = tokio::fs::remove_file(&tmp_data).await;
            let _ = tokio::fs::remove_file(&tmp_meta).await;
            return false;
        }

        self.evict_locked(account_hash).await;
        true
    }

    pub async fn get_info(&self, account_hash: &str) -> CoverCacheInfo {
        let entries = list_entries(&self.account_dir(account_hash)).await;
        CoverCacheInfo {
            item_count: entries.len(),
            total_bytes: entries.iter().map(|e| e.size).sum(),
            max_bytes: self.max_bytes,
        }
    }

    pub async fn clear(&self, account_hash: &str) -> CoverCacheInfo {
        let _guard = self.mutation_lock.lock().await;
        let _ = tokio::fs::remove_dir_all(self.account_dir(account_hash)).await;
        CoverCacheInfo {
            item_count: 0,
            total_bytes: 0,
            max_bytes: self.max_bytes,
        }
    }

    async fn evict_locked(&self, account_hash: &str) {
        let mut entries = list_entries(&self.account_dir(account_hash)).await;
        let mut total: u64 = entries.iter().map(|e| e.size).sum();
        if total <= self.max_bytes {
            return;
        }
        entries.sort_by_key(|e| e.modified);
        for entry in entries {
            if total <= self.max_bytes {
                break;
            }
            let _ = tokio::fs::remove_file(&entry.data_path).await;
            let _ = tokio::fs::remove_file(&entry.meta_path).await;
            total = total.saturating_sub(entry.size);
        }
    }
}

struct CacheEntry {
    data_path: PathBuf,
    meta_path: PathBuf,
    size: u64,
    modified: SystemTime,
}

async fn list_entries(dir: &Path) -> Vec<CacheEntry> {
    let Ok(mut rd) = tokio::fs::read_dir(dir).await else {
        return Vec::new();
    };
    let mut out = Vec::new();
    while let Ok(Some(entry)) = rd.next_entry().await {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".cover") || name.len() != 70 {
            continue;
        }
        let data_path = entry.path();
        let meta_path = dir.join(name.replace(".cover", ".type"));
        if let Ok(meta) = tokio::fs::metadata(&data_path).await {
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            out.push(CacheEntry {
                data_path,
                meta_path,
                size: meta.len(),
                modified,
            });
        }
    }
    out
}

fn touch_file(path: &Path) -> std::io::Result<()> {
    let file = std::fs::OpenOptions::new().write(true).open(path)?;
    file.set_modified(SystemTime::now())
}

pub fn extension_for_cover_content_type(content_type: &str) -> Option<&'static str> {
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match mime.as_str() {
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/png" => Some("png"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        "image/bmp" => Some("bmp"),
        "image/tiff" => Some("tiff"),
        _ => None,
    }
}

pub struct CoverProtocolService {
    connection: Arc<ConnectionService>,
    handles: Arc<MediaHandleRegistry>,
    network_policy: Arc<NetworkPolicyService>,
    diagnostics: Arc<NetworkDiagnosticRecorder>,
    cache: Arc<CoverCacheService>,
    semaphore: Arc<Semaphore>,
    now_playing_lock: tokio::sync::Mutex<()>,
}

impl CoverProtocolService {
    pub fn new(
        connection: Arc<ConnectionService>,
        handles: Arc<MediaHandleRegistry>,
        network_policy: Arc<NetworkPolicyService>,
        diagnostics: Arc<NetworkDiagnosticRecorder>,
        cache: Arc<CoverCacheService>,
    ) -> Self {
        Self {
            connection,
            handles,
            network_policy,
            diagnostics,
            cache,
            semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_COVER_FETCHES)),
            now_playing_lock: tokio::sync::Mutex::new(()),
        }
    }

    /// Resolves and writes the current track's cover to a local file inside app data so OS media
    /// controls (macOS Now Playing / Windows SMTC) can display artwork via `file://` without ever
    /// receiving authenticated upstream URLs or WebView-only `sonavi-media://` handles.
    pub async fn materialize_now_playing_cover(&self, raw_url: &str) -> Option<String> {
        let cached = self.fetch_cover(raw_url).await.ok()?;
        let ext = extension_for_cover_content_type(&cached.content_type)?;
        let mut hasher = Sha256::new();
        hasher.update(&cached.bytes);
        let digest = hex::encode(hasher.finalize());
        let file_name = format!("cover-{}.{}", &digest[..16], ext);

        let _guard = self.now_playing_lock.lock().await;
        let dir = self.cache.now_playing_dir();
        tokio::fs::create_dir_all(&dir).await.ok()?;
        let target_path = dir.join(&file_name);

        let already_present = tokio::fs::metadata(&target_path)
            .await
            .map(|m| m.len() == cached.bytes.len() as u64 && m.len() > 0)
            .unwrap_or(false);

        if !already_present {
            let tmp_path = dir.join(format!("{}.tmp", Uuid::new_v4()));
            if tokio::fs::write(&tmp_path, &cached.bytes).await.is_err() {
                let _ = tokio::fs::remove_file(&tmp_path).await;
                return None;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = tokio::fs::set_permissions(
                    &tmp_path,
                    std::fs::Permissions::from_mode(0o600),
                )
                .await;
            }
            if tokio::fs::rename(&tmp_path, &target_path).await.is_err() {
                let _ = tokio::fs::remove_file(&tmp_path).await;
                return None;
            }
        }

        // Prune previous track's materialized cover files so only the active artwork stays on disk.
        if let Ok(mut rd) = tokio::fs::read_dir(&dir).await {
            while let Ok(Some(entry)) = rd.next_entry().await {
                if entry.file_name().to_string_lossy() != file_name {
                    let _ = tokio::fs::remove_file(entry.path()).await;
                }
            }
        }

        url::Url::from_file_path(&target_path)
            .ok()
            .map(|u| u.to_string())
    }

    pub fn clear_now_playing_cover_sync(&self) {
        let _ = std::fs::remove_dir_all(self.cache.now_playing_dir());
    }

    pub async fn fetch_cover(&self, raw_url: &str) -> Result<CachedCover, (u16, String)> {
        let Some(handle) = self.handles.resolve(raw_url) else {
            return Err((404, "Media handle not found".to_string()));
        };
        let MediaHandle::Cover {
            session_id,
            resource_id,
        } = handle
        else {
            return Err((403, "Audio streaming is handled natively by Rust".to_string()));
        };

        let Some(connected) = self.connection.get_session(&session_id) else {
            return Err((401, "Media session expired".to_string()));
        };

        let account_hash = connected.account_hash();
        if let Some(cached) = self.cache.get(&account_hash, &resource_id).await {
            self.diagnostics.record_cover_cache_hit();
            return Ok(cached);
        }

        self.diagnostics.record_cover_cache_miss();
        self.fetch_upstream_cover(&connected, &account_hash, &resource_id)
            .await
    }

    async fn fetch_upstream_cover(
        &self,
        connected: &ConnectedSession,
        account_hash: &str,
        resource_id: &str,
    ) -> Result<CachedCover, (u16, String)> {
        let started = Instant::now();
        let proxy_mode = self.network_policy.get_proxy_mode();
        let _permit = self
            .semaphore
            .acquire()
            .await
            .map_err(|_| (502, "Cover queue closed".to_string()))?;
        let queue_ms = started.elapsed().as_millis() as u64;
        let upstream_started = Instant::now();

        let url = build_endpoint_url(
            &connected.credential.server_url,
            "getCoverArt",
            &connected.credential.username,
            &connected.credential.password,
            &[
                ("id", resource_id.to_string()),
                ("size", DEFAULT_COVER_SIZE.to_string()),
            ],
        )
        .map_err(|_| (502, "Invalid upstream cover URL".to_string()))?;

        let client = self.network_policy.cover_http_client();
        let resp = match client.get(url).send().await {
            Ok(r) => r,
            Err(err) => {
                let err = err.without_url();
                let err_lower = err.to_string().to_ascii_lowercase();
                let category = if err.is_timeout() {
                    "timeout"
                } else if err_lower.contains("certificate")
                    || err_lower.contains("tls")
                    || err_lower.contains("ssl")
                {
                    "certificate"
                } else {
                    "network"
                };
                self.diagnostics.record(DiagnosticRecordInput {
                    stage: "cover".to_string(),
                    proxy_mode,
                    operation: Some("getCoverArt".to_string()),
                    request_context: None,
                    attempt: None,
                    event: None,
                    status: None,
                    content_type: None,
                    response_headers_ms: None,
                    response_bytes: None,
                    queue_ms: Some(queue_ms),
                    upstream_ms: Some(upstream_started.elapsed().as_millis() as u64),
                    error_category: category.to_string(),
                    error_name: Some("NetworkError".to_string()),
                    error_detail: Some(err.to_string()),
                    duration_ms: started.elapsed().as_millis() as u64,
                });
                return Err((502, "Upstream cover request failed".to_string()));
            }
        };

        let headers_ms = upstream_started.elapsed().as_millis() as u64;
        let status = resp.status().as_u16();
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();

        if status != 200 || !content_type.to_ascii_lowercase().starts_with("image/") {
            let category = if (300..400).contains(&status) {
                "http-status"
            } else if status == 401 {
                "http-authentication"
            } else if status == 403 {
                "http-forbidden"
            } else if status == 200 {
                "unexpected-content"
            } else {
                "http-status"
            };
            self.diagnostics.record(DiagnosticRecordInput {
                stage: "cover".to_string(),
                proxy_mode,
                operation: Some("getCoverArt".to_string()),
                request_context: None,
                attempt: None,
                event: None,
                status: Some(status),
                content_type: (!content_type.is_empty()).then_some(content_type),
                response_headers_ms: Some(headers_ms),
                response_bytes: None,
                queue_ms: Some(queue_ms),
                upstream_ms: Some(upstream_started.elapsed().as_millis() as u64),
                error_category: category.to_string(),
                error_name: None,
                error_detail: None,
                duration_ms: started.elapsed().as_millis() as u64,
            });
            return Err((502, "Unexpected upstream cover response".to_string()));
        }

        let max_bytes = self.cache.max_item_bytes() as usize;
        let mut buf = Vec::new();
        let mut stream = resp.bytes_stream();
        use futures_util::StreamExt;
        while let Some(chunk_res) = stream.next().await {
            let Ok(chunk) = chunk_res else {
                self.diagnostics.record(DiagnosticRecordInput {
                    stage: "cover".to_string(),
                    proxy_mode,
                    operation: Some("getCoverArt".to_string()),
                    request_context: None,
                    attempt: None,
                    event: None,
                    status: Some(status),
                    content_type: Some(content_type),
                    response_headers_ms: Some(headers_ms),
                    response_bytes: Some(buf.len() as u64),
                    queue_ms: Some(queue_ms),
                    upstream_ms: Some(upstream_started.elapsed().as_millis() as u64),
                    error_category: "network".to_string(),
                    error_name: None,
                    error_detail: None,
                    duration_ms: started.elapsed().as_millis() as u64,
                });
                return Err((502, "Upstream cover stream failed".to_string()));
            };
            if buf.len() + chunk.len() > max_bytes {
                let limit_mib = max_bytes / (1024 * 1024);
                self.diagnostics.record(DiagnosticRecordInput {
                    stage: "cover".to_string(),
                    proxy_mode,
                    operation: Some("getCoverArt".to_string()),
                    request_context: None,
                    attempt: None,
                    event: None,
                    status: Some(status),
                    content_type: Some(content_type),
                    response_headers_ms: Some(headers_ms),
                    response_bytes: Some((buf.len() + chunk.len()) as u64),
                    queue_ms: Some(queue_ms),
                    upstream_ms: Some(upstream_started.elapsed().as_millis() as u64),
                    error_category: "unexpected-content".to_string(),
                    error_name: Some("SizeLimitError".to_string()),
                    error_detail: Some(format!("cover exceeded {limit_mib} MiB limit")),
                    duration_ms: started.elapsed().as_millis() as u64,
                });
                return Err((502, "Cover exceeded maximum size".to_string()));
            }
            buf.extend_from_slice(&chunk);
        }

        self.diagnostics.record(DiagnosticRecordInput {
            stage: "cover".to_string(),
            proxy_mode,
            operation: Some("getCoverArt".to_string()),
            request_context: None,
            attempt: None,
            event: None,
            status: Some(status),
            content_type: Some(content_type.clone()),
            response_headers_ms: Some(headers_ms),
            response_bytes: Some(buf.len() as u64),
            queue_ms: Some(queue_ms),
            upstream_ms: Some(upstream_started.elapsed().as_millis() as u64),
            error_category: "none".to_string(),
            error_name: None,
            error_detail: None,
            duration_ms: started.elapsed().as_millis() as u64,
        });

        let _ = self
            .cache
            .put(account_hash, resource_id, &buf, &content_type)
            .await;

        Ok(CachedCover {
            bytes: buf,
            content_type,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_image_content_types_to_safe_extensions() {
        assert_eq!(extension_for_cover_content_type("image/png"), Some("png"));
        assert_eq!(
            extension_for_cover_content_type("image/jpeg; charset=binary"),
            Some("jpg")
        );
        assert_eq!(extension_for_cover_content_type("IMAGE/WEBP"), Some("webp"));
        assert_eq!(extension_for_cover_content_type("text/html"), None);
        assert_eq!(extension_for_cover_content_type("image/svg+xml"), None);
    }
}
