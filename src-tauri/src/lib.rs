pub mod audio;
pub mod connection;
pub mod cover;
pub mod credentials;
pub mod desktop_state;
pub mod diagnostics;
pub mod library;
pub mod media_handles;
pub mod models;
pub mod network;
pub mod opensubsonic;
pub mod platform;
pub mod update_check;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::audio::{
    AppendQueueRequest, MoveQueueEntryRequest, NativeAudioEngine, PlayerSnapshot,
    ReplaceQueueRequest, RestoreQueueRequest,
};
use crate::connection::ConnectionService;
use crate::cover::{CoverCacheService, CoverProtocolService};
use crate::credentials::CredentialStore;
use crate::desktop_state::DesktopStateService;
use crate::diagnostics::{DiagnosticRecordInput, NetworkDiagnosticRecorder};
use crate::library::LibraryService;
use crate::media_handles::{MediaHandle, MediaHandleRegistry};
use crate::models::{
    AlbumDetail, AlbumPage, AlbumPageRequest, ApiResult, ApplicationInfo, ArtistDetail,
    ArtistLibrary, CancelSearchRequest, ConnectionSuccessResult, ConnectionTestInput,
    ConnectionTestResult, CoverCacheInfo, CreatePlaylistRequest, DeletePlaylistRequest,
    DesktopPlaybackStatus, DesktopPreferences, ExportDiagnosticsResult, LyricsPayload,
    LyricsRequest, MutationSuccess, NetworkDiagnosticEntry, NetworkSettings,
    NetworkSettingsUpdateResult, PlaybackBufferDiagnosticRequest, PlaybackReportRequest,
    PlaybackReportSuccess, PlaylistDetail, PlaylistSummary, RefreshQueuePlaybackRequest,
    RestoredPausedQueue, SavePausedQueueRequest, SavedConnectionProfile, SearchRequest,
    SearchResultPage, SetStarredRequest, StarredLibrary, TrackSummary, TranscodeSeekRequest,
    TranscodeSeekResult, UpdateCheckResult, UpdatePlaylistRequest,
};
use crate::network::NetworkPolicyService;
use crate::platform::power::{start_power_monitor, PowerEvent};
use crate::platform::{
    emit_desktop_command, refresh_tray_menu, save_main_window_bounds, setup_tray,
    show_or_recreate_main_window, PlatformController, MAIN_WINDOW_LABEL,
};
use crate::update_check::{UpdateCheckService, RELEASES_PAGE_URL};

const PROJECT_HOMEPAGE_URL: &str = "https://github.com/zhiyxn/Sonavi";

pub struct AppState {
    pub credentials: Arc<CredentialStore>,
    pub diagnostics: Arc<NetworkDiagnosticRecorder>,
    pub network_policy: Arc<NetworkPolicyService>,
    pub connection: Arc<ConnectionService>,
    pub media_handles: Arc<MediaHandleRegistry>,
    pub cover_cache: Arc<CoverCacheService>,
    pub cover_protocol: Arc<CoverProtocolService>,
    pub library: Arc<LibraryService>,
    pub desktop_state: Arc<DesktopStateService>,
    pub update_check: Arc<UpdateCheckService>,
    pub audio: Arc<NativeAudioEngine>,
    pub platform: Arc<PlatformController>,
}

impl AppState {
    pub fn new(
        user_data_dir: PathBuf,
        rt_handle: Option<tokio::runtime::Handle>,
    ) -> Result<Self, String> {
        std::fs::create_dir_all(&user_data_dir).map_err(|e| e.to_string())?;
        let credentials = Arc::new(CredentialStore::new_local(user_data_dir.clone()));
        let diagnostics = Arc::new(NetworkDiagnosticRecorder::new());
        let network_policy = Arc::new(NetworkPolicyService::new(user_data_dir.clone())?);
        let connection = Arc::new(ConnectionService::new(
            credentials.clone(),
            network_policy.clone(),
            diagnostics.clone(),
        ));
        let media_handles = Arc::new(MediaHandleRegistry::new());
        let cover_cache = Arc::new(CoverCacheService::new(user_data_dir.clone()));
        let cover_protocol = Arc::new(CoverProtocolService::new(
            connection.clone(),
            media_handles.clone(),
            network_policy.clone(),
            diagnostics.clone(),
            cover_cache.clone(),
        ));
        let library = Arc::new(LibraryService::new(
            connection.clone(),
            network_policy.clone(),
            diagnostics.clone(),
            media_handles.clone(),
        ));
        let desktop_state = Arc::new(DesktopStateService::new(user_data_dir));
        let update_check = Arc::new(UpdateCheckService::new(network_policy.clone()));
        let audio = NativeAudioEngine::new(
            connection.clone(),
            media_handles.clone(),
            network_policy.clone(),
            diagnostics.clone(),
            desktop_state.clone(),
            rt_handle,
        );
        let platform = Arc::new(PlatformController::new());

        Ok(Self {
            credentials,
            diagnostics,
            network_policy,
            connection,
            media_handles,
            cover_cache,
            cover_protocol,
            library,
            desktop_state,
            update_check,
            audio,
            platform,
        })
    }

    pub fn revoke_session(&self, session_id: &str) {
        self.library.cancel_session_searches(session_id);
        self.media_handles.revoke_session(session_id);
        self.audio.invalidate_session(session_id);
        self.cover_protocol.clear_now_playing_cover_sync();
    }
}

pub fn build_application_info(version: String) -> ApplicationInfo {
    #[cfg(target_os = "macos")]
    let (platform, platform_label, shortcut_modifier) = ("macos", "macOS", "Cmd");
    #[cfg(target_os = "windows")]
    let (platform, platform_label, shortcut_modifier) = ("windows", "Windows", "Ctrl");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let (platform, platform_label, shortcut_modifier) = ("unsupported", "Unsupported", "Ctrl");

    ApplicationInfo {
        name: "Sonavi".to_string(),
        version,
        platform: platform.to_string(),
        platform_label: platform_label.to_string(),
        shortcut_modifier: shortcut_modifier.to_string(),
        close_behavior: "hide-window".to_string(),
        can_hide_to_background: true,
    }
}

// ---- Application commands ----

#[tauri::command]
fn get_application_info(app: tauri::AppHandle) -> ApplicationInfo {
    build_application_info(app.package_info().version.to_string())
}

#[tauri::command]
fn open_project_homepage(app: tauri::AppHandle) -> Result<bool, String> {
    app.opener()
        .open_url(PROJECT_HOMEPAGE_URL, None::<&str>)
        .map_err(|err| err.to_string())?;
    Ok(true)
}

#[tauri::command]
async fn check_for_updates(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<UpdateCheckResult, String> {
    let version = app.package_info().version.to_string();
    state.update_check.check(&version).await
}

#[tauri::command]
fn open_releases_page(app: tauri::AppHandle) -> Result<bool, String> {
    app.opener()
        .open_url(RELEASES_PAGE_URL, None::<&str>)
        .map_err(|err| err.to_string())?;
    Ok(true)
}

#[tauri::command]
fn open_update_download(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<bool, String> {
    let url = state
        .update_check
        .get_download_url()
        .ok_or_else(|| "当前没有可下载的对应系统安装包。".to_string())?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|err| err.to_string())?;
    Ok(true)
}

// ---- Connection commands ----

#[tauri::command]
async fn connection_test(
    state: tauri::State<'_, AppState>,
    input: ConnectionTestInput,
) -> Result<ConnectionTestResult, String> {
    let (result, prev_session) = state.connection.test(input).await;
    if let (ConnectionTestResult::Ok(ref ok), Some(prev)) = (&result, prev_session) {
        if prev != ok.session_id {
            state.revoke_session(&prev);
        }
    }
    Ok(result)
}

#[tauri::command]
async fn connection_restore(
    state: tauri::State<'_, AppState>,
) -> Result<Option<ConnectionSuccessResult>, String> {
    let (result, prev_session) = state.connection.restore().await;
    if let (Some(ref ok), Some(prev)) = (&result, prev_session) {
        if prev != ok.session_id {
            state.revoke_session(&prev);
        }
    }
    Ok(result)
}

#[tauri::command]
fn connection_list_saved(state: tauri::State<'_, AppState>) -> Vec<SavedConnectionProfile> {
    state.connection.list_saved_profiles()
}

#[tauri::command]
async fn connection_connect_saved(
    state: tauri::State<'_, AppState>,
    profile_id: String,
) -> Result<ConnectionTestResult, String> {
    let (result, prev_session) = state.connection.connect_saved(&profile_id).await;
    if let (ConnectionTestResult::Ok(ref ok), Some(prev)) = (&result, prev_session) {
        if prev != ok.session_id {
            state.revoke_session(&prev);
        }
    }
    Ok(result)
}

#[tauri::command]
fn connection_delete_saved(state: tauri::State<'_, AppState>, profile_id: String) -> bool {
    state.connection.delete_saved_profile(&profile_id)
}

#[tauri::command]
fn connection_disconnect(state: tauri::State<'_, AppState>, session_id: String) -> bool {
    if state.connection.get_session(&session_id).is_none() {
        return false;
    }
    state.audio.flush_paused_queue();
    state.revoke_session(&session_id);
    state.connection.disconnect(&session_id)
}

#[tauri::command]
async fn connection_forget(
    state: tauri::State<'_, AppState>,
    session_id: String,
) -> Result<bool, String> {
    let Some(connected) = state.connection.forget(&session_id) else {
        return Ok(false);
    };
    state.revoke_session(&session_id);
    let _ = state.desktop_state.clear_queue_for(&connected.account_hash());
    let _ = state.cover_cache.clear(&connected.account_hash()).await;
    Ok(true)
}

// ---- Library commands ----

#[tauri::command]
async fn library_list_albums(
    state: tauri::State<'_, AppState>,
    request: AlbumPageRequest,
) -> Result<ApiResult<AlbumPage>, String> {
    Ok(state.library.list_albums(request).await)
}

#[tauri::command]
async fn library_get_album(
    state: tauri::State<'_, AppState>,
    session_id: String,
    album_id: String,
) -> Result<ApiResult<AlbumDetail>, String> {
    Ok(state.library.get_album(&session_id, &album_id).await)
}

#[tauri::command]
async fn library_list_artists(
    state: tauri::State<'_, AppState>,
    session_id: String,
) -> Result<ApiResult<ArtistLibrary>, String> {
    Ok(state.library.list_artists(&session_id).await)
}

#[tauri::command]
async fn library_get_artist(
    state: tauri::State<'_, AppState>,
    session_id: String,
    artist_id: String,
) -> Result<ApiResult<ArtistDetail>, String> {
    Ok(state.library.get_artist(&session_id, &artist_id).await)
}

#[tauri::command]
async fn library_search(
    state: tauri::State<'_, AppState>,
    request: SearchRequest,
) -> Result<ApiResult<SearchResultPage>, String> {
    Ok(state.library.search(request).await)
}

#[tauri::command]
fn library_cancel_search(state: tauri::State<'_, AppState>, request: CancelSearchRequest) -> bool {
    state
        .library
        .cancel_search(&request.session_id, &request.request_id)
}

#[tauri::command]
async fn library_list_starred(
    state: tauri::State<'_, AppState>,
    session_id: String,
) -> Result<ApiResult<StarredLibrary>, String> {
    Ok(state.library.list_starred(&session_id).await)
}

#[tauri::command]
async fn library_set_starred(
    state: tauri::State<'_, AppState>,
    request: SetStarredRequest,
) -> Result<ApiResult<MutationSuccess>, String> {
    Ok(state.library.set_starred(request).await)
}

#[tauri::command]
async fn library_list_playlists(
    state: tauri::State<'_, AppState>,
    session_id: String,
) -> Result<ApiResult<Vec<PlaylistSummary>>, String> {
    Ok(state.library.list_playlists(&session_id).await)
}

#[tauri::command]
async fn library_get_playlist(
    state: tauri::State<'_, AppState>,
    session_id: String,
    playlist_id: String,
) -> Result<ApiResult<PlaylistDetail>, String> {
    Ok(state.library.get_playlist(&session_id, &playlist_id).await)
}

#[tauri::command]
async fn library_create_playlist(
    state: tauri::State<'_, AppState>,
    request: CreatePlaylistRequest,
) -> Result<ApiResult<MutationSuccess>, String> {
    Ok(state.library.create_playlist(request).await)
}

#[tauri::command]
async fn library_update_playlist(
    state: tauri::State<'_, AppState>,
    request: UpdatePlaylistRequest,
) -> Result<ApiResult<MutationSuccess>, String> {
    Ok(state.library.update_playlist(request).await)
}

#[tauri::command]
async fn library_delete_playlist(
    state: tauri::State<'_, AppState>,
    request: DeletePlaylistRequest,
) -> Result<ApiResult<MutationSuccess>, String> {
    Ok(state.library.delete_playlist(request).await)
}

// ---- Playback metadata & reporting commands ----

#[tauri::command]
async fn playback_get_lyrics(
    state: tauri::State<'_, AppState>,
    request: LyricsRequest,
) -> Result<ApiResult<LyricsPayload>, String> {
    Ok(state.library.get_lyrics(request).await)
}

#[tauri::command]
async fn playback_report(
    state: tauri::State<'_, AppState>,
    request: PlaybackReportRequest,
) -> Result<ApiResult<PlaybackReportSuccess>, String> {
    Ok(state.library.report_playback(request).await)
}

// ---- Native Rust AudioEngine commands ----

#[tauri::command]
fn player_get_snapshot(state: tauri::State<'_, AppState>) -> PlayerSnapshot {
    state.audio.snapshot()
}

#[tauri::command]
fn player_replace_queue(
    state: tauri::State<'_, AppState>,
    request: ReplaceQueueRequest,
) -> PlayerSnapshot {
    state.audio.replace_queue(
        request.tracks,
        request.start_index,
        request.scope,
        request.autoplay,
    );
    state.audio.snapshot()
}

#[tauri::command]
fn player_restore_queue(
    state: tauri::State<'_, AppState>,
    request: RestoreQueueRequest,
) -> PlayerSnapshot {
    state.audio.restore_queue(
        request.tracks,
        request.start_index,
        request.scope,
        request.playback_order,
        request.repeat_mode,
    );
    state.audio.snapshot()
}

#[tauri::command]
fn player_append_to_queue(
    state: tauri::State<'_, AppState>,
    request: AppendQueueRequest,
) -> PlayerSnapshot {
    state.audio.append_to_queue(request.tracks, request.scope);
    state.audio.snapshot()
}

#[tauri::command]
fn player_play_entry(state: tauri::State<'_, AppState>, queue_entry_id: String) -> PlayerSnapshot {
    state.audio.play_queue_entry(&queue_entry_id);
    state.audio.snapshot()
}

#[tauri::command]
fn player_next(state: tauri::State<'_, AppState>) -> PlayerSnapshot {
    state.audio.next();
    state.audio.snapshot()
}

#[tauri::command]
fn player_previous(state: tauri::State<'_, AppState>) -> PlayerSnapshot {
    state.audio.previous();
    state.audio.snapshot()
}

#[tauri::command]
fn player_remove_entry(
    state: tauri::State<'_, AppState>,
    queue_entry_id: String,
) -> PlayerSnapshot {
    state.audio.remove_queue_entry(&queue_entry_id);
    state.audio.snapshot()
}

#[tauri::command]
fn player_move_entry(
    state: tauri::State<'_, AppState>,
    request: MoveQueueEntryRequest,
) -> PlayerSnapshot {
    state
        .audio
        .move_queue_entry(&request.queue_entry_id, request.target_index);
    state.audio.snapshot()
}

#[tauri::command]
fn player_clear_queue(state: tauri::State<'_, AppState>) -> PlayerSnapshot {
    state.audio.clear_queue();
    state.audio.snapshot()
}

#[tauri::command]
fn player_toggle(state: tauri::State<'_, AppState>) -> PlayerSnapshot {
    state.audio.toggle();
    state.audio.snapshot()
}

#[tauri::command]
fn player_pause(state: tauri::State<'_, AppState>) -> PlayerSnapshot {
    state.audio.pause();
    state.audio.snapshot()
}

#[tauri::command]
fn player_seek(state: tauri::State<'_, AppState>, seconds: f64) -> PlayerSnapshot {
    state.audio.seek(seconds);
    state.audio.snapshot()
}

#[tauri::command]
fn player_retry(state: tauri::State<'_, AppState>) -> PlayerSnapshot {
    state.audio.retry();
    state.audio.snapshot()
}

#[tauri::command]
fn player_set_volume(state: tauri::State<'_, AppState>, volume: f64) -> PlayerSnapshot {
    state.audio.set_volume(volume);
    state.audio.snapshot()
}

#[tauri::command]
fn player_toggle_order(state: tauri::State<'_, AppState>) -> PlayerSnapshot {
    state.audio.toggle_playback_order();
    state.audio.snapshot()
}

#[tauri::command]
fn player_cycle_repeat(state: tauri::State<'_, AppState>) -> PlayerSnapshot {
    state.audio.cycle_repeat_mode();
    state.audio.snapshot()
}

#[tauri::command]
fn player_refresh_queue_tracks(
    state: tauri::State<'_, AppState>,
    tracks: Vec<TrackSummary>,
) -> bool {
    state.audio.refresh_queue_tracks(tracks)
}

// ---- Network & diagnostics commands ----

#[tauri::command]
fn network_get_settings(state: tauri::State<'_, AppState>) -> NetworkSettings {
    state.network_policy.get_settings()
}

#[tauri::command]
fn network_update_settings(
    state: tauri::State<'_, AppState>,
    settings: NetworkSettings,
) -> Result<NetworkSettingsUpdateResult, String> {
    let result = state.network_policy.update(settings)?;
    if result.connections_reset {
        state
            .diagnostics
            .record_lifecycle_event("proxy-reset", state.network_policy.get_proxy_mode());
        if let Some(session_id) = state.connection.get_current_session_id() {
            state.revoke_session(&session_id);
        }
    }
    Ok(result)
}

#[tauri::command]
fn network_list_diagnostics(state: tauri::State<'_, AppState>) -> Vec<NetworkDiagnosticEntry> {
    state.diagnostics.list()
}

#[tauri::command]
async fn network_export_diagnostics(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<ExportDiagnosticsResult, String> {
    let title = if state.desktop_state.get_preferences().language == "en-US" {
        "Export Sonavi Connection Diagnostics"
    } else {
        "导出 Sonavi 连接诊断"
    };
    let default_name = format!(
        "sonavi-diagnostics-{}.json",
        chrono::Utc::now().format("%Y-%m-%d")
    );
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title(title)
        .set_file_name(default_name)
        .add_filter("JSON", &["json"])
        .save_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(file_path) = rx.await.ok().flatten() else {
        return Ok(ExportDiagnosticsResult {
            exported: false,
            cancelled: true,
        });
    };
    let path_buf = file_path
        .into_path()
        .map_err(|_| "无法写入诊断文件路径。".to_string())?;
    let app_version = app.package_info().version.to_string();
    let text = state.diagnostics.export_text(&app_version);
    tokio::fs::write(&path_buf, text)
        .await
        .map_err(|e| e.to_string())?;
    Ok(ExportDiagnosticsResult {
        exported: true,
        cancelled: false,
    })
}

#[tauri::command]
fn network_report_playback_buffer(
    state: tauri::State<'_, AppState>,
    request: PlaybackBufferDiagnosticRequest,
) -> Result<(), String> {
    if request.event != "buffer-start" && request.event != "buffer-end" {
        return Err("无效的缓冲事件类型。".to_string());
    }
    if request.event == "buffer-start" && request.duration_ms != 0 {
        return Err("缓冲开始事件的持续时间必须为 0。".to_string());
    }
    if request.duration_ms > 3_600_000 {
        return Err("缓冲持续时间超出允许范围。".to_string());
    }
    state.diagnostics.record(DiagnosticRecordInput {
        stage: "playback-buffer".to_string(),
        proxy_mode: state.network_policy.get_proxy_mode(),
        operation: None,
        request_context: None,
        attempt: None,
        event: Some(request.event),
        status: None,
        content_type: None,
        response_headers_ms: None,
        response_bytes: None,
        queue_ms: None,
        upstream_ms: None,
        error_category: "none".to_string(),
        error_name: None,
        error_detail: None,
        duration_ms: request.duration_ms,
    });
    Ok(())
}

#[tauri::command]
fn network_create_transcode_seek(
    state: tauri::State<'_, AppState>,
    request: TranscodeSeekRequest,
) -> TranscodeSeekResult {
    let Some(connected) = state.connection.get_session(&request.session_id) else {
        return TranscodeSeekResult::Err {
            ok: false,
            message: "当前服务器未确认支持转码跳转。".to_string(),
        };
    };
    if !connected.supports_extension("transcodeOffset") {
        return TranscodeSeekResult::Err {
            ok: false,
            message: "当前服务器未确认支持转码跳转。".to_string(),
        };
    }
    let settings = state.network_policy.get_settings();
    let stream_url = state.media_handles.create(MediaHandle::Audio {
        session_id: request.session_id,
        resource_id: request.track_id,
        stream_mode: Some("transcode".to_string()),
        max_bit_rate: Some(settings.playback.max_bit_rate),
        time_offset: Some(request.time_offset),
    });
    TranscodeSeekResult::Ok {
        ok: true,
        stream_url,
        timeline_offset: request.time_offset,
    }
}

// ---- Desktop commands ----

#[tauri::command]
fn desktop_get_preferences(state: tauri::State<'_, AppState>) -> DesktopPreferences {
    state.desktop_state.get_preferences()
}

#[tauri::command]
fn desktop_update_preferences(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    preferences: DesktopPreferences,
) -> Result<DesktopPreferences, String> {
    let saved = state.desktop_state.update_preferences(preferences)?;
    refresh_tray_menu(&app, &state.desktop_state, &state.audio);
    Ok(saved)
}

#[tauri::command]
fn desktop_update_playback_status(_status: DesktopPlaybackStatus) -> bool {
    true
}

#[tauri::command]
fn desktop_save_paused_queue(
    state: tauri::State<'_, AppState>,
    request: SavePausedQueueRequest,
) -> bool {
    let Some(connected) = state.connection.get_session(&request.session_id) else {
        return false;
    };
    state
        .desktop_state
        .save_paused_queue(&request, &connected.account_hash())
        .is_ok()
}

#[tauri::command]
fn desktop_restore_paused_queue(
    state: tauri::State<'_, AppState>,
    session_id: String,
) -> Option<RestoredPausedQueue> {
    let connected = state.connection.get_session(&session_id)?;
    let stored = state
        .desktop_state
        .restore_paused_queue(&connected.account_hash())?;
    let tracks = state.library.rehydrate_tracks(&session_id, &stored.tracks);
    if tracks.is_empty() {
        return None;
    }
    Some(RestoredPausedQueue {
        tracks,
        current_index: stored.current_index,
        playback_order: stored.playback_order,
        repeat_mode: stored.repeat_mode,
    })
}

#[tauri::command]
fn desktop_refresh_queue_playback(
    state: tauri::State<'_, AppState>,
    request: RefreshQueuePlaybackRequest,
) -> Option<Vec<TrackSummary>> {
    if state.connection.get_session(&request.session_id).is_none() {
        return None;
    }
    Some(
        state
            .library
            .rehydrate_tracks(&request.session_id, &request.tracks),
    )
}

#[tauri::command]
fn desktop_clear_paused_queue(state: tauri::State<'_, AppState>) -> bool {
    state.connection.get_current_session().is_some_and(|session| {
        state.desktop_state.clear_queue_for(&session.account_hash()).is_ok()
    })
}

#[tauri::command]
fn desktop_complete_quit_preparation() -> bool {
    true
}

#[tauri::command]
fn desktop_restart_application(app: tauri::AppHandle, state: tauri::State<'_, AppState>) -> bool {
    state
        .platform
        .request_restart(&app, &state.audio, &state.desktop_state)
}

#[tauri::command]
async fn desktop_get_cover_cache_info(
    state: tauri::State<'_, AppState>,
    session_id: String,
) -> Result<CoverCacheInfo, String> {
    let Some(connected) = state.connection.get_session(&session_id) else {
        return Ok(CoverCacheInfo {
            item_count: 0,
            total_bytes: 0,
            max_bytes: state.cover_cache.max_bytes(),
        });
    };
    Ok(state.cover_cache.get_info(&connected.account_hash()).await)
}

#[tauri::command]
async fn desktop_clear_cover_cache(
    state: tauri::State<'_, AppState>,
    session_id: String,
) -> Result<CoverCacheInfo, String> {
    let Some(connected) = state.connection.get_session(&session_id) else {
        return Ok(CoverCacheInfo {
            item_count: 0,
            total_bytes: 0,
            max_bytes: state.cover_cache.max_bytes(),
        });
    };
    Ok(state.cover_cache.clear(&connected.account_hash()).await)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            let state = app.state::<AppState>();
            if show_or_recreate_main_window(app, &state.desktop_state) {
                state.diagnostics.record_lifecycle_event(
                    "window-recreated",
                    state.network_policy.get_proxy_mode(),
                );
            }
        }))
        .register_asynchronous_uri_scheme_protocol("sonavi-media", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let uri = request.uri().to_string();
            let method = request.method().clone();
            tauri::async_runtime::spawn(async move {
                if method != http::Method::GET && method != http::Method::HEAD {
                    let resp = http::Response::builder()
                        .status(405)
                        .header("content-type", "text/plain; charset=utf-8")
                        .header("cache-control", "no-store")
                        .body(b"Method Not Allowed".to_vec())
                        .unwrap();
                    responder.respond(resp);
                    return;
                }
                let state = app.state::<AppState>();
                match state.cover_protocol.fetch_cover(&uri).await {
                    Ok(cover) => {
                        let body = if method == http::Method::HEAD {
                            Vec::new()
                        } else {
                            cover.bytes
                        };
                        let resp = http::Response::builder()
                            .status(200)
                            .header("content-type", cover.content_type)
                            .header("cache-control", "private, max-age=86400")
                            .body(body)
                            .unwrap();
                        responder.respond(resp);
                    }
                    Err((status, msg)) => {
                        let resp = http::Response::builder()
                            .status(status)
                            .header("content-type", "text/plain; charset=utf-8")
                            .header("cache-control", "no-store")
                            .body(msg.into_bytes())
                            .unwrap();
                        responder.respond(resp);
                    }
                }
            });
        })
        .setup(|app| {
            let user_data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("failed to resolve app data dir: {e}"))?;
            let rt_handle = tauri::async_runtime::block_on(async { tokio::runtime::Handle::current() });
            let state = AppState::new(user_data_dir, Some(rt_handle.clone()))?;

            // Wire Tray, OS Media Controls (souvlaki), and Audio Snapshot Broadcast
            setup_tray(
                app.handle(),
                state.desktop_state.clone(),
                state.audio.clone(),
                state.platform.clone(),
                state.diagnostics.clone(),
                state.network_policy.clone(),
            )?;
            state
                .platform
                .init_media_controls(app.handle(), state.audio.clone());

            let app_handle = app.handle().clone();
            let desktop_state_cb = state.desktop_state.clone();
            let audio_cb = state.audio.clone();
            let platform_cb = state.platform.clone();
            let cover_protocol_cb = state.cover_protocol.clone();
            let rt_cb = rt_handle.clone();
            let last_tray_key = parking_lot::Mutex::new((false, false, false, false));

            state.audio.add_listener(Arc::new(move |snap| {
                // Push snapshot to open WebView window (harmless no-op if WebView was destroyed!)
                let _ = app_handle.emit("sonavi://player-snapshot", snap);
                // Sync OS Media Controls (macOS NowPlaying / Windows SMTC)
                platform_cb.sync_media_controls(snap, &cover_protocol_cb, Some(&rt_cb));
                // Update Tray menu only when play/pause/next/prev enablement changes
                let status = audio_cb.desktop_status();
                let key = (
                    status.has_track,
                    status.is_playing,
                    status.can_go_previous,
                    status.can_go_next,
                );
                let mut prev = last_tray_key.lock();
                if *prev != key {
                    *prev = key;
                    drop(prev);
                    refresh_tray_menu(&app_handle, &desktop_state_cb, &audio_cb);
                }
            }));

            // Power / sleep monitoring
            let power_app = app.handle().clone();
            let power_audio = state.audio.clone();
            let power_net = state.network_policy.clone();
            let power_diag = state.diagnostics.clone();
            let power_conn = state.connection.clone();
            start_power_monitor(Arc::new(move |ev| match ev {
                PowerEvent::SuspendOrLock => {
                    power_diag.record_lifecycle_event("system-suspend", power_net.get_proxy_mode());
                    power_audio.suspend_for_system();
                }
                PowerEvent::ResumeOrUnlock => {
                    power_diag.record_lifecycle_event("system-resume", power_net.get_proxy_mode());
                    power_audio.suspend_for_system();
                    power_net.reset_connections();
                    if let Some(sid) = power_conn.get_current_session_id() {
                        power_audio.renew_session_handles(&sid);
                    }
                    emit_desktop_command(&power_app, "network-resumed");
                }
            }));

            // Restore initial main window bounds if persisted, and focus on launch/restart
            if let Some(win) = app.get_webview_window(MAIN_WINDOW_LABEL) {
                if let Some(persisted) = state.desktop_state.get_window_state() {
                    let _ = win.set_size(tauri::LogicalSize::new(
                        persisted.width as f64,
                        persisted.height as f64,
                    ));
                    if let (Some(x), Some(y)) = (persisted.x, persisted.y) {
                        let _ = win.set_position(tauri::LogicalPosition::new(x as f64, y as f64));
                    }
                    if persisted.maximized {
                        let _ = win.maximize();
                    }
                }
                let _ = win.show();
                let _ = win.set_focus();
            }

            app.manage(state);
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != MAIN_WINDOW_LABEL {
                return;
            }
            if let WindowEvent::CloseRequested { .. } = event {
                let state = window.state::<AppState>();
                save_main_window_bounds(window, &state.desktop_state);
                state.audio.flush_paused_queue();

                let close_action = state.desktop_state.get_preferences().close_action;
                if close_action == "quit" || state.platform.is_quitting() {
                    state
                        .platform
                        .request_quit(window.app_handle(), &state.audio, &state.desktop_state);
                } else {
                    state.diagnostics.record_lifecycle_event(
                        "window-closed-background",
                        state.network_policy.get_proxy_mode(),
                    );
                }
                // When close_action == "hide", we intentionally let the WebView window close & destroy!
                // RunEvent::ExitRequested prevents process exit so the Rust audio engine keeps playing
                // in the background at ~15-30 MB RAM with zero WebView overhead!
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_application_info,
            open_project_homepage,
            check_for_updates,
            open_releases_page,
            open_update_download,
            connection_test,
            connection_restore,
            connection_list_saved,
            connection_connect_saved,
            connection_delete_saved,
            connection_disconnect,
            connection_forget,
            library_list_albums,
            library_get_album,
            library_list_artists,
            library_get_artist,
            library_search,
            library_cancel_search,
            library_list_starred,
            library_set_starred,
            library_list_playlists,
            library_get_playlist,
            library_create_playlist,
            library_update_playlist,
            library_delete_playlist,
            playback_get_lyrics,
            playback_report,
            player_get_snapshot,
            player_replace_queue,
            player_restore_queue,
            player_append_to_queue,
            player_play_entry,
            player_next,
            player_previous,
            player_remove_entry,
            player_move_entry,
            player_clear_queue,
            player_toggle,
            player_pause,
            player_seek,
            player_retry,
            player_set_volume,
            player_toggle_order,
            player_cycle_repeat,
            player_refresh_queue_tracks,
            network_get_settings,
            network_update_settings,
            network_list_diagnostics,
            network_export_diagnostics,
            network_report_playback_buffer,
            network_create_transcode_seek,
            desktop_get_preferences,
            desktop_update_preferences,
            desktop_update_playback_status,
            desktop_save_paused_queue,
            desktop_restore_paused_queue,
            desktop_refresh_queue_playback,
            desktop_clear_paused_queue,
            desktop_complete_quit_preparation,
            desktop_restart_application,
            desktop_get_cover_cache_info,
            desktop_clear_cover_cache,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Sonavi");

    app.run(|app_handle, event| match event {
        RunEvent::ExitRequested { api, .. } => {
            let state = app_handle.state::<AppState>();
            if !state.platform.is_quitting()
                && state.desktop_state.get_preferences().close_action == "hide"
            {
                // Keep Rust backend alive after WebView window is destroyed!
                api.prevent_exit();
            } else {
                state.audio.flush_paused_queue();
                state.cover_protocol.clear_now_playing_cover_sync();
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen {
            has_visible_windows,
            ..
        } => {
            if !has_visible_windows {
                let state = app_handle.state::<AppState>();
                if show_or_recreate_main_window(app_handle, &state.desktop_state) {
                    state.diagnostics.record_lifecycle_event(
                        "window-recreated",
                        state.network_policy.get_proxy_mode(),
                    );
                }
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_expected_application_info() {
        let info = build_application_info("0.1.0-rc.8".to_string());
        assert_eq!(info.name, "Sonavi");
        assert_eq!(info.version, "0.1.0-rc.8");
        assert_eq!(info.close_behavior, "hide-window");
        assert!(info.can_hide_to_background);
    }
}
