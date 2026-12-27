pub mod power;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::audio::{AudioEngineState, NativeAudioEngine, PlayerSnapshot};
use crate::desktop_state::{DesktopStateService, PersistedWindowState};
use crate::diagnostics::NetworkDiagnosticRecorder;
use crate::network::NetworkPolicyService;

pub const MAIN_WINDOW_LABEL: &str = "main";
pub const TRAY_ID: &str = "sonavi-tray";

pub struct PlatformController {
    quitting: AtomicBool,
    restart_requested: AtomicBool,
    media_controls: Mutex<Option<MediaControls>>,
}

impl Default for PlatformController {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformController {
    pub fn new() -> Self {
        Self {
            quitting: AtomicBool::new(false),
            restart_requested: AtomicBool::new(false),
            media_controls: Mutex::new(None),
        }
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }

    pub fn mark_quitting(&self) {
        self.quitting.store(true, Ordering::SeqCst);
    }

    pub fn request_restart(
        &self,
        app: &AppHandle,
        audio: &NativeAudioEngine,
        desktop_state: &DesktopStateService,
    ) -> bool {
        if self.restart_requested.swap(true, Ordering::SeqCst) {
            return false;
        }
        save_main_window_bounds_from_app(app, desktop_state);
        self.mark_quitting();
        audio.flush_paused_queue();
        audio.pause();
        app.request_restart();
        true
    }

    pub fn request_quit(
        &self,
        app: &AppHandle,
        audio: &NativeAudioEngine,
        desktop_state: &DesktopStateService,
    ) {
        save_main_window_bounds_from_app(app, desktop_state);
        self.mark_quitting();
        audio.flush_paused_queue();
        audio.pause();
        app.exit(0);
    }

    pub fn init_media_controls(
        &self,
        #[allow(unused_variables)] app: &AppHandle,
        audio: Arc<NativeAudioEngine>,
    ) {
        #[cfg(target_os = "macos")]
        let hwnd: Option<*mut std::ffi::c_void> = None;

        #[cfg(target_os = "windows")]
        let hwnd: Option<*mut std::ffi::c_void> = app
            .get_webview_window(MAIN_WINDOW_LABEL)
            .and_then(|w| w.hwnd().ok())
            .map(|h| h.0 as *mut std::ffi::c_void);

        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let hwnd: Option<*mut std::ffi::c_void> = None;

        #[cfg(target_os = "windows")]
        if hwnd.is_none() {
            return;
        }

        let config = PlatformConfig {
            dbus_name: "sonavi",
            display_name: "Sonavi",
            hwnd,
        };

        let Ok(mut controls) = MediaControls::new(config) else {
            return;
        };

        let audio_cb = audio.clone();
        let _ = controls.attach(move |event: MediaControlEvent| match event {
            MediaControlEvent::Play => audio_cb.play(),
            MediaControlEvent::Pause => audio_cb.pause(),
            MediaControlEvent::Toggle => audio_cb.toggle(),
            MediaControlEvent::Next => audio_cb.next(),
            MediaControlEvent::Previous => audio_cb.previous(),
            MediaControlEvent::Stop => audio_cb.pause(),
            MediaControlEvent::SetPosition(MediaPosition(dur)) => {
                audio_cb.seek(dur.as_secs_f64());
            }
            MediaControlEvent::SeekBy(dir, delta) => {
                let cur = audio_cb.snapshot().current_time;
                let next = match dir {
                    souvlaki::SeekDirection::Forward => cur + delta.as_secs_f64(),
                    souvlaki::SeekDirection::Backward => (cur - delta.as_secs_f64()).max(0.0),
                };
                audio_cb.seek(next);
            }
            _ => {}
        });

        *self.media_controls.lock() = Some(controls);
    }

    pub fn sync_media_controls(&self, snap: &PlayerSnapshot) {
        let mut guard = self.media_controls.lock();
        let Some(controls) = guard.as_mut() else {
            return;
        };

        let current = snap
            .current_entry_id
            .as_deref()
            .and_then(|id| snap.queue.iter().find(|e| e.queue_entry_id == id));

        if let Some(entry) = current {
            let dur = (snap.duration.max(entry.track.duration) > 0.0)
                .then(|| Duration::from_secs_f64(snap.duration.max(entry.track.duration)));
            let _ = controls.set_metadata(MediaMetadata {
                title: Some(&entry.track.title),
                artist: Some(&entry.track.artist),
                album: Some(&entry.track.album),
                duration: dur,
                cover_url: None,
            });
            let pos = Some(MediaPosition(Duration::from_secs_f64(
                snap.current_time.max(0.0),
            )));
            let playback = match snap.state {
                AudioEngineState::Playing
                | AudioEngineState::Loading
                | AudioEngineState::Buffering
                | AudioEngineState::Seeking => MediaPlayback::Playing { progress: pos },
                AudioEngineState::Paused | AudioEngineState::Ended | AudioEngineState::Error => {
                    MediaPlayback::Paused { progress: pos }
                }
                AudioEngineState::Idle => MediaPlayback::Stopped,
            };
            let _ = controls.set_playback(playback);
        } else {
            let _ = controls.set_playback(MediaPlayback::Stopped);
        }
    }
}

pub fn build_tray_menu(
    app: &AppHandle,
    language: &str,
    has_track: bool,
    is_playing: bool,
    can_prev: bool,
    can_next: bool,
) -> tauri::Result<Menu<tauri::Wry>> {
    let en = language == "en-US";
    let show_label = if en { "Show Sonavi" } else { "显示 Sonavi" };
    let toggle_label = if is_playing {
        if en { "Pause" } else { "暂停" }
    } else if en {
        "Play"
    } else {
        "播放"
    };
    let prev_label = if en { "Previous Track" } else { "上一首" };
    let next_label = if en { "Next Track" } else { "下一首" };
    let restart_label = if en { "Restart Sonavi" } else { "重启 Sonavi" };
    let quit_label = if en { "Quit Sonavi" } else { "真正退出 Sonavi" };

    let show = MenuItemBuilder::with_id("tray-show", show_label).build(app)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let toggle = MenuItemBuilder::with_id("tray-toggle", toggle_label)
        .enabled(has_track)
        .build(app)?;
    let prev = MenuItemBuilder::with_id("tray-prev", prev_label)
        .enabled(can_prev)
        .build(app)?;
    let next = MenuItemBuilder::with_id("tray-next", next_label)
        .enabled(can_next)
        .build(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let restart = MenuItemBuilder::with_id("tray-restart", restart_label).build(app)?;
    let quit = MenuItemBuilder::with_id("tray-quit", quit_label).build(app)?;

    MenuBuilder::new(app)
        .items(&[&show, &sep1, &toggle, &prev, &next, &sep2, &restart, &quit])
        .build()
}

pub fn setup_tray(
    app: &AppHandle,
    desktop_state: Arc<DesktopStateService>,
    audio: Arc<NativeAudioEngine>,
    platform: Arc<PlatformController>,
    diagnostics: Arc<NetworkDiagnosticRecorder>,
    network_policy: Arc<NetworkPolicyService>,
) -> tauri::Result<()> {
    let lang = desktop_state.get_preferences().language;
    let status = audio.desktop_status();
    let menu = build_tray_menu(
        app,
        &lang,
        status.has_track,
        status.is_playing,
        status.can_go_previous,
        status.can_go_next,
    )?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("Sonavi")
        .show_menu_on_left_click(false);

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    let audio_menu = audio.clone();
    let platform_menu = platform.clone();
    let desktop_menu = desktop_state.clone();
    let diag_menu = diagnostics.clone();
    let net_menu = network_policy.clone();
    builder = builder.on_menu_event(move |app, event| match event.id().as_ref() {
        "tray-show" => {
            if show_or_recreate_main_window(app, &desktop_menu) {
                diag_menu.record_lifecycle_event("window-recreated", net_menu.get_proxy_mode());
            }
        }
        "tray-toggle" => audio_menu.toggle(),
        "tray-prev" => audio_menu.previous(),
        "tray-next" => audio_menu.next(),
        "tray-restart" => {
            platform_menu.request_restart(app, &audio_menu, &desktop_menu);
        }
        "tray-quit" => platform_menu.request_quit(app, &audio_menu, &desktop_menu),
        _ => {}
    });

    let desktop_click = desktop_state.clone();
    let diag_click = diagnostics;
    let net_click = network_policy;
    builder = builder.on_tray_icon_event(move |tray, event| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            if show_or_recreate_main_window(tray.app_handle(), &desktop_click) {
                diag_click.record_lifecycle_event("window-recreated", net_click.get_proxy_mode());
            }
        }
    });

    builder.build(app)?;
    Ok(())
}

pub fn refresh_tray_menu(
    app: &AppHandle,
    desktop_state: &DesktopStateService,
    audio: &NativeAudioEngine,
) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let lang = desktop_state.get_preferences().language;
    let status = audio.desktop_status();
    if let Ok(menu) = build_tray_menu(
        app,
        &lang,
        status.has_track,
        status.is_playing,
        status.can_go_previous,
        status.can_go_next,
    ) {
        let _ = tray.set_menu(Some(menu));
    }
}

/// Shows the existing main window, or **recreates** a fresh WebView window if it was destroyed
/// on close-to-background (keeping idle/background playback at ~15–30 MB RAM!).
/// Returns `true` when a new WebView window was recreated.
pub fn show_or_recreate_main_window(app: &AppHandle, desktop_state: &DesktopStateService) -> bool {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        return false;
    }

    let persisted = desktop_state.get_window_state();
    let width = persisted.as_ref().map(|s| s.width as f64).unwrap_or(1240.0);
    let height = persisted.as_ref().map(|s| s.height as f64).unwrap_or(800.0);

    let mut builder = WebviewWindowBuilder::new(
        app,
        MAIN_WINDOW_LABEL,
        WebviewUrl::App("index.html".into()),
    )
    .title("Sonavi")
    .inner_size(width, height)
    .min_inner_size(960.0, 640.0)
    .resizable(true)
    .decorations(true)
    .visible(true);

    if let Some(ref st) = persisted {
        if let (Some(x), Some(y)) = (st.x, st.y) {
            builder = builder.position(x as f64, y as f64);
        }
    }

    if let Ok(win) = builder.build() {
        if persisted.as_ref().map(|s| s.maximized).unwrap_or(false) {
            let _ = win.maximize();
        }
        let _ = win.set_focus();
        return true;
    }
    false
}

pub fn save_main_window_bounds_from_app(
    app: &AppHandle,
    desktop_state: &DesktopStateService,
) {
    if let Some(win) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        save_main_window_bounds(&win.as_ref().window(), desktop_state);
    }
}

pub fn save_main_window_bounds(
    window: &tauri::Window,
    desktop_state: &DesktopStateService,
) {
    let maximized = window.is_maximized().unwrap_or(false);
    let Ok(size) = window.inner_size() else {
        return;
    };
    let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
    let logical_w = ((size.width as f64) / scale).round() as u32;
    let logical_h = ((size.height as f64) / scale).round() as u32;
    let pos = window.outer_position().ok().map(|p| {
        (
            ((p.x as f64) / scale).round() as i32,
            ((p.y as f64) / scale).round() as i32,
        )
    });
    let _ = desktop_state.save_window_state(PersistedWindowState {
        x: pos.map(|p| p.0),
        y: pos.map(|p| p.1),
        width: logical_w.max(960),
        height: logical_h.max(640),
        maximized,
    });
}

pub fn emit_desktop_command(app: &AppHandle, command: &str) {
    let _ = app.emit("sonavi://desktop-command", command);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_controller_tracks_quitting_flag() {
        let controller = PlatformController::new();
        assert!(!controller.is_quitting());
        controller.mark_quitting();
        assert!(controller.is_quitting());
    }
}
