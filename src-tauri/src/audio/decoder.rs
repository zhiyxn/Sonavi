use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use reqwest::Client;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;
use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::audio::stream::BoundedRangeStream;
use crate::diagnostics::{DiagnosticRecordInput, NetworkDiagnosticRecorder};
use crate::models::ProxyMode;

const MAX_PCM_BUFFER_SAMPLES: usize = 65_536; // ~0.34s @ 48kHz stereo (~256 KiB RAM)

#[derive(Debug, Clone)]
pub enum DecodeEvent {
    Ready {
        generation_id: u64,
        duration_secs: Option<f64>,
    },
    Playing {
        generation_id: u64,
    },
    Paused {
        generation_id: u64,
    },
    Buffering {
        generation_id: u64,
        active: bool,
    },
    Progress {
        generation_id: u64,
        segment_secs: f64,
    },
    Ended {
        generation_id: u64,
    },
    Error {
        generation_id: u64,
        reason: &'static str,
        message: String,
        can_fallback: bool,
    },
}

pub struct PlaybackControl {
    pub paused: AtomicBool,
    pub volume_bits: AtomicU32,
    pub cancel: CancellationToken,
    pub pending_seek: Mutex<Option<f64>>,
    pub buffering: Arc<AtomicBool>,
}

impl PlaybackControl {
    pub fn new(start_paused: bool, volume: f32) -> Arc<Self> {
        Arc::new(Self {
            paused: AtomicBool::new(start_paused),
            volume_bits: AtomicU32::new(volume.clamp(0.0, 1.0).to_bits()),
            cancel: CancellationToken::new(),
            pending_seek: Mutex::new(None),
            buffering: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn set_volume(&self, vol: f32) {
        self.volume_bits
            .store(vol.clamp(0.0, 1.0).to_bits(), Ordering::SeqCst);
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    pub fn request_seek(&self, seconds: f64) {
        *self.pending_seek.lock() = Some(seconds.max(0.0));
    }
}

pub struct DecodeJobConfig {
    pub generation_id: u64,
    pub client: Client,
    pub url: Url,
    pub content_type_hint: Option<String>,
    pub is_transcode: bool,
    pub initial_seek_secs: Option<f64>,
    pub rt: Handle,
    pub diagnostics: Arc<NetworkDiagnosticRecorder>,
    pub proxy_mode: ProxyMode,
    pub control: Arc<PlaybackControl>,
    pub on_event: Arc<dyn Fn(DecodeEvent) + Send + Sync>,
}

pub fn spawn_decode_thread(cfg: DecodeJobConfig) {
    std::thread::Builder::new()
        .name(format!("sonavi-audio-{}", cfg.generation_id))
        .spawn(move || {
            run_decode_job(cfg);
        })
        .expect("spawn audio decode thread");
}

fn extension_from_content_type(ct: Option<&str>) -> Option<&'static str> {
    let normalized = ct?.split(';').next()?.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "audio/mpeg" | "audio/mp3" => Some("mp3"),
        "audio/flac" | "audio/x-flac" => Some("flac"),
        "audio/wav" | "audio/x-wav" | "audio/wave" => Some("wav"),
        "audio/aac" => Some("aac"),
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => Some("m4a"),
        "audio/ogg" | "audio/vorbis" => Some("ogg"),
        "audio/aiff" | "audio/x-aiff" => Some("aiff"),
        _ => None,
    }
}

fn run_decode_job(cfg: DecodeJobConfig) {
    let gen_id = cfg.generation_id;
    let ctrl = cfg.control.clone();
    let emit = |ev: DecodeEvent| (cfg.on_event)(ev);
    let job_started = Instant::now();

    let stream = match BoundedRangeStream::open(
        cfg.client.clone(),
        cfg.url.clone(),
        cfg.rt.clone(),
        ctrl.cancel.clone(),
        cfg.diagnostics.clone(),
        cfg.proxy_mode,
        cfg.is_transcode,
        ctrl.buffering.clone(),
    ) {
        Ok(s) => s,
        Err(err) => {
            if ctrl.cancel.is_cancelled() {
                return;
            }
            let reason = if err.kind() == std::io::ErrorKind::TimedOut {
                "buffer-timeout"
            } else {
                "stream"
            };
            emit(DecodeEvent::Error {
                generation_id: gen_id,
                reason,
                message: if reason == "buffer-timeout" {
                    "音频流响应超时。"
                } else {
                    "音频流加载失败，请检查网络和服务器。"
                }
                .to_string(),
                can_fallback: false,
            });
            return;
        }
    };

    let mut hint = Hint::new();
    let seekable = stream.is_seekable();
    let detected_ct = stream
        .content_type()
        .map(|s| s.to_string())
        .or_else(|| cfg.content_type_hint.clone());
    if let Some(ext) = extension_from_content_type(detected_ct.as_deref()) {
        hint.with_extension(ext);
    }
    if let Some(ref ct) = detected_ct {
        if let Some(mime) = ct.split(';').next() {
            hint.mime_type(mime.trim());
        }
    }

    let read_failure = stream.read_failure.clone();
    let mss = MediaSourceStream::new(Box::new(stream), Default::default());
    let probed = match symphonia::default::get_probe().format(
        &hint,
        mss,
        &FormatOptions {
            enable_gapless: true,
            ..Default::default()
        },
        &MetadataOptions::default(),
    ) {
        Ok(p) => p,
        Err(err) => {
            if ctrl.cancel.is_cancelled() {
                return;
            }
            let (reason, category, message) = match read_failure.lock().take() {
                Some(std::io::ErrorKind::TimedOut) => {
                    ("buffer-timeout", "timeout", "音频缓冲超时。")
                }
                Some(_) => ("stream", "broken-stream", "音频传输中断，请重试。"),
                None => ("decode", "decode", "无法解析音频格式。"),
            };
            cfg.diagnostics.record(DiagnosticRecordInput {
                stage: "audio-decode".to_string(),
                proxy_mode: cfg.proxy_mode,
                operation: Some("symphonia".to_string()),
                request_context: None,
                attempt: None,
                event: None,
                status: None,
                content_type: detected_ct.clone(),
                response_headers_ms: None,
                response_bytes: None,
                queue_ms: None,
                upstream_ms: None,
                error_category: category.to_string(),
                error_name: Some("ProbeError".to_string()),
                error_detail: Some(err.to_string()),
                duration_ms: job_started.elapsed().as_millis() as u64,
            });
            emit(DecodeEvent::Error {
                generation_id: gen_id,
                reason,
                message: message.to_string(),
                can_fallback: reason == "decode" && !cfg.is_transcode,
            });
            return;
        }
    };

    let mut format = probed.format;
    let Some(track) = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
    else {
        cfg.diagnostics.record(DiagnosticRecordInput {
            stage: "audio-decode".to_string(),
            proxy_mode: cfg.proxy_mode,
            operation: Some("symphonia".to_string()),
            request_context: None,
            attempt: None,
            event: None,
            status: None,
            content_type: detected_ct.clone(),
            response_headers_ms: None,
            response_bytes: None,
            queue_ms: None,
            upstream_ms: None,
            error_category: "decode".to_string(),
            error_name: Some("NoAudioTrack".to_string()),
            error_detail: Some("no decodable audio track found".to_string()),
            duration_ms: job_started.elapsed().as_millis() as u64,
        });
        emit(DecodeEvent::Error {
            generation_id: gen_id,
            reason: "decode",
            message: "音频文件中未找到可解码音轨。".to_string(),
            can_fallback: !cfg.is_transcode,
        });
        return;
    };

    let track_id = track.id;
    let codec_params = track.codec_params.clone();
    let time_base = codec_params.time_base;
    let src_sample_rate = codec_params.sample_rate.unwrap_or(44_100);
    let src_channels = codec_params.channels.map(|c| c.count()).unwrap_or(2).max(1);
    let probed_duration = codec_params
        .n_frames
        .map(|frames| frames as f64 / src_sample_rate as f64);

    let mut decoder =
        match symphonia::default::get_codecs().make(&codec_params, &DecoderOptions::default()) {
            Ok(d) => d,
            Err(err) => {
                if ctrl.cancel.is_cancelled() {
                    return;
                }
                cfg.diagnostics.record(DiagnosticRecordInput {
                    stage: "audio-decode".to_string(),
                    proxy_mode: cfg.proxy_mode,
                    operation: Some("symphonia".to_string()),
                    request_context: None,
                    attempt: None,
                    event: None,
                    status: None,
                    content_type: detected_ct.clone(),
                    response_headers_ms: None,
                    response_bytes: None,
                    queue_ms: None,
                    upstream_ms: None,
                    error_category: "decode".to_string(),
                    error_name: Some("CodecError".to_string()),
                    error_detail: Some(err.to_string()),
                    duration_ms: job_started.elapsed().as_millis() as u64,
                });
                emit(DecodeEvent::Error {
                    generation_id: gen_id,
                    reason: "decode",
                    message: format!("不支持的音频编码格式：{err}"),
                    can_fallback: !cfg.is_transcode,
                });
                return;
            }
        };

    // Open CPAL default output device
    let pcm_buffer: Arc<Mutex<VecDeque<f32>>> =
        Arc::new(Mutex::new(VecDeque::with_capacity(MAX_PCM_BUFFER_SAMPLES)));
    let device_error = Arc::new(AtomicBool::new(false));

    let (mut output_stream, mut out_sample_rate, mut out_channels) =
        match build_cpal_output(pcm_buffer.clone(), ctrl.clone(), device_error.clone()) {
            Ok(res) => res,
            Err(err) => {
                cfg.diagnostics.record(DiagnosticRecordInput {
                    stage: "audio-output".to_string(),
                    proxy_mode: cfg.proxy_mode,
                    operation: Some("cpal".to_string()),
                    request_context: None,
                    attempt: None,
                    event: None,
                    status: None,
                    content_type: detected_ct.clone(),
                    response_headers_ms: None,
                    response_bytes: None,
                    queue_ms: None,
                    upstream_ms: None,
                    error_category: "audio-device".to_string(),
                    error_name: Some("AudioDeviceError".to_string()),
                    error_detail: Some(err.clone()),
                    duration_ms: job_started.elapsed().as_millis() as u64,
                });
                emit(DecodeEvent::Error {
                    generation_id: gen_id,
                    reason: "device",
                    message: format!("音频输出设备初始化失败：{err}"),
                    can_fallback: false,
                });
                return;
            }
        };

    if let Some(seek_secs) = cfg.initial_seek_secs {
        if seek_secs > 0.0 && !cfg.is_transcode {
            if let Err(err) = format.seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: Time::from(seek_secs),
                    track_id: Some(track_id),
                },
            ) {
                if ctrl.cancel.is_cancelled() {
                    return;
                }
                let (reason, category, message) = match read_failure.lock().take() {
                    Some(std::io::ErrorKind::TimedOut) => {
                        ("buffer-timeout", "timeout", "音频缓冲超时。")
                    }
                    Some(_) => ("stream", "broken-stream", "音频传输中断，请重试。"),
                    None => ("seek", "decode", "无法恢复播放位置，请从头播放。"),
                };
                cfg.diagnostics.record(DiagnosticRecordInput {
                    stage: "audio-decode".to_string(),
                    proxy_mode: cfg.proxy_mode,
                    operation: Some("symphonia".to_string()),
                    request_context: None,
                    attempt: None,
                    event: None,
                    status: None,
                    content_type: detected_ct.clone(),
                    response_headers_ms: None,
                    response_bytes: None,
                    queue_ms: None,
                    upstream_ms: None,
                    error_category: category.to_string(),
                    error_name: Some("InitialSeekError".to_string()),
                    error_detail: Some(err.to_string()),
                    duration_ms: job_started.elapsed().as_millis() as u64,
                });
                emit(DecodeEvent::Error {
                    generation_id: gen_id,
                    reason,
                    message: message.into(),
                    can_fallback: false,
                });
                return;
            }
            decoder.reset();
        }
    }

    cfg.diagnostics.record(DiagnosticRecordInput {
        stage: "audio-decode".to_string(),
        proxy_mode: cfg.proxy_mode,
        operation: Some("symphonia".to_string()),
        request_context: Some(format!(
            "src={src_sample_rate}Hz/{src_channels}ch,out={out_sample_rate}Hz/{out_channels}ch,seekable={seekable}"
        )),
        attempt: None,
        event: Some("decode-ready".to_string()),
        status: None,
        content_type: detected_ct.clone(),
        response_headers_ms: None,
        response_bytes: None,
        queue_ms: None,
        upstream_ms: None,
        error_category: "none".to_string(),
        error_name: None,
        error_detail: None,
        duration_ms: job_started.elapsed().as_millis() as u64,
    });

    emit(DecodeEvent::Ready {
        generation_id: gen_id,
        duration_secs: probed_duration,
    });

    if ctrl.paused.load(Ordering::Relaxed) {
        emit(DecodeEvent::Paused {
            generation_id: gen_id,
        });
    } else {
        emit(DecodeEvent::Playing {
            generation_id: gen_id,
        });
    }

    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut current_secs = cfg.initial_seek_secs.unwrap_or(0.0);
    let mut last_progress_emit = Instant::now();
    let mut was_paused = ctrl.paused.load(Ordering::Relaxed);
    let mut was_buffering = false;
    let mut buffer_started_at: Option<Instant> = None;

    loop {
        if ctrl.cancel.is_cancelled() {
            drop(output_stream);
            return;
        }

        // Handle audio device hot-plug / error by rebuilding once
        if device_error.swap(false, Ordering::SeqCst) {
            drop(output_stream);
            let rebuild_started = Instant::now();
            match build_cpal_output(pcm_buffer.clone(), ctrl.clone(), device_error.clone()) {
                Ok((s, sr, ch)) => {
                    output_stream = s;
                    out_sample_rate = sr;
                    out_channels = ch;
                    cfg.diagnostics.record_audio_device_rebuild();
                    cfg.diagnostics.record(DiagnosticRecordInput {
                        stage: "audio-output".to_string(),
                        proxy_mode: cfg.proxy_mode,
                        operation: Some("cpal".to_string()),
                        request_context: Some(format!(
                            "src={src_sample_rate}Hz/{src_channels}ch,out={out_sample_rate}Hz/{out_channels}ch,seekable={seekable}"
                        )),
                        attempt: None,
                        event: Some("device-rebuild".to_string()),
                        status: None,
                        content_type: detected_ct.clone(),
                        response_headers_ms: None,
                        response_bytes: None,
                        queue_ms: None,
                        upstream_ms: None,
                        error_category: "none".to_string(),
                        error_name: None,
                        error_detail: None,
                        duration_ms: rebuild_started.elapsed().as_millis() as u64,
                    });
                }
                Err(err) => {
                    cfg.diagnostics.record(DiagnosticRecordInput {
                        stage: "audio-output".to_string(),
                        proxy_mode: cfg.proxy_mode,
                        operation: Some("cpal".to_string()),
                        request_context: None,
                        attempt: None,
                        event: None,
                        status: None,
                        content_type: detected_ct.clone(),
                        response_headers_ms: None,
                        response_bytes: None,
                        queue_ms: None,
                        upstream_ms: None,
                        error_category: "audio-device".to_string(),
                        error_name: Some("AudioDeviceError".to_string()),
                        error_detail: Some(err.clone()),
                        duration_ms: rebuild_started.elapsed().as_millis() as u64,
                    });
                    emit(DecodeEvent::Error {
                        generation_id: gen_id,
                        reason: "device",
                        message: format!("音频输出设备不可用：{err}"),
                        can_fallback: false,
                    });
                    return;
                }
            }
        }

        let is_paused = ctrl.paused.load(Ordering::Relaxed);
        if is_paused != was_paused {
            was_paused = is_paused;
            if is_paused {
                emit(DecodeEvent::Paused {
                    generation_id: gen_id,
                });
            } else {
                emit(DecodeEvent::Playing {
                    generation_id: gen_id,
                });
            }
        }

        // Check buffering flag & 30s watchdog
        let is_buffering = ctrl.buffering.load(Ordering::Relaxed);
        if is_buffering && !was_buffering {
            was_buffering = true;
            buffer_started_at = Some(Instant::now());
            emit(DecodeEvent::Buffering {
                generation_id: gen_id,
                active: true,
            });
        } else if !is_buffering && was_buffering {
            was_buffering = false;
            buffer_started_at = None;
            emit(DecodeEvent::Buffering {
                generation_id: gen_id,
                active: false,
            });
        }
        if let Some(started) = buffer_started_at {
            if started.elapsed() >= Duration::from_secs(30) {
                cfg.diagnostics.record(DiagnosticRecordInput {
                    stage: "audio-decode".to_string(),
                    proxy_mode: cfg.proxy_mode,
                    operation: Some("symphonia".to_string()),
                    request_context: None,
                    attempt: None,
                    event: None,
                    status: None,
                    content_type: detected_ct.clone(),
                    response_headers_ms: None,
                    response_bytes: None,
                    queue_ms: None,
                    upstream_ms: None,
                    error_category: "timeout".to_string(),
                    error_name: Some("BufferWatchdogTimeout".to_string()),
                    error_detail: Some("audio buffering exceeded 30s".to_string()),
                    duration_ms: started.elapsed().as_millis() as u64,
                });
                emit(DecodeEvent::Error {
                    generation_id: gen_id,
                    reason: "buffer-timeout",
                    message: "音频缓冲超过 30 秒，已停止等待。".to_string(),
                    can_fallback: false,
                });
                drop(output_stream);
                return;
            }
        }

        // Handle pending native seek
        if let Some(seek_target) = ctrl.pending_seek.lock().take() {
            if !cfg.is_transcode {
                match format.seek(
                    SeekMode::Accurate,
                    SeekTo::Time {
                        time: Time::from(seek_target),
                        track_id: Some(track_id),
                    },
                ) {
                    Ok(seeked) => {
                        decoder.reset();
                        pcm_buffer.lock().clear();
                        if let Some(tb) = time_base {
                            let t = tb.calc_time(seeked.actual_ts);
                            current_secs = t.seconds as f64 + t.frac;
                        } else {
                            current_secs = seek_target;
                        }
                        emit(DecodeEvent::Progress {
                            generation_id: gen_id,
                            segment_secs: current_secs,
                        });
                    }
                    Err(_) => {
                        // Clear any transient transport error recorded during an ignored seek
                        // so a later natural EOF or reset is not misclassified as a stream break.
                        *read_failure.lock() = None;
                    }
                }
            }
        }

        // Sleep lightly if paused or PCM buffer is full
        if is_paused || pcm_buffer.lock().len() >= MAX_PCM_BUFFER_SAMPLES {
            std::thread::sleep(Duration::from_millis(12));
            continue;
        }

        let result = format.next_packet();
        // Preserve transport failures even when the format reader maps them to EOF.
        let result = match (result, read_failure.lock().take()) {
            (Err(SymphoniaError::ResetRequired), _) => Err(SymphoniaError::ResetRequired),
            (Err(_), Some(kind)) => Err(SymphoniaError::IoError(kind.into())),
            (result, _) => result,
        };
        let packet = match result {
            Ok(pkt) => pkt,
            Err(SymphoniaError::IoError(ref err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                // Drain remaining PCM buffer cleanly before signaling Ended
                while !pcm_buffer.lock().is_empty() && !ctrl.cancel.is_cancelled() {
                    if ctrl.paused.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(20));
                        continue;
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                if !ctrl.cancel.is_cancelled() {
                    emit(DecodeEvent::Ended {
                        generation_id: gen_id,
                    });
                }
                drop(output_stream);
                return;
            }
            Err(SymphoniaError::IoError(ref err))
                if err.kind() == std::io::ErrorKind::Interrupted =>
            {
                drop(output_stream);
                return;
            }
            Err(SymphoniaError::IoError(ref err)) if err.kind() == std::io::ErrorKind::TimedOut => {
                cfg.diagnostics.record(DiagnosticRecordInput {
                    stage: "audio-decode".to_string(),
                    proxy_mode: cfg.proxy_mode,
                    operation: Some("symphonia".to_string()),
                    request_context: None,
                    attempt: None,
                    event: None,
                    status: None,
                    content_type: detected_ct.clone(),
                    response_headers_ms: None,
                    response_bytes: None,
                    queue_ms: None,
                    upstream_ms: None,
                    error_category: "timeout".to_string(),
                    error_name: Some("BufferTimeout".to_string()),
                    error_detail: Some("audio stream read timed out".to_string()),
                    duration_ms: job_started.elapsed().as_millis() as u64,
                });
                emit(DecodeEvent::Error {
                    generation_id: gen_id,
                    reason: "buffer-timeout",
                    message: "音频缓冲超时。".to_string(),
                    can_fallback: false,
                });
                drop(output_stream);
                return;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(err) => {
                if ctrl.cancel.is_cancelled() {
                    drop(output_stream);
                    return;
                }
                cfg.diagnostics.record(DiagnosticRecordInput {
                    stage: "audio-decode".to_string(),
                    proxy_mode: cfg.proxy_mode,
                    operation: Some("symphonia".to_string()),
                    request_context: None,
                    attempt: None,
                    event: None,
                    status: None,
                    content_type: detected_ct.clone(),
                    response_headers_ms: None,
                    response_bytes: None,
                    queue_ms: None,
                    upstream_ms: None,
                    error_category: "broken-stream".to_string(),
                    error_name: Some("PacketReadError".to_string()),
                    error_detail: Some(err.to_string()),
                    duration_ms: job_started.elapsed().as_millis() as u64,
                });
                emit(DecodeEvent::Error {
                    generation_id: gen_id,
                    reason: "stream",
                    message: "音频传输或解码中断，请重试。".to_string(),
                    can_fallback: false,
                });
                drop(output_stream);
                return;
            }
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(err) => {
                if ctrl.cancel.is_cancelled() {
                    drop(output_stream);
                    return;
                }
                cfg.diagnostics.record(DiagnosticRecordInput {
                    stage: "audio-decode".to_string(),
                    proxy_mode: cfg.proxy_mode,
                    operation: Some("symphonia".to_string()),
                    request_context: None,
                    attempt: None,
                    event: None,
                    status: None,
                    content_type: detected_ct.clone(),
                    response_headers_ms: None,
                    response_bytes: None,
                    queue_ms: None,
                    upstream_ms: None,
                    error_category: "decode".to_string(),
                    error_name: Some("DecodeError".to_string()),
                    error_detail: Some(err.to_string()),
                    duration_ms: job_started.elapsed().as_millis() as u64,
                });
                emit(DecodeEvent::Error {
                    generation_id: gen_id,
                    reason: "decode",
                    message: format!("音频解码失败：{err}"),
                    can_fallback: !cfg.is_transcode && current_secs < 1.0,
                });
                drop(output_stream);
                return;
            }
        };

        let spec = *decoded.spec();
        let pkt_channels = spec.channels.count().max(1);
        let pkt_rate = spec.rate.max(1);
        let frame_count = decoded.frames();

        if sample_buf
            .as_ref()
            .map(|b| b.capacity() < frame_count * pkt_channels)
            .unwrap_or(true)
        {
            sample_buf = Some(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        }

        let sbuf = sample_buf.as_mut().unwrap();
        sbuf.copy_interleaved_ref(decoded);
        let samples = sbuf.samples();

        let converted = resample_and_mix(
            samples,
            pkt_channels,
            pkt_rate,
            out_channels,
            out_sample_rate,
        );

        // Push into bounded PCM ring buffer (with gentle backpressure)
        let mut offset = 0;
        while offset < converted.len() {
            if ctrl.cancel.is_cancelled() {
                drop(output_stream);
                return;
            }
            if ctrl.paused.load(Ordering::Relaxed) || ctrl.pending_seek.lock().is_some() {
                break;
            }
            {
                let mut guard = pcm_buffer.lock();
                let free = MAX_PCM_BUFFER_SAMPLES.saturating_sub(guard.len());
                if free > 0 {
                    let take = free.min(converted.len() - offset);
                    guard.extend(&converted[offset..offset + take]);
                    offset += take;
                    continue;
                }
            }
            std::thread::sleep(Duration::from_millis(8));
        }

        // Update playback clock
        if let Some(tb) = time_base {
            let t = tb.calc_time(packet.ts());
            let pkt_secs = t.seconds as f64 + t.frac;
            if pkt_secs >= 0.0 {
                current_secs = pkt_secs;
            }
        } else {
            current_secs += frame_count as f64 / (src_sample_rate.max(1) as f64);
        }
        let _ = src_channels;

        if last_progress_emit.elapsed() >= Duration::from_millis(220) {
            last_progress_emit = Instant::now();
            // Subtract buffered-but-unplayed latency for accurate lyric sync
            let buffered_secs =
                (pcm_buffer.lock().len() as f64) / (out_sample_rate as f64 * out_channels as f64);
            emit(DecodeEvent::Progress {
                generation_id: gen_id,
                segment_secs: (current_secs - buffered_secs).max(0.0),
            });
        }
    }
}

fn build_cpal_output(
    pcm_buffer: Arc<Mutex<VecDeque<f32>>>,
    control: Arc<PlaybackControl>,
    device_error: Arc<AtomicBool>,
) -> Result<(cpal::Stream, u32, usize), String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "未检测到默认音频输出设备。".to_string())?;
    let default_config = device
        .default_output_config()
        .map_err(|e| format!("读取音频设备配置失败: {e}"))?;
    let sample_rate = default_config.sample_rate().0;
    let channels = default_config.channels() as usize;
    let stream_config: cpal::StreamConfig = default_config.clone().into();

    let err_flag = device_error.clone();
    let err_fn = move |_err| {
        err_flag.store(true, Ordering::SeqCst);
    };

    let stream = match default_config.sample_format() {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &stream_config,
            move |data: &mut [f32], _| {
                fill_f32_output(data, &pcm_buffer, &control);
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            &stream_config,
            move |data: &mut [i16], _| {
                let mut tmp = vec![0.0f32; data.len()];
                fill_f32_output(&mut tmp, &pcm_buffer, &control);
                for (out, sample) in data.iter_mut().zip(tmp.iter()) {
                    *out = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                }
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_output_stream(
            &stream_config,
            move |data: &mut [u16], _| {
                let mut tmp = vec![0.0f32; data.len()];
                fill_f32_output(&mut tmp, &pcm_buffer, &control);
                for (out, sample) in data.iter_mut().zip(tmp.iter()) {
                    *out = ((sample.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16;
                }
            },
            err_fn,
            None,
        ),
        other => return Err(format!("不支持的音频采样格式: {other:?}")),
    }
    .map_err(|e| format!("创建音频输出流失败: {e}"))?;

    stream
        .play()
        .map_err(|e| format!("启动音频输出流失败: {e}"))?;

    Ok((stream, sample_rate, channels))
}

fn fill_f32_output(
    out: &mut [f32],
    pcm_buffer: &Arc<Mutex<VecDeque<f32>>>,
    control: &Arc<PlaybackControl>,
) {
    if control.paused.load(Ordering::Relaxed) || control.cancel.is_cancelled() {
        out.fill(0.0);
        return;
    }
    let vol = control.volume();
    let mut guard = pcm_buffer.lock();
    for sample in out.iter_mut() {
        if let Some(s) = guard.pop_front() {
            *sample = s * vol;
        } else {
            *sample = 0.0;
        }
    }
}

fn resample_and_mix(
    src: &[f32],
    src_channels: usize,
    src_rate: u32,
    dst_channels: usize,
    dst_rate: u32,
) -> Vec<f32> {
    let src_frames = src.len() / src_channels.max(1);
    if src_frames == 0 {
        return Vec::new();
    }

    if src_channels == dst_channels && src_rate == dst_rate {
        return src.to_vec();
    }

    let ratio = dst_rate as f64 / src_rate as f64;
    let dst_frames = ((src_frames as f64) * ratio).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(dst_frames * dst_channels);

    for out_f in 0..dst_frames {
        let src_pos = (out_f as f64) / ratio;
        let idx0 = (src_pos.floor() as usize).min(src_frames - 1);
        let idx1 = (idx0 + 1).min(src_frames - 1);
        let frac = (src_pos - idx0 as f64) as f32;

        for ch in 0..dst_channels {
            let s0 = sample_channel(src, idx0, src_channels, ch, dst_channels);
            let s1 = sample_channel(src, idx1, src_channels, ch, dst_channels);
            out.push(s0 + (s1 - s0) * frac);
        }
    }
    out
}

fn sample_channel(
    src: &[f32],
    frame: usize,
    src_ch: usize,
    dst_ch_idx: usize,
    dst_ch: usize,
) -> f32 {
    let base = frame * src_ch;
    if src_ch == 1 {
        src[base]
    } else if dst_ch == 1 {
        let mut sum = 0.0;
        for c in 0..src_ch {
            sum += src[base + c];
        }
        sum / src_ch as f32
    } else if dst_ch_idx < src_ch {
        src[base + dst_ch_idx]
    } else {
        src[base]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_and_upmixes_mono_to_stereo() {
        let mono = vec![0.25f32, 0.5, 0.75, 1.0];
        let stereo = resample_and_mix(&mono, 1, 44_100, 2, 44_100);
        assert_eq!(stereo.len(), 8);
        assert_eq!(stereo[0], 0.25);
        assert_eq!(stereo[1], 0.25);
        assert_eq!(stereo[6], 1.0);
        assert_eq!(stereo[7], 1.0);
    }

    #[test]
    fn disconnect_during_format_probe_is_not_a_codec_failure() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!("http://{}/stream", server.local_addr().unwrap())).unwrap();
        let responder = std::thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            assert!(socket.read(&mut [0; 4096]).unwrap() > 0);
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\nContent-Length: 4096\r\nConnection: close\r\n\r\nID3").unwrap();
        });
        let event = decode_failure(url);
        responder.join().unwrap();
        assert!(matches!(
            event,
            DecodeEvent::Error {
                reason: "stream",
                can_fallback: false,
                ..
            }
        ));
    }

    #[test]
    fn stream_errors_hide_request_urls() {
        let url = Url::parse("http://127.0.0.1:0/mock?review=HARMLESS_MARKER").unwrap();
        let DecodeEvent::Error { message, .. } = decode_failure(url) else {
            panic!("expected player error")
        };
        assert!(!message.contains("HARMLESS_MARKER"));
    }

    fn decode_failure(url: Url) -> DecodeEvent {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let cfg = DecodeJobConfig {
            generation_id: 1,
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            url,
            content_type_hint: None,
            is_transcode: false,
            initial_seek_secs: None,
            rt: runtime.handle().clone(),
            diagnostics: Arc::new(NetworkDiagnosticRecorder::new()),
            proxy_mode: ProxyMode::Direct,
            control: PlaybackControl::new(false, 0.),
            on_event: Arc::new(move |event| {
                tx.send(event).unwrap();
            }),
        };
        run_decode_job(cfg);
        rx.try_recv().unwrap()
    }
}
