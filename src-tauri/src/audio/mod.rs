pub mod decoder;
pub mod engine;
pub mod stream;

use serde::{Deserialize, Serialize};

use crate::models::TrackSummary;

pub use engine::NativeAudioEngine;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioEngineState {
    Idle,
    Loading,
    Playing,
    Paused,
    Buffering,
    Seeking,
    Ended,
    Error,
}

impl AudioEngineState {
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Loading | Self::Playing | Self::Buffering | Self::Seeking
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackScope {
    pub session_id: String,
    pub server_id: String,
    pub account_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueEntry {
    pub queue_entry_id: String,
    pub track_id: String,
    pub scope: PlaybackScope,
    pub track: TrackSummary,
    #[serde(skip)]
    pub cover_art_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSnapshot {
    pub state: AudioEngineState,
    pub current_time: f64,
    pub duration: f64,
    pub volume: f64,
    pub error_message: String,
    pub generation_id: u64,
    pub queue: Vec<QueueEntry>,
    pub current_entry_id: Option<String>,
    pub playback_order: String,
    pub repeat_mode: String,
    pub playback_history: Vec<String>,
    pub can_go_next: bool,
    pub scrobble_error: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceQueueRequest {
    pub tracks: Vec<TrackSummary>,
    pub start_index: usize,
    pub scope: PlaybackScope,
    #[serde(default = "default_true")]
    pub autoplay: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreQueueRequest {
    pub tracks: Vec<TrackSummary>,
    pub start_index: usize,
    pub scope: PlaybackScope,
    pub playback_order: String,
    pub repeat_mode: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppendQueueRequest {
    pub tracks: Vec<TrackSummary>,
    pub scope: PlaybackScope,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveQueueEntryRequest {
    pub queue_entry_id: String,
    pub target_index: usize,
}
