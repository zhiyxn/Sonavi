use std::path::PathBuf;

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::{DesktopPreferences, PausedQueueTrack, SavePausedQueueRequest};

const STATE_FILE_NAME: &str = "desktop-state.v1.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedWindowState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredPausedQueue {
    pub account_hash: String,
    pub tracks: Vec<PausedQueueTrack>,
    pub current_index: usize,
    pub playback_order: String,
    pub repeat_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DesktopStateFile {
    version: u32,
    #[serde(default)]
    preferences: DesktopPreferences,
    #[serde(skip_serializing_if = "Option::is_none")]
    window: Option<PersistedWindowState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    paused_queue: Option<StoredPausedQueue>,
}

impl Default for DesktopStateFile {
    fn default() -> Self {
        Self {
            version: 1,
            preferences: DesktopPreferences::default(),
            window: None,
            paused_queue: None,
        }
    }
}

pub struct DesktopStateService {
    file_path: PathBuf,
    state: RwLock<DesktopStateFile>,
}

impl DesktopStateService {
    pub fn new(user_data_dir: PathBuf) -> Self {
        let file_path = user_data_dir.join(STATE_FILE_NAME);
        let state = std::fs::read_to_string(&file_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<DesktopStateFile>(&raw).ok())
            .map(Self::sanitize_state)
            .unwrap_or_default();
        Self {
            file_path,
            state: RwLock::new(state),
        }
    }

    fn sanitize_state(mut file: DesktopStateFile) -> DesktopStateFile {
        file.version = 1;
        if file.preferences.close_action != "hide" && file.preferences.close_action != "quit" {
            file.preferences.close_action = "hide".to_string();
        }
        if !matches!(file.preferences.theme.as_str(), "system" | "light" | "dark") {
            file.preferences.theme = "system".to_string();
        }
        if file.preferences.language != "zh-CN" && file.preferences.language != "en-US" {
            file.preferences.language = "zh-CN".to_string();
        }
        if !file.preferences.volume.is_finite() {
            file.preferences.volume = 1.0;
        }
        file.preferences.volume = file.preferences.volume.clamp(0.0, 1.0);
        file
    }

    fn update(&self, change: impl FnOnce(&mut DesktopStateFile)) -> Result<(), String> {
        let mut guard = self.state.write();
        let mut next = guard.clone();
        change(&mut next);
        self.persist(&next)?;
        *guard = next;
        Ok(())
    }

    pub fn get_preferences(&self) -> DesktopPreferences {
        self.state.read().preferences.clone()
    }

    pub fn update_preferences(
        &self,
        prefs: DesktopPreferences,
    ) -> Result<DesktopPreferences, String> {
        if prefs.close_action != "hide" && prefs.close_action != "quit" {
            return Err("无效的关闭动作偏好。".to_string());
        }
        if !matches!(prefs.theme.as_str(), "system" | "light" | "dark") {
            return Err("无效的主题偏好。".to_string());
        }
        if prefs.language != "zh-CN" && prefs.language != "en-US" {
            return Err("不支持的语言设置。".to_string());
        }
        if !prefs.volume.is_finite() || !(0.0..=1.0).contains(&prefs.volume) {
            return Err("无效的音量范围。".to_string());
        }

        self.update(|state| state.preferences = prefs.clone())?;
        Ok(prefs)
    }

    pub fn get_window_state(&self) -> Option<PersistedWindowState> {
        self.state.read().window.clone()
    }

    pub fn save_window_state(&self, win: PersistedWindowState) -> Result<(), String> {
        if win.width < 960 || win.width > 16_384 || win.height < 640 || win.height > 16_384 {
            return Ok(());
        }
        self.update(|state| state.window = Some(win))
    }

    pub fn save_paused_queue(
        &self,
        request: &SavePausedQueueRequest,
        account_hash: &str,
    ) -> Result<(), String> {
        if request.tracks.is_empty() {
            return self.clear_queue_for(account_hash);
        }
        let clamped_tracks: Vec<PausedQueueTrack> =
            request.tracks.iter().take(1_000).cloned().collect();
        let current_index = request
            .current_index
            .min(clamped_tracks.len().saturating_sub(1));
        let playback_order = if request.playback_order == "shuffle" {
            "shuffle".to_string()
        } else {
            "sequential".to_string()
        };
        let repeat_mode = match request.repeat_mode.as_str() {
            "all" | "one" => request.repeat_mode.clone(),
            _ => "off".to_string(),
        };

        self.update(|state| {
            state.paused_queue = Some(StoredPausedQueue {
                account_hash: account_hash.to_string(),
                tracks: clamped_tracks,
                current_index,
                playback_order,
                repeat_mode,
            });
        })
    }

    pub fn restore_paused_queue(&self, account_hash: &str) -> Option<StoredPausedQueue> {
        let guard = self.state.read();
        let stored = guard.paused_queue.as_ref()?;
        if stored.account_hash != account_hash || stored.tracks.is_empty() {
            return None;
        }
        Some(stored.clone())
    }

    pub fn clear_queue_for(&self, account_hash: &str) -> Result<(), String> {
        self.update(|state| {
            if state
                .paused_queue
                .as_ref()
                .is_some_and(|q| q.account_hash == account_hash)
            {
                state.paused_queue = None;
            }
        })
    }

    fn persist(&self, snapshot: &DesktopStateFile) -> Result<(), String> {
        if let Some(parent) = self.file_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let temp = self
            .file_path
            .with_extension(format!("{}.tmp", Uuid::new_v4()));
        let json = serde_json::to_string_pretty(snapshot).map_err(|e| e.to_string())?;
        std::fs::write(&temp, json).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&temp, &self.file_path).map_err(|e| {
            let _ = std::fs::remove_file(&temp);
            e.to_string()
        })
    }
}
