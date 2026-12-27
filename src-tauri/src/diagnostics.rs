use chrono::Utc;
use parking_lot::Mutex;
use serde::Serialize;
use uuid::Uuid;

use crate::models::{NetworkDiagnosticEntry, ProxyMode};

const MAX_ENTRIES: usize = 200;
const MAX_EXPORT_BYTES: usize = 256 * 1024;
const MAX_ERROR_DETAIL_LENGTH: usize = 200;
const MAX_OPERATION_LENGTH: usize = 64;
const MAX_ERROR_NAME_LENGTH: usize = 64;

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

fn sanitize_request_context(value: &str) -> Option<String> {
    let parts: Vec<&str> = value.split(',').collect();
    if parts.len() != 3 {
        return None;
    }
    let list_type = parts[0].strip_prefix("listType=")?;
    if list_type != "newest" && list_type != "alphabeticalByName" {
        return None;
    }
    let page: u32 = parts[1].strip_prefix("page=")?.parse().ok()?;
    let size: u32 = parts[2].strip_prefix("size=")?.parse().ok()?;
    if page < 1 || page > 9_999_999 || size < 1 || size > 100 {
        return None;
    }
    Some(format!("listType={list_type},page={page},size={size}"))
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
        "timeout" => "请求在超时时间内没有收到服务器响应，请检查网络、代理与服务器负载后重试。",
        "cancelled" => "请求已因切换连接、代理或播放项目而取消。",
        _ => "检查网络与代理设置；代理失败时 Sonavi 不会静默改为直连。",
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticExport<'a> {
    schema_version: u32,
    generated_at: String,
    redaction: &'static str,
    entries: &'a [NetworkDiagnosticEntry],
}

pub struct NetworkDiagnosticRecorder {
    entries: Mutex<Vec<NetworkDiagnosticEntry>>,
}

impl Default for NetworkDiagnosticRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl NetworkDiagnosticRecorder {
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(Vec::with_capacity(MAX_ENTRIES)),
        }
    }

    pub fn record(&self, input: DiagnosticRecordInput) {
        let request_context = input
            .request_context
            .as_deref()
            .and_then(sanitize_request_context);

        let recommendation = if input.error_category == "timeout" && input.response_headers_ms.is_some() {
            "已收到响应头，但正文读取超时；请检查反向代理响应缓冲、上游读取与服务器负载。"
        } else if input.event.as_deref() == Some("buffer-start") {
            "播放器进入缓冲；等待对应的 buffer-end 记录持续时间。"
        } else if input.event.as_deref() == Some("buffer-end") {
            "播放器已退出缓冲；请结合持续时间与相邻音频流记录判断链路稳定性。"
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
            response_bytes: input.response_bytes.map(|v| v.min(32 * 1024 * 1024)),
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
        if list.len() > MAX_ENTRIES {
            list.truncate(MAX_ENTRIES);
        }
    }

    pub fn list(&self) -> Vec<NetworkDiagnosticEntry> {
        self.entries.lock().clone()
    }

    pub fn export_text(&self) -> String {
        let entries = self.entries.lock();
        let redaction = "URL、账号、凭据、token、资源 ID 与响应正文未被记录；缓冲日志只包含事件、持续时间，端点名、白名单查询上下文与错误文本在写入前已脱敏。";
        let generated_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let full = DiagnosticExport {
            schema_version: 5,
            generated_at: generated_at.clone(),
            redaction,
            entries: &entries,
        };
        let text = serde_json::to_string_pretty(&full).unwrap_or_default();
        if text.len() <= MAX_EXPORT_BYTES {
            return text;
        }
        let clipped = DiagnosticExport {
            schema_version: 5,
            generated_at,
            redaction,
            entries: &entries[..entries.len().min(100)],
        };
        serde_json::to_string_pretty(&clipped).unwrap_or_default()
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
        let exported = recorder.export_text();
        assert!(exported.contains("\"schemaVersion\": 5"));
    }
}
