use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::Utc;
use parking_lot::Mutex;
use serde::Serialize;
use uuid::Uuid;

use crate::models::{NetworkDiagnosticEntry, ProxyMode};

const SCHEMA_VERSION: u32 = 6;
const FULL_MAX_ENTRIES: usize = 200;
const FULL_MAX_EXPORT_BYTES: usize = 256 * 1024;
const LEAN_MAX_ENTRIES: usize = 60;
const LEAN_MAX_EXPORT_BYTES: usize = 64 * 1024;
const MAX_COVER_SAMPLE_WINDOW: usize = 64;
const MAX_ERROR_DETAIL_LENGTH: usize = 200;
const MAX_OPERATION_LENGTH: usize = 64;
const MAX_ERROR_NAME_LENGTH: usize = 64;
const MAX_RESPONSE_BYTES: u64 = 1024 * 1024 * 1024; // 1 GiB (handles 24-bit/192kHz Hi-Res FLAC)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticProfile {
    /// Development / debug builds: keep up to 200 detailed entries and pretty-printed JSON.
    Full,
    /// Release builds (`tauri build`): lean 60-entry buffer, skip routine cover successes while
    /// preserving summary counters/percentiles, and export compact JSON (<= 64 KiB).
    Lean,
}

impl DiagnosticProfile {
    pub const fn default_for_build() -> Self {
        #[cfg(debug_assertions)]
        {
            Self::Full
        }
        #[cfg(not(debug_assertions))]
        {
            Self::Lean
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Lean => "lean",
        }
    }

    const fn max_entries(self) -> usize {
        match self {
            Self::Full => FULL_MAX_ENTRIES,
            Self::Lean => LEAN_MAX_ENTRIES,
        }
    }

    const fn max_export_bytes(self) -> usize {
        match self {
            Self::Full => FULL_MAX_EXPORT_BYTES,
            Self::Lean => LEAN_MAX_EXPORT_BYTES,
        }
    }

    const fn fallback_truncated_entries(self) -> usize {
        match self {
            Self::Full => 100,
            Self::Lean => 30,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DiagnosticRecordInput {
    pub stage: String,
    pub proxy_mode: ProxyMode,
    pub operation: Option<String>,
    pub request_context: Option<String>,
    pub attempt: Option<u32>,
    pub event: Option<String>,
    pub status: Option<u16>,
    pub content_type: Option<String>,
    pub response_headers_ms: Option<u64>,
    pub response_bytes: Option<u64>,
    pub queue_ms: Option<u64>,
    pub upstream_ms: Option<u64>,
    pub error_category: String,
    pub error_name: Option<String>,
    pub error_detail: Option<String>,
    pub duration_ms: u64,
}

pub fn redact_diagnostic_text(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut chars = value.split_whitespace().peekable();
    while let Some(token) = chars.next() {
        if token.contains("://") {
            output.push_str("<url>");
        } else {
            output.push_str(&redact_query_params(token));
        }
        if chars.peek().is_some() {
            output.push(' ');
        }
    }
    output
        .chars()
        .take(MAX_ERROR_DETAIL_LENGTH)
        .collect::<String>()
}

fn redact_query_params(input: &str) -> String {
    let sensitive = ["u=", "p=", "t=", "s=", "token=", "apikey=", "salt="];
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        let mut matched = false;
        if let Some(sep_idx) = rest.find(['?', '&']) {
            out.push_str(&rest[..=sep_idx]);
            rest = &rest[sep_idx + 1..];
            let lower = rest.to_ascii_lowercase();
            for key in sensitive {
                if lower.starts_with(key) {
                    out.push_str(&rest[..key.len()]);
                    out.push_str("<redacted>");
                    if let Some(next_amp) = rest.find('&') {
                        rest = &rest[next_amp..];
                    } else {
                        rest = "";
                    }
                    matched = true;
                    break;
                }
            }
            if !matched {
                if let Some(next_sep) = rest.find(['?', '&']) {
                    out.push_str(&rest[..next_sep]);
                    rest = &rest[next_sep..];
                } else {
                    out.push_str(rest);
                    break;
                }
            }
        } else {
            out.push_str(rest);
            break;
        }
    }
    out
}

fn sanitize_album_list_context(parts: &[&str]) -> Option<String> {
    if parts.len() != 3 {
        return None;
    }
    let list_type = parts[0].strip_prefix("listType=")?;
    if list_type != "newest" && list_type != "alphabeticalByName" {
        return None;
    }
    let page: u32 = parts[1].strip_prefix("page=")?.parse().ok()?;
    let size: u32 = parts[2].strip_prefix("size=")?.parse().ok()?;
    if !(1..=9_999_999).contains(&page) || !(1..=100).contains(&size) {
        return None;
    }
    Some(format!("listType={list_type},page={page},size={size}"))
}

fn sanitize_search3_context(parts: &[&str]) -> Option<String> {
    if parts.len() != 4 {
        return None;
    }
    let kind = parts[0].strip_prefix("kind=")?;
    if !matches!(kind, "tracks" | "albums" | "artists" | "mixed") {
        return None;
    }
    let offset: u32 = parts[1].strip_prefix("offset=")?.parse().ok()?;
    let count: u32 = parts[2].strip_prefix("count=")?.parse().ok()?;
    let has_query = parts[3].strip_prefix("hasQuery=")?;
    if offset > 9_999_999
        || !(1..=500).contains(&count)
        || (has_query != "true" && has_query != "false")
    {
        return None;
    }
    Some(format!(
        "kind={kind},offset={offset},count={count},hasQuery={has_query}"
    ))
}

fn parse_rate_channels(value: &str) -> Option<(u32, u8)> {
    let (rate_str, ch_str) = value.split_once("Hz/")?;
    let ch_num = ch_str.strip_suffix("ch")?;
    let rate: u32 = rate_str.parse().ok()?;
    let ch: u8 = ch_num.parse().ok()?;
    if !(1..=384_000).contains(&rate) || !(1..=16).contains(&ch) {
        return None;
    }
    Some((rate, ch))
}

fn sanitize_audio_format_context(parts: &[&str]) -> Option<String> {
    if parts.len() != 3 {
        return None;
    }
    let (src_rate, src_ch) = parse_rate_channels(parts[0].strip_prefix("src=")?)?;
    let (out_rate, out_ch) = parse_rate_channels(parts[1].strip_prefix("out=")?)?;
    let seekable = parts[2].strip_prefix("seekable=")?;
    if seekable != "true" && seekable != "false" {
        return None;
    }
    Some(format!(
        "src={src_rate}Hz/{src_ch}ch,out={out_rate}Hz/{out_ch}ch,seekable={seekable}"
    ))
}

fn sanitize_request_context(value: &str) -> Option<String> {
    let parts: Vec<&str> = value.split(',').collect();
    sanitize_album_list_context(&parts)
        .or_else(|| sanitize_search3_context(&parts))
        .or_else(|| sanitize_audio_format_context(&parts))
}

pub fn recommendation_for(category: &str) -> &'static str {
    match category {
        "none" => "请求成功，无需操作。",
        "certificate" => "检查服务器证书、系统时间与证书链；Sonavi 不会忽略证书错误。",
        "http-authentication" => "服务器要求 HTTP 身份验证，请检查反向代理配置。",
        "http-forbidden" => "服务器拒绝访问，请检查账号权限与反向代理规则。",
        "http-status" => "检查服务器状态和反向代理日志后重试。",
        "server-response" => "服务器以 HTTP 200 返回了协议错误体，请检查服务端日志和该端点支持情况。",
        "unexpected-content" => "服务器返回了非预期内容，可能是登录页、代理错误页或协议错误体。",
        "broken-stream" => "音频流在传输中断开，请检查网络、代理和服务器转码日志。",
        "decode" => "原生解码器无法解析该音频流；自动策略会尝试一次 MP3 兼容转码。",
        "audio-device" => "系统音频输出设备初始化或播放异常，请检查扬声器、耳机或系统默认输出设备。",
        "timeout" => "请求在超时时间内没有收到服务器响应，请检查网络、代理与服务器负载后重试。",
        "cancelled" => "请求已因切换连接、代理或播放项目而取消。",
        _ => "检查网络与代理设置；代理失败时 Sonavi 不会静默改为直连。",
    }
}

fn recommendation_for_event(event: &str) -> Option<&'static str> {
    match event {
        "buffer-start" => Some("播放器进入缓冲；等待对应的 buffer-end 记录持续时间。"),
        "buffer-end" => Some("播放器已退出缓冲；请结合持续时间与相邻音频流记录判断链路稳定性。"),
        "decode-ready" => Some("原生解码器与系统音频输出已就绪，正在流式解码播放。"),
        "transcode-fallback" => Some("原始音频解码失败，已自动回退为 MP3 兼容转码流。"),
        "auto-recovery" => Some("音频流中断或缓冲超时，已触发一次同进度自动恢复。"),
        "device-rebuild" => Some("检测到系统音频输出设备变化，已自动重建输出流。"),
        "window-closed-background" => Some("主窗口已关闭并释放 WebView，Rust 后台宿主继续运行。"),
        "window-recreated" => Some("已从托盘、Dock 或单实例唤醒重建主窗口。"),
        "system-suspend" => Some("系统休眠或锁屏，已自动暂停播放。"),
        "system-resume" => Some("系统恢复或解锁，已重置旧网络连接并刷新会话媒体句柄。"),
        "proxy-reset" => Some("代理策略已变更，已重建 HTTP 客户端连接池。"),
        _ => None,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticRuntimeInfo {
    host: &'static str,
    profile: &'static str,
    platform: &'static str,
    arch: &'static str,
    app_version: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticSummary {
    recorded_entries: usize,
    error_entries: usize,
    cover_cache_hits: u64,
    cover_cache_misses: u64,
    audio_streams: u64,
    audio_fallbacks: u64,
    audio_auto_recoveries: u64,
    audio_device_rebuilds: u64,
    webview_destroys: u64,
    webview_recreates: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_p50_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_p95_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cover_upstream_p50_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cover_upstream_p95_ms: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticExport<'a> {
    schema_version: u32,
    generated_at: String,
    runtime: DiagnosticRuntimeInfo,
    summary: DiagnosticSummary,
    redaction: &'static str,
    entries: &'a [NetworkDiagnosticEntry],
}

fn percentile(values: &mut [u64], ratio: f64) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    let idx = (((values.len() as f64) * ratio).ceil() as usize)
        .saturating_sub(1)
        .min(values.len() - 1);
    Some(values[idx])
}

#[derive(Default)]
struct DiagnosticCounters {
    cover_cache_hits: AtomicU64,
    cover_cache_misses: AtomicU64,
    audio_streams: AtomicU64,
    audio_fallbacks: AtomicU64,
    audio_auto_recoveries: AtomicU64,
    audio_device_rebuilds: AtomicU64,
    webview_destroys: AtomicU64,
    webview_recreates: AtomicU64,
}

pub struct NetworkDiagnosticRecorder {
    profile: DiagnosticProfile,
    entries: Mutex<Vec<NetworkDiagnosticEntry>>,
    cover_upstream_samples: Mutex<VecDeque<u64>>,
    counters: DiagnosticCounters,
}

impl Default for NetworkDiagnosticRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl NetworkDiagnosticRecorder {
    pub fn new() -> Self {
        Self::with_profile(DiagnosticProfile::default_for_build())
    }

    pub fn with_profile(profile: DiagnosticProfile) -> Self {
        Self {
            profile,
            entries: Mutex::new(Vec::with_capacity(profile.max_entries())),
            cover_upstream_samples: Mutex::new(VecDeque::with_capacity(MAX_COVER_SAMPLE_WINDOW)),
            counters: DiagnosticCounters::default(),
        }
    }

    pub fn record_cover_cache_hit(&self) {
        self.counters.cover_cache_hits.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_cover_cache_miss(&self) {
        self.counters.cover_cache_misses.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_audio_stream(&self) {
        self.counters.audio_streams.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_audio_fallback(&self) {
        self.counters.audio_fallbacks.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_audio_auto_recovery(&self) {
        self.counters
            .audio_auto_recoveries
            .fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_audio_device_rebuild(&self) {
        self.counters
            .audio_device_rebuilds
            .fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_lifecycle_event(&self, event: &str, proxy_mode: ProxyMode) {
        match event {
            "window-closed-background" => {
                self.counters.webview_destroys.fetch_add(1, Ordering::Relaxed);
            }
            "window-recreated" => {
                self.counters.webview_recreates.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
        self.record(DiagnosticRecordInput {
            stage: "desktop-lifecycle".to_string(),
            proxy_mode,
            operation: Some("tauri-host".to_string()),
            request_context: None,
            attempt: None,
            event: Some(event.to_string()),
            status: None,
            content_type: None,
            response_headers_ms: None,
            response_bytes: None,
            queue_ms: None,
            upstream_ms: None,
            error_category: "none".to_string(),
            error_name: None,
            error_detail: None,
            duration_ms: 0,
        });
    }

    pub fn record(&self, input: DiagnosticRecordInput) {
        if input.stage == "cover" && input.error_category == "none" {
            if let Some(upstream_ms) = input.upstream_ms {
                let mut samples = self.cover_upstream_samples.lock();
                if samples.len() >= MAX_COVER_SAMPLE_WINDOW {
                    samples.pop_front();
                }
                samples.push_back(upstream_ms.min(3_600_000));
            }
            // In release (Lean) builds, routine successful cover fetches are summarized via
            // counters & latency percentiles without filling the entry buffer or exported JSON.
            if self.profile == DiagnosticProfile::Lean {
                return;
            }
        }

        let request_context = input
            .request_context
            .as_deref()
            .and_then(sanitize_request_context);

        let recommendation = if input.error_category == "timeout"
            && input.response_headers_ms.is_some()
        {
            "已收到响应头，但正文读取超时；请检查反向代理响应缓冲、上游读取与服务器负载。"
        } else if input.error_category == "none" {
            input
                .event
                .as_deref()
                .and_then(recommendation_for_event)
                .unwrap_or_else(|| recommendation_for(&input.error_category))
        } else {
            recommendation_for(&input.error_category)
        };

        let entry = NetworkDiagnosticEntry {
            id: Uuid::new_v4().to_string(),
            timestamp: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            stage: input.stage,
            proxy_mode: input.proxy_mode,
            operation: input
                .operation
                .map(|v| v.chars().take(MAX_OPERATION_LENGTH).collect()),
            request_context,
            attempt: input.attempt.map(|v| v.clamp(1, 20)),
            event: input.event,
            status: input.status,
            content_type: input
                .content_type
                .map(|v| v.chars().take(200).collect()),
            response_headers_ms: input.response_headers_ms.map(|v| v.min(3_600_000)),
            response_bytes: input.response_bytes.map(|v| v.min(MAX_RESPONSE_BYTES)),
            queue_ms: input.queue_ms.map(|v| v.min(3_600_000)),
            upstream_ms: input.upstream_ms.map(|v| v.min(3_600_000)),
            error_category: input.error_category,
            error_name: input.error_name.map(|v| {
                let r = redact_diagnostic_text(&v);
                let trimmed: String = r.chars().take(MAX_ERROR_NAME_LENGTH).collect();
                if trimmed.is_empty() {
                    "Error".to_string()
                } else {
                    trimmed
                }
            }),
            error_detail: input
                .error_detail
                .map(|v| redact_diagnostic_text(&v))
                .filter(|v| !v.is_empty()),
            duration_ms: input.duration_ms.min(3_600_000),
            recommendation: recommendation.to_string(),
        };

        let mut list = self.entries.lock();
        list.insert(0, entry);
        let max_entries = self.profile.max_entries();
        if list.len() > max_entries {
            list.truncate(max_entries);
        }
    }

    pub fn list(&self) -> Vec<NetworkDiagnosticEntry> {
        self.entries.lock().clone()
    }

    fn build_summary(&self, entries: &[NetworkDiagnosticEntry]) -> DiagnosticSummary {
        let error_entries = entries
            .iter()
            .filter(|e| e.error_category != "none" && e.error_category != "cancelled")
            .count();
        let mut api_durations: Vec<u64> = entries
            .iter()
            .filter(|e| e.stage == "api" && e.error_category == "none")
            .map(|e| e.duration_ms)
            .collect();
        let mut cover_upstreams: Vec<u64> = self
            .cover_upstream_samples
            .lock()
            .iter()
            .copied()
            .collect();

        DiagnosticSummary {
            recorded_entries: entries.len(),
            error_entries,
            cover_cache_hits: self.counters.cover_cache_hits.load(Ordering::Relaxed),
            cover_cache_misses: self.counters.cover_cache_misses.load(Ordering::Relaxed),
            audio_streams: self.counters.audio_streams.load(Ordering::Relaxed),
            audio_fallbacks: self.counters.audio_fallbacks.load(Ordering::Relaxed),
            audio_auto_recoveries: self.counters.audio_auto_recoveries.load(Ordering::Relaxed),
            audio_device_rebuilds: self.counters.audio_device_rebuilds.load(Ordering::Relaxed),
            webview_destroys: self.counters.webview_destroys.load(Ordering::Relaxed),
            webview_recreates: self.counters.webview_recreates.load(Ordering::Relaxed),
            api_p50_ms: percentile(&mut api_durations, 0.50),
            api_p95_ms: percentile(&mut api_durations, 0.95),
            cover_upstream_p50_ms: percentile(&mut cover_upstreams, 0.50),
            cover_upstream_p95_ms: percentile(&mut cover_upstreams, 0.95),
        }
    }

    pub fn export_text(&self, app_version: &str) -> String {
        let entries = self.entries.lock();
        let redaction = "URL、账号、凭据、token、搜索关键词、资源 ID、本地路径、音频设备名与响应正文均未被记录；仅包含脱敏后的端点名、白名单分页/采样率参数、耗时、错误分类与生命周期事件。";
        let generated_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let serialize_slice = |slice: &[NetworkDiagnosticEntry]| -> String {
            let payload = DiagnosticExport {
                schema_version: SCHEMA_VERSION,
                generated_at: generated_at.clone(),
                runtime: DiagnosticRuntimeInfo {
                    host: "tauri-v2-rust",
                    profile: self.profile.as_str(),
                    platform: std::env::consts::OS,
                    arch: std::env::consts::ARCH,
                    app_version: app_version.to_string(),
                },
                summary: self.build_summary(&entries),
                redaction,
                entries: slice,
            };
            match self.profile {
                DiagnosticProfile::Full => serde_json::to_string_pretty(&payload).unwrap_or_default(),
                DiagnosticProfile::Lean => serde_json::to_string(&payload).unwrap_or_default(),
            }
        };

        let text = serialize_slice(&entries);
        if text.len() <= self.profile.max_export_bytes() {
            return text;
        }
        serialize_slice(&entries[..entries.len().min(self.profile.fallback_truncated_entries())])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_urls_and_auth_params() {
        let redacted = redact_diagnostic_text(
            "failed GET https://music.example.com/rest/ping.view?u=alice&t=secret&s=salt123 ok",
        );
        assert!(!redacted.contains("music.example.com"));
        assert!(!redacted.contains("secret"));
        assert!(redacted.contains("<url>"));
    }

    #[test]
    fn redacts_inline_query_without_scheme() {
        let redacted = redact_diagnostic_text("path?u=alice&t=deadbeef&s=rand&v=1.16.1");
        assert!(!redacted.contains("alice"));
        assert!(!redacted.contains("deadbeef"));
        assert!(!redacted.contains("rand"));
        assert!(redacted.contains("v=1.16.1"));
    }

    #[test]
    fn validates_whitelisted_request_contexts_and_drops_arbitrary_text() {
        assert_eq!(
            sanitize_request_context("kind=tracks,offset=500,count=500,hasQuery=false").as_deref(),
            Some("kind=tracks,offset=500,count=500,hasQuery=false")
        );
        assert_eq!(
            sanitize_request_context("src=96000Hz/2ch,out=48000Hz/2ch,seekable=true").as_deref(),
            Some("src=96000Hz/2ch,out=48000Hz/2ch,seekable=true")
        );
        assert_eq!(
            sanitize_request_context("kind=tracks,query=secret-song"),
            None
        );
        assert_eq!(sanitize_request_context("arbitrary user text"), None);
    }

    #[test]
    fn exports_schema_v6_with_summary_and_large_flac_bytes() {
        let recorder = NetworkDiagnosticRecorder::new();
        recorder.record_cover_cache_hit();
        recorder.record_cover_cache_hit();
        recorder.record_cover_cache_miss();
        recorder.record_audio_stream();
        recorder.record_audio_fallback();
        recorder.record_audio_device_rebuild();
        recorder.record_lifecycle_event("window-closed-background", ProxyMode::System);
        recorder.record(DiagnosticRecordInput {
            stage: "audio-original".to_string(),
            proxy_mode: ProxyMode::System,
            operation: Some("stream".to_string()),
            request_context: None,
            attempt: None,
            event: None,
            status: Some(206),
            content_type: Some("audio/flac".to_string()),
            response_headers_ms: Some(120),
            response_bytes: Some(85_000_000),
            queue_ms: None,
            upstream_ms: None,
            error_category: "none".to_string(),
            error_name: None,
            error_detail: None,
            duration_ms: 210_000,
        });

        let entries = recorder.list();
        assert_eq!(entries[0].response_bytes, Some(85_000_000));
        assert_eq!(entries[0].response_headers_ms, Some(120));

        let exported = recorder.export_text("0.1.0-rc.8");
        assert!(exported.contains("\"schemaVersion\": 6"));
        assert!(exported.contains("\"host\": \"tauri-v2-rust\""));
        assert!(exported.contains("\"coverCacheHits\": 2"));
        assert!(exported.contains("\"coverCacheMisses\": 1"));
        assert!(exported.contains("\"audioFallbacks\": 1"));
        assert!(exported.contains("\"audioDeviceRebuilds\": 1"));
        assert!(exported.contains("\"webviewDestroys\": 1"));
    }

    #[test]
    fn caps_entries_at_200() {
        let recorder = NetworkDiagnosticRecorder::new();
        for _ in 0..230 {
            recorder.record(DiagnosticRecordInput {
                stage: "api".to_string(),
                proxy_mode: ProxyMode::System,
                operation: Some("ping".to_string()),
                request_context: None,
                attempt: None,
                event: None,
                status: Some(200),
                content_type: Some("application/json".to_string()),
                response_headers_ms: Some(12),
                response_bytes: Some(128),
                queue_ms: None,
                upstream_ms: None,
                error_category: "none".to_string(),
                error_name: None,
                error_detail: None,
                duration_ms: 15,
            });
        }
        assert_eq!(recorder.list().len(), 200);
        let exported = recorder.export_text("0.1.0-rc.8");
        assert!(exported.contains("\"schemaVersion\": 6"));
        assert!(exported.contains("\"profile\": \"full\""));
    }

    #[test]
    fn lean_profile_drops_routine_cover_successes_keeps_summary_and_exports_compact_json() {
        let recorder = NetworkDiagnosticRecorder::with_profile(DiagnosticProfile::Lean);
        recorder.record_cover_cache_hit();
        for ms in [120u64, 240, 360] {
            recorder.record_cover_cache_miss();
            recorder.record(DiagnosticRecordInput {
                stage: "cover".to_string(),
                proxy_mode: ProxyMode::System,
                operation: Some("getCoverArt".to_string()),
                request_context: None,
                attempt: None,
                event: None,
                status: Some(200),
                content_type: Some("image/webp".to_string()),
                response_headers_ms: Some(ms),
                response_bytes: Some(32_000),
                queue_ms: Some(10),
                upstream_ms: Some(ms),
                error_category: "none".to_string(),
                error_name: None,
                error_detail: None,
                duration_ms: ms + 10,
            });
        }
        // Cover errors MUST still be kept in Lean mode
        recorder.record(DiagnosticRecordInput {
            stage: "cover".to_string(),
            proxy_mode: ProxyMode::System,
            operation: Some("getCoverArt".to_string()),
            request_context: None,
            attempt: None,
            event: None,
            status: Some(200),
            content_type: Some("image/png".to_string()),
            response_headers_ms: Some(200),
            response_bytes: Some(13_000_000),
            queue_ms: Some(0),
            upstream_ms: Some(900),
            error_category: "unexpected-content".to_string(),
            error_name: Some("SizeLimitError".to_string()),
            error_detail: Some("cover exceeded 12 MiB limit".to_string()),
            duration_ms: 900,
        });

        // Routine cover successes were omitted from entries, only the error entry remains
        assert_eq!(recorder.list().len(), 1);
        assert_eq!(recorder.list()[0].error_name.as_deref(), Some("SizeLimitError"));

        // Cap at 60 entries in Lean mode
        for _ in 0..80 {
            recorder.record(DiagnosticRecordInput {
                stage: "api".to_string(),
                proxy_mode: ProxyMode::System,
                operation: Some("ping".to_string()),
                request_context: None,
                attempt: None,
                event: None,
                status: Some(200),
                content_type: Some("application/json".to_string()),
                response_headers_ms: Some(20),
                response_bytes: Some(161),
                queue_ms: None,
                upstream_ms: None,
                error_category: "none".to_string(),
                error_name: None,
                error_detail: None,
                duration_ms: 25,
            });
        }
        assert_eq!(recorder.list().len(), 60);

        let exported = recorder.export_text("0.1.0-rc.8");
        assert!(!exported.contains("\n  "), "lean export should be compact JSON");
        assert!(exported.len() <= LEAN_MAX_EXPORT_BYTES);
        let parsed: serde_json::Value = serde_json::from_str(&exported).unwrap();
        assert_eq!(parsed["runtime"]["profile"], "lean");
        assert_eq!(parsed["summary"]["coverCacheHits"], 1);
        assert_eq!(parsed["summary"]["coverCacheMisses"], 3);
        assert_eq!(parsed["summary"]["coverUpstreamP50Ms"], 240);
        assert_eq!(parsed["summary"]["coverUpstreamP95Ms"], 360);
    }
}
