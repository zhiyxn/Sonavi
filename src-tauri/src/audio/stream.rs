use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use reqwest::Client;
use symphonia::core::io::MediaSource;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::diagnostics::{DiagnosticRecordInput, NetworkDiagnosticRecorder};
use crate::models::ProxyMode;

const CHUNK_SIZE: usize = 128 * 1024; // 128 KiB
const PINNED_HEADER_CHUNKS: u64 = 2; // First 256 KiB always kept for container headers/seek tables
const MAX_CACHED_CHUNKS: usize = 24; // ~3 MiB sliding window — never buffers whole track!
const FORWARD_SKIP_THRESHOLD: u64 = 256 * 1024;
const STREAM_OPEN_TIMEOUT: Duration = Duration::from_secs(15);
const CHUNK_READ_TIMEOUT: Duration = Duration::from_secs(30);

enum StreamMsg {
    Chunk(Vec<u8>),
    Eof,
    Error,
}

struct ActiveHttpStream {
    rx: Mutex<mpsc::Receiver<StreamMsg>>,
    cancel: CancellationToken,
    stream_pos: u64,
    pending: Vec<u8>,
    pending_offset: usize,
    eof: bool,
}

impl ActiveHttpStream {
    fn close(&self) {
        self.cancel.cancel();
    }
}

impl Drop for ActiveHttpStream {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

pub struct BoundedRangeStream {
    client: Client,
    url: Url,
    rt: Handle,
    parent_cancel: CancellationToken,
    diagnostics: Arc<NetworkDiagnosticRecorder>,
    proxy_mode: ProxyMode,
    stage: String,
    is_transcode: bool,
    accept_ranges: bool,
    content_length: Option<u64>,
    content_type: Option<String>,
    pos: u64,
    header_chunks: HashMap<u64, Vec<u8>>,
    lru_chunks: HashMap<u64, Vec<u8>>,
    lru_order: VecDeque<u64>,
    active: Option<ActiveHttpStream>,
    buffering_flag: Arc<AtomicBool>,
    // Symphonia's probe and some format readers can mask the original I/O
    // error as an unknown format or EOF. Keep just the latest terminal error kind.
    pub(super) read_failure: Arc<Mutex<Option<io::ErrorKind>>>,
}

impl BoundedRangeStream {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        client: Client,
        url: Url,
        rt: Handle,
        parent_cancel: CancellationToken,
        diagnostics: Arc<NetworkDiagnosticRecorder>,
        proxy_mode: ProxyMode,
        is_transcode: bool,
        buffering_flag: Arc<AtomicBool>,
    ) -> io::Result<Self> {
        let stage = if is_transcode {
            "audio-transcode".to_string()
        } else {
            "audio-original".to_string()
        };

        let mut stream = Self {
            client,
            url,
            rt,
            parent_cancel,
            diagnostics,
            proxy_mode,
            stage,
            is_transcode,
            accept_ranges: !is_transcode,
            content_length: None,
            content_type: None,
            pos: 0,
            header_chunks: HashMap::new(),
            lru_chunks: HashMap::new(),
            lru_order: VecDeque::new(),
            active: None,
            read_failure: Arc::new(Mutex::new(None)),
            buffering_flag,
        };

        stream.open_at(0, true)?;
        Ok(stream)
    }

    pub fn content_type(&self) -> Option<&str> {
        self.content_type.as_deref()
    }

    fn open_at(&mut self, offset: u64, initial: bool) -> io::Result<()> {
        if let Some(old) = self.active.take() {
            old.close();
        }
        *self.read_failure.lock() = None;
        if self.parent_cancel.is_cancelled() {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "stream cancelled",
            ));
        }

        let child_cancel = self.parent_cancel.child_token();
        let client = self.client.clone();
        let url = self.url.clone();
        let use_range = !self.is_transcode && (offset > 0 || initial);
        let diagnostics = self.diagnostics.clone();
        diagnostics.record_audio_stream();
        let proxy_mode = self.proxy_mode;
        let stage = self.stage.clone();
        let started = Instant::now();

        let open_result = self.rt.block_on(async {
            let mut req = client.get(url);
            if use_range {
                req = req.header(reqwest::header::RANGE, format!("bytes={offset}-"));
            }
            let send_fut = req.send();
            let resp = tokio::select! {
                _ = child_cancel.cancelled() => {
                    return Err(("cancelled", "音频流已取消。".to_string(), None, None, None));
                }
                res = tokio::time::timeout(STREAM_OPEN_TIMEOUT, send_fut) => {
                    match res {
                        Ok(Ok(r)) => r,
                        Ok(Err(err)) => {
                            let err = err.without_url();
                            let lower = err.to_string().to_ascii_lowercase();
                            let cat = if err.is_timeout() {
                                "timeout"
                            } else if lower.contains("certificate") || lower.contains("tls") || lower.contains("ssl") {
                                "certificate"
                            } else {
                                "network"
                            };
                            return Err((cat, "音频服务器连接失败。".to_string(), None, None, None));
                        }
                        Err(_) => {
                            return Err(("timeout", "音频流响应超时。".to_string(), None, None, None));
                        }
                    }
                }
            };

            let headers_ms = started.elapsed().as_millis() as u64;
            let status = resp.status().as_u16();
            let content_type = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            let content_range = resp
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            let accept_ranges_hdr = resp
                .headers()
                .get(reqwest::header::ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_ascii_lowercase().contains("bytes"))
                .unwrap_or(false);
            let content_length_hdr = resp.content_length();

            if (300..400).contains(&status) {
                return Err((
                    "http-status",
                    "音频流重定向被拒绝。".to_string(),
                    Some(status),
                    content_type,
                    Some(headers_ms),
                ));
            }
            if status != 200 && status != 206 {
                let cat = match status {
                    401 => "http-authentication",
                    403 => "http-forbidden",
                    _ => "http-status",
                };
                return Err((
                    cat,
                    format!("音频流返回 HTTP {status}"),
                    Some(status),
                    content_type,
                    Some(headers_ms),
                ));
            }

            let ct_lower = content_type
                .as_deref()
                .unwrap_or("")
                .to_ascii_lowercase();
            let valid_media = ct_lower.starts_with("audio/")
                || ct_lower.starts_with("application/octet-stream")
                || ct_lower.starts_with("video/mp4")
                || ct_lower.is_empty();
            if !valid_media {
                return Err((
                    "unexpected-content",
                    "服务器返回了非音频媒体类型。".to_string(),
                    Some(status),
                    content_type,
                    Some(headers_ms),
                ));
            }

            let total_len = content_range
                .as_deref()
                .and_then(parse_total_from_content_range)
                .or_else(|| {
                    if status == 200 {
                        content_length_hdr
                    } else {
                        None
                    }
                });
            let actual_start = if status == 206 { offset } else { 0 };
            let supports_ranges = status == 206 || accept_ranges_hdr;

            Ok((
                resp,
                status,
                content_type,
                total_len,
                actual_start,
                supports_ranges,
                headers_ms,
            ))
        });

        let (resp, status, content_type, total_len, actual_start, supports_ranges, headers_ms) =
            match open_result {
                Ok(tuple) => tuple,
                Err((cat, msg, status, ct, response_headers_ms)) => {
                    diagnostics.record(DiagnosticRecordInput {
                        stage,
                        proxy_mode,
                        operation: Some("stream".to_string()),
                        request_context: None,
                        attempt: None,
                        event: None,
                        status,
                        content_type: ct,
                        response_headers_ms,
                        response_bytes: None,
                        queue_ms: None,
                        upstream_ms: None,
                        error_category: cat.to_string(),
                        error_name: Some("AudioStreamError".to_string()),
                        error_detail: Some(msg.clone()),
                        duration_ms: started.elapsed().as_millis() as u64,
                    });
                    let kind = if cat == "cancelled" {
                        io::ErrorKind::Interrupted
                    } else if cat == "timeout" {
                        io::ErrorKind::TimedOut
                    } else {
                        io::ErrorKind::Other
                    };
                    if cat != "cancelled" {
                        *self.read_failure.lock() = Some(kind);
                    }
                    return Err(io::Error::new(kind, msg));
                }
            };

        if initial {
            self.content_type = content_type.clone();
            self.content_length = total_len;
            self.accept_ranges = !self.is_transcode && supports_ranges;
        } else if self.content_length.is_none() {
            self.content_length = total_len;
        }

        // Bounded async channel (16 chunks * ~64KB = ~1MB max in flight) for non-blocking backpressure
        let (tx, rx) = mpsc::channel::<StreamMsg>(16);
        let pump_cancel = child_cancel.clone();
        let pump_diag = diagnostics.clone();
        let pump_stage = stage.clone();
        let pump_ct = content_type.clone();

        self.rt.spawn(async move {
            use futures_util::StreamExt;
            let mut body = resp.bytes_stream();
            let mut total_bytes: u64 = 0;
            let record_pump = |category: &str,
                               error_name: Option<&str>,
                               error_detail: Option<String>,
                               bytes: u64| {
                pump_diag.record(DiagnosticRecordInput {
                    stage: pump_stage.clone(),
                    proxy_mode,
                    operation: Some("stream".to_string()),
                    request_context: None,
                    attempt: None,
                    event: None,
                    status: Some(status),
                    content_type: pump_ct.clone(),
                    response_headers_ms: Some(headers_ms),
                    response_bytes: Some(bytes),
                    queue_ms: None,
                    upstream_ms: None,
                    error_category: category.to_string(),
                    error_name: error_name.map(|s| s.to_string()),
                    error_detail,
                    duration_ms: started.elapsed().as_millis() as u64,
                });
            };
            loop {
                tokio::select! {
                    biased;
                    _ = pump_cancel.cancelled() => {
                        record_pump("cancelled", None, None, total_bytes);
                        return;
                    }
                    next = body.next() => {
                        match next {
                            Some(Ok(bytes)) => {
                                total_bytes += bytes.len() as u64;
                                let send_res = tokio::select! {
                                    biased;
                                    _ = pump_cancel.cancelled() => {
                                        record_pump("cancelled", None, None, total_bytes);
                                        return;
                                    }
                                    res = tx.send(StreamMsg::Chunk(bytes.to_vec())) => res,
                                };
                                if send_res.is_err() {
                                    record_pump("cancelled", None, None, total_bytes);
                                    return;
                                }
                            }
                            Some(Err(err)) => {
                                let msg = err.without_url().to_string();
                                record_pump("broken-stream", Some("StreamError"), Some(msg), total_bytes);
                                tokio::select! {
                                    biased;
                                    _ = pump_cancel.cancelled() => {}
                                    _ = tx.send(StreamMsg::Error) => {}
                                }
                                return;
                            }
                            None => {
                                record_pump("none", None, None, total_bytes);
                                tokio::select! {
                                    biased;
                                    _ = pump_cancel.cancelled() => {}
                                    _ = tx.send(StreamMsg::Eof) => {}
                                }
                                return;
                            }
                        }
                    }
                }
            }
        });

        self.active = Some(ActiveHttpStream {
            rx: Mutex::new(rx),
            cancel: child_cancel,
            stream_pos: actual_start,
            pending: Vec::new(),
            pending_offset: 0,
            eof: false,
        });

        // If server ignored Range and returned 200 from 0 when we asked for offset > 0, skip forward
        if actual_start < offset {
            self.skip_active_to(offset)?;
        }

        Ok(())
    }

    fn get_cached_chunk(&mut self, idx: u64) -> Option<&[u8]> {
        if let Some(chunk) = self.header_chunks.get(&idx) {
            return Some(chunk.as_slice());
        }
        if self.lru_chunks.contains_key(&idx) {
            if let Some(pos) = self.lru_order.iter().position(|&v| v == idx) {
                self.lru_order.remove(pos);
                self.lru_order.push_back(idx);
            }
            return self.lru_chunks.get(&idx).map(|v| v.as_slice());
        }
        None
    }

    fn insert_chunk(&mut self, idx: u64, data: Vec<u8>) {
        if data.is_empty() {
            return;
        }
        if idx < PINNED_HEADER_CHUNKS {
            self.header_chunks.insert(idx, data);
            return;
        }
        if !self.lru_chunks.contains_key(&idx) {
            self.lru_order.push_back(idx);
        }
        self.lru_chunks.insert(idx, data);
        while self.lru_chunks.len() > MAX_CACHED_CHUNKS {
            if let Some(oldest) = self.lru_order.pop_front() {
                self.lru_chunks.remove(&oldest);
            } else {
                break;
            }
        }
    }

    fn read_from_active(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let Some(active) = self.active.as_mut() else {
            return Ok(0);
        };
        if active.pending_offset < active.pending.len() {
            let avail = &active.pending[active.pending_offset..];
            let n = avail.len().min(dst.len());
            dst[..n].copy_from_slice(&avail[..n]);
            active.pending_offset += n;
            active.stream_pos += n as u64;
            return Ok(n);
        }
        if active.eof {
            return Ok(0);
        }

        let wait_started = Instant::now();
        loop {
            if self.parent_cancel.is_cancelled() {
                self.buffering_flag.store(false, Ordering::SeqCst);
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
            }
            let rx = active.rx.get_mut();
            let recv_result = self.rt.block_on(async {
                tokio::select! {
                    biased;
                    _ = self.parent_cancel.cancelled() => Err(true),
                    res = tokio::time::timeout(Duration::from_millis(120), rx.recv()) => match res {
                        Ok(Some(msg)) => Ok(Some(msg)),
                        Ok(None) => Ok(None),
                        Err(_) => Err(false),
                    }
                }
            });
            match recv_result {
                Ok(Some(StreamMsg::Chunk(bytes))) => {
                    self.buffering_flag.store(false, Ordering::SeqCst);
                    *self.read_failure.lock() = None;
                    if bytes.is_empty() {
                        continue;
                    }
                    let n = bytes.len().min(dst.len());
                    dst[..n].copy_from_slice(&bytes[..n]);
                    if n < bytes.len() {
                        active.pending = bytes;
                        active.pending_offset = n;
                    } else {
                        active.pending.clear();
                        active.pending_offset = 0;
                    }
                    active.stream_pos += n as u64;
                    return Ok(n);
                }
                Ok(Some(StreamMsg::Eof)) => {
                    self.buffering_flag.store(false, Ordering::SeqCst);
                    active.eof = true;
                    return Ok(0);
                }
                // Only an explicit Eof is a normal end. A failed or lost producer
                // must reach the decoder's stream recovery path, not Ended.
                Ok(Some(StreamMsg::Error)) | Ok(None) => {
                    self.buffering_flag.store(false, Ordering::SeqCst);
                    if self.parent_cancel.is_cancelled() {
                        return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                    }
                    *self.read_failure.lock() = Some(io::ErrorKind::ConnectionAborted);
                    return Err(io::Error::new(
                        io::ErrorKind::ConnectionAborted,
                        "音频传输中断。",
                    ));
                }
                Err(true) => {
                    self.buffering_flag.store(false, Ordering::SeqCst);
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                }
                Err(false) => {
                    if wait_started.elapsed() >= Duration::from_millis(300) {
                        self.buffering_flag.store(true, Ordering::SeqCst);
                    }
                    if wait_started.elapsed() >= CHUNK_READ_TIMEOUT {
                        self.buffering_flag.store(false, Ordering::SeqCst);
                        *self.read_failure.lock() = Some(io::ErrorKind::TimedOut);
                        return Err(io::Error::new(io::ErrorKind::TimedOut, "音频流缓冲超时。"));
                    }
                }
            }
        }
    }

    fn skip_active_to(&mut self, target: u64) -> io::Result<()> {
        let mut scratch = vec![0u8; 32 * 1024];
        loop {
            let cur = self.active.as_ref().map(|a| a.stream_pos).unwrap_or(target);
            if cur >= target {
                break;
            }
            let want = ((target - cur) as usize).min(scratch.len());
            let n = self.read_from_active(&mut scratch[..want])?;
            if n == 0 {
                break;
            }
        }
        Ok(())
    }

    fn fill_chunk(&mut self, chunk_idx: u64) -> io::Result<()> {
        let chunk_start = chunk_idx * CHUNK_SIZE as u64;
        let active_pos = self.active.as_ref().map(|a| a.stream_pos);
        let active_eof = self.active.as_ref().map(|a| a.eof).unwrap_or(true);

        let needs_reopen = match active_pos {
            Some(p) if !active_eof && p == chunk_start => false,
            Some(p)
                if !active_eof
                    && p < chunk_start
                    && (chunk_start - p) <= FORWARD_SKIP_THRESHOLD =>
            {
                self.skip_active_to(chunk_start)?;
                false
            }
            _ => true,
        };

        let mut reopened = needs_reopen;
        if needs_reopen {
            if !self.accept_ranges && chunk_start > 0 {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "当前流不支持字节范围跳转。",
                ));
            }
            self.open_at(chunk_start, false)?;
        }

        let mut buf = Vec::with_capacity(CHUNK_SIZE);
        let mut tmp = vec![0u8; 32 * 1024];
        while buf.len() < CHUNK_SIZE {
            let want = (CHUNK_SIZE - buf.len()).min(tmp.len());
            let n = self.read_from_active(&mut tmp[..want])?;
            if n == 0 {
                if buf.is_empty()
                    && !reopened
                    && self.accept_ranges
                    && self.content_length.is_some_and(|len| chunk_start < len)
                {
                    reopened = true;
                    self.open_at(chunk_start, false)?;
                    continue;
                }
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        if !buf.is_empty() {
            self.insert_chunk(chunk_idx, buf);
        }
        Ok(())
    }
}

impl Read for BoundedRangeStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if let Some(len) = self.content_length {
            if self.pos >= len {
                return Ok(0);
            }
        }

        if self.is_transcode {
            // Sequential uncached read for transcode streams
            let n = self.read_from_active(buf)?;
            self.pos += n as u64;
            return Ok(n);
        }

        let chunk_idx = self.pos / CHUNK_SIZE as u64;
        let offset_in_chunk = (self.pos % CHUNK_SIZE as u64) as usize;

        if self.get_cached_chunk(chunk_idx).is_none() {
            self.fill_chunk(chunk_idx)?;
        }

        let Some(chunk) = self.get_cached_chunk(chunk_idx) else {
            return Ok(0);
        };
        if offset_in_chunk >= chunk.len() {
            return Ok(0);
        }
        let avail = &chunk[offset_in_chunk..];
        let n = avail.len().min(buf.len());
        buf[..n].copy_from_slice(&avail[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for BoundedRangeStream {
    fn seek(&mut self, style: SeekFrom) -> io::Result<u64> {
        if self.is_transcode || !self.accept_ranges {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "transcode stream does not support byte seek",
            ));
        }
        let next: i64 = match style {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::Current(delta) => (self.pos as i64) + delta,
            SeekFrom::End(delta) => {
                let len = self.content_length.ok_or_else(|| {
                    io::Error::new(io::ErrorKind::Unsupported, "unknown content length")
                })?;
                (len as i64) + delta
            }
        };
        if next < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "negative seek position",
            ));
        }
        self.pos = next as u64;
        Ok(self.pos)
    }
}

impl MediaSource for BoundedRangeStream {
    fn is_seekable(&self) -> bool {
        !self.is_transcode && self.accept_ranges && self.content_length.is_some()
    }

    fn byte_len(&self) -> Option<u64> {
        self.content_length
    }
}

fn parse_total_from_content_range(header: &str) -> Option<u64> {
    let (_, total_part) = header.split_once('/')?;
    let trimmed = total_part.trim();
    if trimmed == "*" {
        return None;
    }
    trimmed.parse::<u64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_content_range_total() {
        assert_eq!(
            parse_total_from_content_range("bytes 0-1023/4096"),
            Some(4096)
        );
        assert_eq!(parse_total_from_content_range("bytes 0-1023/*"), None);
    }

    #[test]
    fn truncated_http_body_is_not_a_natural_end() {
        use std::io::Write;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!("http://{}/stream", server.local_addr().unwrap())).unwrap();
        let responder = std::thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let mut request = [0; 4096];
            assert!(socket.read(&mut request).unwrap() > 0);
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", CHUNK_SIZE * 2).unwrap();
            socket.write_all(&vec![0; CHUNK_SIZE]).unwrap();
        });
        let mut stream = BoundedRangeStream::open(
            Client::builder().no_proxy().build().unwrap(),
            url,
            rt.handle().clone(),
            CancellationToken::new(),
            Arc::new(NetworkDiagnosticRecorder::new()),
            ProxyMode::Direct,
            false,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        stream.read_exact(&mut vec![0; CHUNK_SIZE]).unwrap();
        let error = stream.read(&mut [0; 8]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::ConnectionAborted);
        responder.join().unwrap();
    }

    #[test]
    fn transport_error_is_not_a_natural_end() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = mpsc::channel(1);
        tx.try_send(StreamMsg::Error).ok().unwrap();
        let mut stream = BoundedRangeStream {
            client: Client::new(),
            url: Url::parse("https://example.invalid").unwrap(),
            rt: rt.handle().clone(),
            parent_cancel: CancellationToken::new(),
            diagnostics: Arc::new(NetworkDiagnosticRecorder::new()),
            proxy_mode: ProxyMode::Direct,
            stage: String::new(),
            is_transcode: false,
            accept_ranges: true,
            content_length: Some(131072),
            content_type: None,
            pos: 0,
            header_chunks: HashMap::new(),
            lru_chunks: HashMap::new(),
            lru_order: VecDeque::new(),
            buffering_flag: Arc::new(AtomicBool::new(false)),
            read_failure: Arc::new(Mutex::new(None)),
            active: Some(ActiveHttpStream {
                rx: Mutex::new(rx),
                cancel: CancellationToken::new(),
                stream_pos: 0,
                pending: Vec::new(),
                pending_offset: 0,
                eof: false,
            }),
        };
        let err = stream.read(&mut [0u8; 32]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::ConnectionAborted);
    }

    #[test]
    fn range_reopen_failure_records_read_failure_and_success_clears_it() {
        use std::io::Write;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!("http://{}/stream", server.local_addr().unwrap())).unwrap();
        let total = CHUNK_SIZE * 3;
        let responder = std::thread::spawn(move || {
            for attempt in 0..3 {
                let (mut socket, _) = server.accept().unwrap();
                let mut req = [0; 4096];
                assert!(socket.read(&mut req).unwrap() > 0);
                if attempt == 0 {
                    write!(
                        socket,
                        "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/flac\r\nAccept-Ranges: bytes\r\nContent-Range: bytes 0-{}/{total}\r\nContent-Length: {CHUNK_SIZE}\r\nConnection: close\r\n\r\n",
                        CHUNK_SIZE - 1
                    )
                    .unwrap();
                    socket.write_all(&vec![1u8; CHUNK_SIZE]).unwrap();
                } else if attempt == 1 {
                    write!(
                        socket,
                        "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                    .unwrap();
                } else {
                    let start = CHUNK_SIZE;
                    let end = CHUNK_SIZE * 2 - 1;
                    write!(
                        socket,
                        "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/flac\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {CHUNK_SIZE}\r\nConnection: close\r\n\r\n"
                    )
                    .unwrap();
                    socket.write_all(&vec![2u8; CHUNK_SIZE]).unwrap();
                }
            }
        });

        let mut stream = BoundedRangeStream::open(
            Client::builder().no_proxy().build().unwrap(),
            url,
            rt.handle().clone(),
            CancellationToken::new(),
            Arc::new(NetworkDiagnosticRecorder::new()),
            ProxyMode::Direct,
            false,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        stream.read_exact(&mut vec![0u8; CHUNK_SIZE]).unwrap();
        assert_eq!(*stream.read_failure.lock(), None);

        // Second chunk fails with HTTP 500 -> read_failure must be recorded
        assert!(stream.read(&mut [0u8; 16]).is_err());
        assert_eq!(*stream.read_failure.lock(), Some(io::ErrorKind::Other));

        // Retrying the same chunk succeeds -> read_failure must be cleared
        let mut buf = [0u8; 16];
        assert_eq!(stream.read(&mut buf).unwrap(), 16);
        assert_eq!(buf, [2u8; 16]);
        assert_eq!(*stream.read_failure.lock(), None);
        responder.join().unwrap();
    }
}
