use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use sonavi_lib::audio::stream::BoundedRangeStream;
use sonavi_lib::audio::{AudioEngineState, NativeAudioEngine, PlaybackScope};
use sonavi_lib::connection::ConnectionService;
use sonavi_lib::cover::{CoverCacheService, CoverProtocolService};
use sonavi_lib::credentials::{CredentialStore, MemorySecretBackend};
use sonavi_lib::desktop_state::DesktopStateService;
use sonavi_lib::diagnostics::NetworkDiagnosticRecorder;
use sonavi_lib::library::LibraryService;
use sonavi_lib::media_handles::MediaHandleRegistry;
use sonavi_lib::models::{
    AlbumPageRequest, ConnectionTestInput, ConnectionTestResult, SearchRequest,
};
use sonavi_lib::network::NetworkPolicyService;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

/// Generates a valid 1-second 44.1kHz stereo 16-bit PCM WAV (~176 KB)
fn synthesize_wav_bytes() -> Vec<u8> {
    let sample_rate: u32 = 44_100;
    let channels: u16 = 2;
    let bits_per_sample: u16 = 16;
    let num_samples: u32 = sample_rate; // 1 second
    let data_len: u32 = num_samples * (channels as u32) * ((bits_per_sample / 8) as u32);
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    let byte_rate = sample_rate * (channels as u32) * ((bits_per_sample / 8) as u32);
    out.extend_from_slice(&byte_rate.to_le_bytes());
    let block_align = channels * (bits_per_sample / 8);
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..num_samples {
        let phase = 2.0 * std::f32::consts::PI * 440.0 * (i as f32) / (sample_rate as f32);
        let sample = (phase.sin() * 10_000.0) as i16;
        out.extend_from_slice(&sample.to_le_bytes());
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

async fn start_mock_subsonic_server(
    wav_bytes: Arc<Vec<u8>>,
    cover_hits: Arc<AtomicUsize>,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        let png_bytes: Vec<u8> = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let wav = wav_bytes.clone();
            let hits = cover_hits.clone();
            let png = png_bytes.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                let Ok(n) = socket.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                let range_header = req
                    .lines()
                    .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                    .and_then(|l| l.split_once(':'))
                    .map(|(_, v)| v.trim().to_string());

                if path.starts_with("/rest/ping.view") {
                    let body = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","type":"navidrome","serverVersion":"0.53.0","openSubsonic":true}}"#;
                    write_json(&mut socket, body).await;
                } else if path.starts_with("/rest/getOpenSubsonicExtensions.view") {
                    let body = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","openSubsonicExtensions":[{"name":"songLyrics","versions":[1]},{"name":"transcodeOffset","versions":[1]}]}}"#;
                    write_json(&mut socket, body).await;
                } else if path.starts_with("/rest/getMusicFolders.view") {
                    let body = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","musicFolders":{"musicFolder":[{"id":1,"name":"Music"}]}}}"#;
                    write_json(&mut socket, body).await;
                } else if path.starts_with("/rest/getAlbumList2.view") {
                    let body = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","albumList2":{"album":[{"id":"alb-1","name":"Test Album","artist":"Test Artist","songCount":1,"duration":1,"coverArt":"cov-1"}]}}}"#;
                    write_json(&mut socket, body).await;
                } else if path.starts_with("/rest/search3.view") {
                    let parsed = url::Url::parse(&format!("http://127.0.0.1{path}")).unwrap();
                    let song_offset: usize = parsed
                        .query_pairs()
                        .find(|(k, _)| k == "songOffset")
                        .and_then(|(_, v)| v.parse().ok())
                        .unwrap_or(0);
                    let song_count: usize = parsed
                        .query_pairs()
                        .find(|(k, _)| k == "songCount")
                        .and_then(|(_, v)| v.parse().ok())
                        .unwrap_or(20);
                    // Simulate a server with 200 total songs capping per-page response at 200
                    let total_songs = 200usize;
                    let end = (song_offset + song_count.min(200)).min(total_songs);
                    let songs: Vec<serde_json::Value> = (song_offset..end)
                        .map(|idx| {
                            serde_json::json!({
                                "id": format!("song-{idx}"),
                                "title": format!("Track {idx}"),
                                "artist": "Snapshot Artist",
                                "album": "Snapshot Album",
                                "duration": 180,
                                "coverArt": "cov-1",
                                "contentType": "audio/flac"
                            })
                        })
                        .collect();
                    let body = serde_json::json!({
                        "subsonic-response": {
                            "status": "ok",
                            "version": "1.16.1",
                            "searchResult3": {
                                "artist": [],
                                "album": [],
                                "song": songs
                            }
                        }
                    })
                    .to_string();
                    write_json(&mut socket, &body).await;
                } else if path.starts_with("/rest/getSong.view") {
                    let parsed = url::Url::parse(&format!("http://127.0.0.1{path}")).unwrap();
                    let song_id = parsed
                        .query_pairs()
                        .find(|(k, _)| k == "id")
                        .map(|(_, v)| v.into_owned())
                        .unwrap_or_else(|| "song-0".to_string());
                    let body = serde_json::json!({
                        "subsonic-response": {
                            "status": "ok",
                            "version": "1.16.1",
                            "song": {
                                "id": song_id,
                                "title": "Backfilled Track",
                                "artist": "Snapshot Artist",
                                "album": "Snapshot Album",
                                "duration": 180,
                                "coverArt": "cov-1",
                                "contentType": "audio/flac"
                            }
                        }
                    })
                    .to_string();
                    write_json(&mut socket, &body).await;
                } else if path.starts_with("/rest/getPlaylists.view") {
                    // Generate a >1 MiB playlists payload to verify the enlarged response limit.
                    let padding = "x".repeat(256);
                    let playlists: Vec<serde_json::Value> = (0..4_500usize)
                        .map(|idx| {
                            serde_json::json!({
                                "id": format!("pl-{idx}"),
                                "name": format!("Playlist {idx}"),
                                "owner": "alice",
                                "public": false,
                                "songCount": 10,
                                "duration": 1800,
                                "comment": padding
                            })
                        })
                        .collect();
                    let body = serde_json::json!({
                        "subsonic-response": {
                            "status": "ok",
                            "version": "1.16.1",
                            "playlists": { "playlist": playlists }
                        }
                    })
                    .to_string();
                    assert!(body.len() > 1024 * 1024);
                    write_json(&mut socket, &body).await;
                } else if path.starts_with("/rest/getPlaylist.view") {
                    // Generate a >1 MiB single playlist detail payload.
                    let entries: Vec<serde_json::Value> = (0..5_500usize)
                        .map(|idx| {
                            serde_json::json!({
                                "id": format!("pl-song-{idx}"),
                                "title": format!("Large Playlist Track {idx} {}", "y".repeat(64)),
                                "artist": "Large Playlist Artist",
                                "album": "Large Playlist Album",
                                "duration": 210,
                                "coverArt": "cov-1",
                                "contentType": "audio/flac"
                            })
                        })
                        .collect();
                    let body = serde_json::json!({
                        "subsonic-response": {
                            "status": "ok",
                            "version": "1.16.1",
                            "playlist": {
                                "id": "pl-0",
                                "name": "Large Playlist",
                                "owner": "alice",
                                "public": false,
                                "songCount": entries.len(),
                                "duration": entries.len() * 210,
                                "entry": entries
                            }
                        }
                    })
                    .to_string();
                    assert!(body.len() > 1024 * 1024);
                    write_json(&mut socket, &body).await;
                } else if path.starts_with("/rest/getCoverArt.view") {
                    let parsed = url::Url::parse(&format!("http://127.0.0.1{path}")).unwrap();
                    let requested_size = parsed
                        .query_pairs()
                        .find(|(k, _)| k == "size")
                        .map(|(_, v)| v.into_owned());
                    assert_eq!(requested_size.as_deref(), Some("600"));
                    hits.fetch_add(1, Ordering::SeqCst);
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        png.len()
                    );
                    let _ = socket.write_all(header.as_bytes()).await;
                    let _ = socket.write_all(&png).await;
                } else if path.starts_with("/rest/stream.view") {
                    if path.contains("id=slow") {
                        // Slow infinite stream to verify cancellation records a cancelled diagnostic without blocking Tokio
                        let header = "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/flac\r\nAccept-Ranges: bytes\r\nContent-Range: bytes 0-99999999/100000000\r\nContent-Length: 100000000\r\nConnection: close\r\n\r\n";
                        let _ = socket.write_all(header.as_bytes()).await;
                        let chunk = vec![0u8; 64 * 1024];
                        for _ in 0..64 {
                            if socket.write_all(&chunk).await.is_err() {
                                break;
                            }
                            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                        }
                        return;
                    }
                    let total = wav.len();
                    let start = range_header
                        .as_deref()
                        .and_then(|r| r.strip_prefix("bytes="))
                        .and_then(|r| r.split('-').next())
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(0)
                        .min(total);
                    let slice = &wav[start..];
                    let end = total.saturating_sub(1);
                    let header = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        slice.len()
                    );
                    let _ = socket.write_all(header.as_bytes()).await;
                    let _ = socket.write_all(slice).await;
                } else {
                    let _ = socket
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                        .await;
                }
            });
        }
    });

    format!("http://127.0.0.1:{}", addr.port())
}

async fn write_json(socket: &mut tokio::net::TcpStream, body: &str) {
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = socket.write_all(header.as_bytes()).await;
    let _ = socket.write_all(body.as_bytes()).await;
}

#[tokio::test]
async fn end_to_end_connection_library_cover_cache_and_symphonia_range_stream() {
    let wav = Arc::new(synthesize_wav_bytes());
    let cover_hits = Arc::new(AtomicUsize::new(0));
    let base_url = start_mock_subsonic_server(wav.clone(), cover_hits.clone()).await;

    let dir = tempdir().unwrap();
    let creds = Arc::new(CredentialStore::with_backend(
        dir.path().to_path_buf(),
        Box::new(MemorySecretBackend::default()),
    ));
    let diag = Arc::new(NetworkDiagnosticRecorder::new());
    let policy = Arc::new(NetworkPolicyService::new(dir.path().to_path_buf()).unwrap());
    let mut direct_settings = policy.get_settings();
    direct_settings.proxy.mode = sonavi_lib::models::ProxyMode::Direct;
    policy.update(direct_settings).unwrap();
    let conn = Arc::new(ConnectionService::new(creds, policy.clone(), diag.clone()));
    let handles = Arc::new(MediaHandleRegistry::new());
    let cover_cache = Arc::new(CoverCacheService::new(dir.path().to_path_buf()));
    let cover_proto = Arc::new(CoverProtocolService::new(
        conn.clone(),
        handles.clone(),
        policy.clone(),
        diag.clone(),
        cover_cache.clone(),
    ));
    let library = Arc::new(LibraryService::new(
        conn.clone(),
        policy.clone(),
        diag.clone(),
        handles.clone(),
    ));

    // 1. Connect via OpenSubsonic ping + extensions + folders
    let (res, _) = conn
        .test(ConnectionTestInput {
            server_url: base_url.clone(),
            username: "alice".to_string(),
            password: "secret".to_string(),
            remember_me: true,
            allow_insecure_http: true,
            profile_id: None,
        })
        .await;
    let session_id = match res {
        ConnectionTestResult::Ok(ok) => {
            assert!(ok.server.open_subsonic);
            assert!(ok
                .server
                .extensions
                .contains(&"transcodeOffset".to_string()));
            assert_eq!(ok.credential_persistence, "encrypted");
            ok.session_id
        }
        ConnectionTestResult::Err { error, .. } => panic!("connection failed: {}", error.message),
    };

    // 2. Fetch albums & cover URL
    let albums_res = library
        .list_albums(AlbumPageRequest {
            session_id: session_id.clone(),
            list_type: "alphabeticalByName".to_string(),
            offset: 0,
            size: 30,
            attempt: Some(1),
        })
        .await;
    let cover_url = match albums_res {
        sonavi_lib::models::ApiResult::Ok { value, .. } => {
            assert_eq!(value.items.len(), 1);
            value.items[0].cover_url.clone().unwrap()
        }
        sonavi_lib::models::ApiResult::Err { error, .. } => {
            panic!("albums failed: {}", error.message)
        }
    };

    // 3. Cover protocol fetches upstream once, then serves from LRU disk cache
    let c1 = cover_proto.fetch_cover(&cover_url).await.unwrap();
    assert_eq!(c1.content_type, "image/png");
    assert_eq!(cover_hits.load(Ordering::SeqCst), 1);

    let c2 = cover_proto.fetch_cover(&cover_url).await.unwrap();
    assert_eq!(c2.bytes, c1.bytes);
    assert_eq!(cover_hits.load(Ordering::SeqCst), 1); // 0 additional upstream requests!

    // Materialize a local file:// cover for OS media controls (macOS Now Playing / Windows SMTC)
    // using the already-cached cover without another upstream fetch or leaking credentials.
    let now_playing_uri = cover_proto
        .materialize_now_playing_cover(&cover_url)
        .await
        .expect("should materialize local file:// URI for OS media controls");
    assert!(now_playing_uri.starts_with("file://"));
    assert!(now_playing_uri.ends_with(".png"));
    assert!(!now_playing_uri.contains("secret"));
    assert_eq!(cover_hits.load(Ordering::SeqCst), 1);
    let materialized_path = url::Url::parse(&now_playing_uri)
        .unwrap()
        .to_file_path()
        .unwrap();
    assert_eq!(std::fs::read(&materialized_path).unwrap(), c1.bytes);
    cover_proto.clear_now_playing_cover_sync();
    assert!(!materialized_path.exists());

    // 4. BoundedRangeStream + Symphonia real HTTP Range streaming & WAV decode
    let stream_url =
        url::Url::parse(&format!("{base_url}/rest/stream.view?id=t1&format=raw")).unwrap();
    let rt = tokio::runtime::Handle::current();
    let client = policy.http_client();
    let proxy_mode = policy.get_proxy_mode();
    let diag_clone = diag.clone();

    let decoded_frames = tokio::task::spawn_blocking(move || {
        let mut range_stream = BoundedRangeStream::open(
            client,
            stream_url,
            rt,
            CancellationToken::new(),
            diag_clone,
            proxy_mode,
            false,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();

        // Verify seek works across HTTP Range stream
        assert_eq!(range_stream.seek(SeekFrom::Start(44)).unwrap(), 44);
        let mut probe_bytes = [0u8; 4];
        assert_eq!(range_stream.read(&mut probe_bytes).unwrap(), 4);
        assert_eq!(range_stream.seek(SeekFrom::Start(0)).unwrap(), 0);

        let mut hint = Hint::new();
        hint.with_extension("wav");
        let mss = MediaSourceStream::new(Box::new(range_stream), Default::default());
        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                mss,
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .unwrap();
        let mut format = probed.format;
        let track = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .unwrap();
        let track_id = track.id;
        let mut decoder = symphonia::default::get_codecs()
            .make(&track.codec_params, &DecoderOptions::default())
            .unwrap();
        let mut total_frames = 0usize;
        while let Ok(pkt) = format.next_packet() {
            if pkt.track_id() != track_id {
                continue;
            }
            let decoded = decoder.decode(&pkt).unwrap();
            total_frames += decoded.frames();
        }
        total_frames
    })
    .await
    .unwrap();

    assert_eq!(decoded_frames, 44_100);

    // 5. Verify search3 allows 500-song batch, accumulates actual returned count, and handles empty EOF
    let first_chunk = library
        .search(SearchRequest {
            session_id: session_id.clone(),
            request_id: "11111111-1111-4111-8111-111111111111".to_string(),
            query: String::new(),
            artist_offset: 0,
            album_offset: 0,
            track_offset: 0,
            artist_count: 0,
            album_count: 0,
            track_count: 500,
        })
        .await;
    let next_offset = match first_chunk {
        sonavi_lib::models::ApiResult::Ok { value, .. } => {
            assert_eq!(value.tracks.len(), 200);
            assert_eq!(value.track_next_offset, 200);
            assert!(!value.track_has_more);
            value.track_next_offset
        }
        sonavi_lib::models::ApiResult::Err { error, .. } => {
            panic!("search3 chunk 0 failed: {}", error.message)
        }
    };

    let eof_chunk = library
        .search(SearchRequest {
            session_id: session_id.clone(),
            request_id: "22222222-2222-4222-8222-222222222222".to_string(),
            query: String::new(),
            artist_offset: 0,
            album_offset: 0,
            track_offset: next_offset,
            artist_count: 0,
            album_count: 0,
            track_count: 500,
        })
        .await;
    match eof_chunk {
        sonavi_lib::models::ApiResult::Ok { value, .. } => {
            assert!(value.tracks.is_empty());
            assert_eq!(value.track_next_offset, 200);
            assert!(!value.track_has_more);
        }
        sonavi_lib::models::ApiResult::Err { error, .. } => {
            panic!("search3 eof chunk failed: {}", error.message)
        }
    }

    let oversized = library
        .search(SearchRequest {
            session_id: session_id.clone(),
            request_id: "33333333-3333-4333-8333-333333333333".to_string(),
            query: String::new(),
            artist_offset: 0,
            album_offset: 0,
            track_offset: 0,
            artist_count: 0,
            album_count: 0,
            track_count: 501,
        })
        .await;
    match oversized {
        sonavi_lib::models::ApiResult::Err { error, .. } => {
            assert_eq!(error.code, "invalid-input");
        }
        sonavi_lib::models::ApiResult::Ok { .. } => {
            panic!("expected invalid-input for track_count > 500")
        }
    }

    // 5b. Verify cancelling a backpressured audio stream records a cancelled diagnostic cleanly
    let slow_url =
        url::Url::parse(&format!("{base_url}/rest/stream.view?id=slow&format=raw")).unwrap();
    let cancel_token = CancellationToken::new();
    let rt2 = tokio::runtime::Handle::current();
    let client2 = policy.http_client();
    let diag2 = diag.clone();
    let cancel_clone = cancel_token.clone();
    tokio::task::spawn_blocking(move || {
        let mut slow_stream = BoundedRangeStream::open(
            client2,
            slow_url,
            rt2,
            cancel_clone.clone(),
            diag2,
            proxy_mode,
            false,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        let mut first = [0u8; 16];
        assert_eq!(slow_stream.read(&mut first).unwrap(), 16);
        cancel_clone.cancel();
        drop(slow_stream);
    })
    .await
    .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;

    // 6. Verify Schema v6 redacted diagnostics capture runtime, summary counters, search3 context, cover cache hits, and audio TTFB
    let exported: serde_json::Value =
        serde_json::from_str(&diag.export_text("0.1.0-rc.8")).unwrap();
    assert_eq!(exported["schemaVersion"], 6);
    assert_eq!(exported["runtime"]["host"], "tauri-v2-rust");
    assert_eq!(exported["runtime"]["appVersion"], "0.1.0-rc.8");
    assert_eq!(exported["summary"]["coverCacheHits"], 2);
    assert_eq!(exported["summary"]["coverCacheMisses"], 1);
    assert!(exported["summary"]["audioStreams"].as_u64().unwrap() >= 2);
    assert!(exported["summary"]["apiP50Ms"].is_number());
    assert!(exported["summary"]["coverUpstreamP50Ms"].is_number());

    let entries = exported["entries"].as_array().unwrap();
    let has_search3_ctx = entries.iter().any(|e| {
        e["operation"] == "search3"
            && e["requestContext"] == "kind=tracks,offset=0,count=500,hasQuery=false"
    });
    assert!(
        has_search3_ctx,
        "expected sanitized search3 context in diagnostics"
    );

    let has_cover_ttfb = entries
        .iter()
        .any(|e| e["stage"] == "cover" && e["responseHeadersMs"].is_number());
    assert!(
        has_cover_ttfb,
        "expected responseHeadersMs on upstream cover fetch"
    );

    let has_audio_ttfb = entries
        .iter()
        .any(|e| e["stage"] == "audio-original" && e["responseHeadersMs"].is_number());
    assert!(has_audio_ttfb, "expected responseHeadersMs on audio stream");

    let has_cancelled_audio = entries.iter().any(|e| {
        e["stage"] == "audio-original"
            && e["errorCategory"] == "cancelled"
            && e["responseHeadersMs"].is_number()
    });
    assert!(
        has_cancelled_audio,
        "expected cancelled audio-original diagnostic when stream is dropped/cancelled mid-transfer"
    );

    // 7. Verify large (>1 MiB) getPlaylists and getPlaylist responses succeed under the enlarged limit
    match library.list_playlists(&session_id).await {
        sonavi_lib::models::ApiResult::Ok { value, .. } => {
            assert_eq!(value.len(), 4_500);
            assert_eq!(value[0].id, "pl-0");
            assert_eq!(value[4_499].id, "pl-4499");
        }
        sonavi_lib::models::ApiResult::Err { error, .. } => {
            panic!("large getPlaylists failed: {}", error.message)
        }
    }

    match library.get_playlist(&session_id, "pl-0").await {
        sonavi_lib::models::ApiResult::Ok { value, .. } => {
            assert_eq!(value.id, "pl-0");
            assert_eq!(value.tracks.len(), 5_500);
            assert_eq!(value.tracks[0].id, "pl-song-0");
            assert_eq!(value.tracks[5_499].id, "pl-song-5499");
        }
        sonavi_lib::models::ApiResult::Err { error, .. } => {
            panic!("large getPlaylist failed: {}", error.message)
        }
    }
}

#[tokio::test]
async fn native_paused_queue_restores_seek_and_covers_until_explicit_clear() {
    let base_url = start_mock_subsonic_server(
        Arc::new(synthesize_wav_bytes()),
        Arc::new(AtomicUsize::new(0)),
    )
    .await;
    let dir = tempdir().unwrap();
    let data = dir.path().to_owned();
    let credentials = Arc::new(CredentialStore::with_backend(
        data.clone(),
        Box::new(MemorySecretBackend::default()),
    ));
    let policy = Arc::new(NetworkPolicyService::new(data.clone()).unwrap());
    let mut settings = policy.get_settings();
    settings.proxy.mode = sonavi_lib::models::ProxyMode::Direct;
    policy.update(settings).unwrap();
    let diag = Arc::new(NetworkDiagnosticRecorder::new());
    let conn = Arc::new(ConnectionService::new(
        credentials,
        policy.clone(),
        diag.clone(),
    ));
    conn.test(ConnectionTestInput {
        server_url: base_url.clone(),
        username: "demo".into(),
        password: uuid::Uuid::new_v4().to_string(),
        remember_me: false,
        allow_insecure_http: true,
        profile_id: None,
    })
    .await;
    let session = conn.get_current_session().unwrap();
    let account = session.account_hash();
    let sid = session.session_id;
    let scope = PlaybackScope {
        session_id: sid.clone(),
        server_id: base_url,
        account_id: sid.clone(),
    };
    let handles = Arc::new(MediaHandleRegistry::new());
    let library = LibraryService::new(conn.clone(), policy.clone(), diag.clone(), handles.clone());
    let desktop = Arc::new(DesktopStateService::new(data.clone()));
    let engine = NativeAudioEngine::new(
        conn,
        handles.clone(),
        policy,
        diag,
        desktop,
        Some(tokio::runtime::Handle::current()),
    );
    let result = library
        .search(SearchRequest {
            session_id: sid.clone(),
            request_id: uuid::Uuid::new_v4().to_string(),
            query: String::new(),
            artist_offset: 0,
            album_offset: 0,
            track_offset: 0,
            artist_count: 0,
            album_count: 0,
            track_count: 2,
        })
        .await;
    let sonavi_lib::models::ApiResult::Ok { value, .. } = result else {
        panic!("mock search failed")
    };
    let cover = value.tracks[0].cover_url.clone().unwrap();
    engine.replace_queue(value.tracks, 1, scope.clone(), false);
    engine.invalidate_session(&sid);
    handles.revoke_session(&sid);
    let restored = DesktopStateService::new(data.clone())
        .restore_paused_queue(&account)
        .unwrap();
    assert_eq!(restored.current_index, 1);
    assert_eq!(restored.tracks[0].cover_art_id.as_deref(), Some("cov-1"));
    let tracks = library.rehydrate_tracks(&sid, &restored.tracks);
    let fresh_cover = tracks[0].cover_url.clone().unwrap();
    assert_ne!(cover, fresh_cover);
    assert!(handles.resolve(&fresh_cover).is_some());

    // Stop synchronously on Loading, before opening an output device or playing audio.
    let weak = Arc::downgrade(&engine);
    let (tx, rx) = std::sync::mpsc::channel();
    engine.add_listener(Arc::new(move |snap| {
        if snap.state == AudioEngineState::Loading {
            tx.send(snap.current_time).unwrap();
            weak.upgrade().unwrap().suspend_for_system();
        }
    }));
    for transcode in [false, true] {
        let mut queue = tracks.clone();
        if transcode {
            queue[1].playback.stream_mode = sonavi_lib::models::PlaybackStreamMode::Transcode;
            queue[1].playback.seek_mode = sonavi_lib::models::PlaybackSeekMode::TranscodeOffset;
        }
        engine.restore_queue(queue, 1, scope.clone(), "sequential".into(), "off".into());
        engine.seek(90.);
        assert_eq!(engine.snapshot().state, AudioEngineState::Paused);
        engine.toggle();
        assert_eq!(rx.try_recv().unwrap(), 90.);
        assert_eq!(engine.snapshot().state, AudioEngineState::Paused);
    }
    engine.renew_session_handles(&sid);
    assert!(handles.resolve(&fresh_cover).is_none());
    assert!(handles
        .resolve(engine.snapshot().queue[0].track.cover_url.as_ref().unwrap())
        .is_some());
    assert_eq!(engine.snapshot().current_time, 90.);

    // Queueing a cached track whose coverUrl came from a previous epoch of the same active
    // session must transparently re-mint a current-epoch cover URL so PlayerBar doesn't 404.
    let mut stale_cached_track = tracks[0].clone();
    stale_cached_track.cover_url = Some(fresh_cover.clone());
    engine.replace_queue(vec![stale_cached_track], 0, scope.clone(), false);
    let reminted_cover = engine.snapshot().queue[0].track.cover_url.clone().unwrap();
    assert_ne!(reminted_cover, fresh_cover);
    assert!(handles.resolve(&reminted_cover).is_some());

    // Restoring a legacy paused track without cover_art_id / cover_url must backfill coverArt
    // via standard OpenSubsonic getSong and persist the recovered cover_art_id.
    let mut legacy_track = tracks[0].clone();
    legacy_track.cover_url = None;
    engine.restore_queue(
        vec![legacy_track],
        0,
        scope.clone(),
        "sequential".into(),
        "off".into(),
    );
    let mut recovered_cover = None;
    for _ in 0..40 {
        if let Some(url) = engine.snapshot().queue[0].track.cover_url.clone() {
            recovered_cover = Some(url);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let recovered_cover = recovered_cover.expect("getSong should backfill missing cover URL");
    assert!(handles.resolve(&recovered_cover).is_some());
    let persisted_after_backfill = DesktopStateService::new(data.clone())
        .restore_paused_queue(&account)
        .unwrap();
    assert_eq!(
        persisted_after_backfill.tracks[0].cover_art_id.as_deref(),
        Some("cov-1")
    );

    // Restore two-track queue before testing entry removal persistence errors below.
    engine.restore_queue(tracks.clone(), 1, scope.clone(), "sequential".into(), "off".into());
    engine.remove_queue_entry(&engine.snapshot().queue[0].queue_entry_id);
    let last = engine.snapshot().queue[0].queue_entry_id.clone();
    // Block the atomic rename in this temporary profile, then retry the removal.
    let state_path = data.join("desktop-state.v1.json");
    let backup = data.join("backup.json");
    std::fs::rename(&state_path, &backup).unwrap();
    std::fs::create_dir(&state_path).unwrap();
    engine.remove_queue_entry(&last);
    assert_eq!(engine.snapshot().current_entry_id.as_ref(), Some(&last));
    assert_eq!(engine.snapshot().queue.len(), 1);
    assert!(!engine.snapshot().error_message.is_empty());
    std::fs::remove_dir(&state_path).unwrap();
    std::fs::rename(&backup, &state_path).unwrap();
    engine.remove_queue_entry(&last);
    assert!(engine.snapshot().queue.is_empty());
    assert!(DesktopStateService::new(data.clone())
        .restore_paused_queue(&account)
        .is_none());
    engine.replace_queue(tracks, 0, scope, false);
    assert!(DesktopStateService::new(data.clone())
        .restore_paused_queue(&account)
        .is_some());
    engine.clear_queue();
    engine.flush_paused_queue();
    assert!(DesktopStateService::new(data)
        .restore_paused_queue(&account)
        .is_none());
}
