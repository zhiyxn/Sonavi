use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use rand::seq::SliceRandom;
use tokio::runtime::Handle;
use uuid::Uuid;

use crate::audio::decoder::{spawn_decode_thread, DecodeEvent, DecodeJobConfig, PlaybackControl};
use crate::audio::{AudioEngineState, PlaybackScope, PlayerSnapshot, QueueEntry};
use crate::connection::ConnectionService;
use crate::desktop_state::DesktopStateService;
use crate::diagnostics::{DiagnosticRecordInput, NetworkDiagnosticRecorder};
use crate::media_handles::MediaHandleRegistry;
use crate::models::{
    DesktopPlaybackStatus, PausedQueueTrack, PlaybackSeekMode, PlaybackStreamMode,
    SavePausedQueueRequest, TrackSummary,
};
use crate::network::NetworkPolicyService;
use crate::opensubsonic::{build_endpoint_url, OpenSubsonicClient};

const MAX_CONTINUOUS_PROGRESS_SECS: f64 = 5.0;
const MAX_SUBMISSION_SECS: f64 = 240.0;

#[derive(Default)]
struct ScrobbleTracker {
    active_entry_id: Option<String>,
    previous_state: Option<AudioEngineState>,
    previous_time: f64,
    listened_seconds: f64,
    played_at_ms: u64,
    now_playing_sent: bool,
    submission_sent: bool,
}

#[derive(Default)]
struct BufferTracker {
    active_entry_id: Option<String>,
    started_at: Option<Instant>,
}

struct EngineInner {
    state: AudioEngineState,
    current_time: f64,
    duration: f64,
    timeline_offset: f64,
    volume: f64,
    error_message: String,
    scrobble_error: String,
    generation_id: u64,
    queue: Vec<QueueEntry>,
    current_entry_id: Option<String>,
    playback_order: String,
    repeat_mode: String,
    shuffle_order: Vec<String>,
    playback_history: Vec<String>,
    auto_recovery_attempted: HashSet<String>,
    active_control: Option<Arc<PlaybackControl>>,
    active_fallback_url: Option<String>,
    scrobble: ScrobbleTracker,
    buffer: BufferTracker,
}

impl Default for EngineInner {
    fn default() -> Self {
        Self {
            state: AudioEngineState::Idle,
            current_time: 0.0,
            duration: 0.0,
            timeline_offset: 0.0,
            volume: 1.0,
            error_message: String::new(),
            scrobble_error: String::new(),
            generation_id: 0,
            queue: Vec::new(),
            current_entry_id: None,
            playback_order: "sequential".to_string(),
            repeat_mode: "off".to_string(),
            shuffle_order: Vec::new(),
            playback_history: Vec::new(),
            auto_recovery_attempted: HashSet::new(),
            active_control: None,
            active_fallback_url: None,
            scrobble: ScrobbleTracker::default(),
            buffer: BufferTracker::default(),
        }
    }
}

pub type SnapshotListener = Arc<dyn Fn(&PlayerSnapshot) + Send + Sync>;

pub struct NativeAudioEngine {
    inner: Mutex<EngineInner>,
    connection: Arc<ConnectionService>,
    media_handles: Arc<MediaHandleRegistry>,
    network_policy: Arc<NetworkPolicyService>,
    diagnostics: Arc<NetworkDiagnosticRecorder>,
    desktop_state: Arc<DesktopStateService>,
    rt_handle: Option<Handle>,
    listeners: Mutex<Vec<SnapshotListener>>,
}

impl NativeAudioEngine {
    pub fn new(
        connection: Arc<ConnectionService>,
        media_handles: Arc<MediaHandleRegistry>,
        network_policy: Arc<NetworkPolicyService>,
        diagnostics: Arc<NetworkDiagnosticRecorder>,
        desktop_state: Arc<DesktopStateService>,
        rt_handle: Option<Handle>,
    ) -> Arc<Self> {
        let initial_vol = desktop_state.get_preferences().volume;
        let mut inner = EngineInner::default();
        inner.volume = initial_vol.clamp(0.0, 1.0);
        Arc::new(Self {
            inner: Mutex::new(inner),
            connection,
            media_handles,
            network_policy,
            diagnostics,
            desktop_state,
            rt_handle,
            listeners: Mutex::new(Vec::new()),
        })
    }

    pub fn add_listener(&self, listener: SnapshotListener) {
        self.listeners.lock().push(listener);
    }

    pub fn snapshot(&self) -> PlayerSnapshot {
        let g = self.inner.lock();
        Self::build_snapshot(&g)
    }

    pub fn desktop_status(&self) -> DesktopPlaybackStatus {
        let g = self.inner.lock();
        let current = g
            .current_entry_id
            .as_deref()
            .and_then(|id| g.queue.iter().find(|e| e.queue_entry_id == id));
        let has_track = current.is_some();
        let can_go_next = Self::get_next_entry_id(&g).is_some();
        DesktopPlaybackStatus {
            has_track,
            is_playing: g.state.is_active(),
            can_go_previous: has_track,
            can_go_next,
            title: current.map(|c| c.track.title.clone()),
            artist: current.map(|c| c.track.artist.clone()),
            album: current.map(|c| c.track.album.clone()),
        }
    }

    fn build_snapshot(g: &EngineInner) -> PlayerSnapshot {
        PlayerSnapshot {
            state: g.state,
            current_time: g.current_time,
            duration: g.duration,
            volume: g.volume,
            error_message: g.error_message.clone(),
            generation_id: g.generation_id,
            queue: g.queue.clone(),
            current_entry_id: g.current_entry_id.clone(),
            playback_order: g.playback_order.clone(),
            repeat_mode: g.repeat_mode.clone(),
            playback_history: g.playback_history.clone(),
            scrobble_error: g.scrobble_error.clone(),
        }
    }

    fn emit_snapshot(&self, snapshot: &PlayerSnapshot) {
        let listeners = self.listeners.lock().clone();
        for listener in listeners {
            listener(snapshot);
        }
    }

    fn persist_queue_snapshot(&self, g: &EngineInner) {
        let Some(first_scope) = g.queue.first().map(|e| &e.scope) else {
            return;
        };
        let Some(connected) = self.connection.get_session(&first_scope.session_id) else {
            return;
        };
        let current_index = g
            .current_entry_id
            .as_deref()
            .and_then(|id| g.queue.iter().position(|e| e.queue_entry_id == id))
            .unwrap_or(0);
        let tracks: Vec<PausedQueueTrack> = g
            .queue
            .iter()
            .map(|e| PausedQueueTrack {
                id: e.track.id.clone(),
                title: e.track.title.clone(),
                artist: e.track.artist.clone(),
                album: e.track.album.clone(),
                duration: e.track.duration,
                track: e.track.track,
                disc: e.track.disc,
                content_type: e.track.content_type.clone(),
                cover_art_id: None,
                starred: e.track.starred,
            })
            .collect();
        let req = SavePausedQueueRequest {
            session_id: connected.session_id.clone(),
            tracks,
            current_index,
            playback_order: g.playback_order.clone(),
            repeat_mode: g.repeat_mode.clone(),
        };
        let _ = self
            .desktop_state
            .save_paused_queue(&req, &connected.account_hash());
    }

    pub fn flush_paused_queue(&self) {
        let g = self.inner.lock();
        if !g.queue.is_empty() {
            self.persist_queue_snapshot(&g);
        }
    }

    fn ordered_entry_ids(g: &EngineInner) -> Vec<String> {
        if g.playback_order == "shuffle" {
            let valid: HashSet<&str> = g.queue.iter().map(|e| e.queue_entry_id.as_str()).collect();
            g.shuffle_order
                .iter()
                .filter(|id| valid.contains(id.as_str()))
                .cloned()
                .collect()
        } else {
            g.queue.iter().map(|e| e.queue_entry_id.clone()).collect()
        }
    }

    fn get_next_entry_id(g: &EngineInner) -> Option<String> {
        let order = Self::ordered_entry_ids(g);
        if order.is_empty() {
            return None;
        }
        let Some(ref cur) = g.current_entry_id else {
            return order.first().cloned();
        };
        if let Some(pos) = order.iter().position(|id| id == cur) {
            if pos + 1 < order.len() {
                return Some(order[pos + 1].clone());
            }
        }
        if g.repeat_mode == "all" {
            order.first().cloned()
        } else {
            None
        }
    }

    pub fn replace_queue(
        self: &Arc<Self>,
        tracks: Vec<TrackSummary>,
        start_index: usize,
        scope: PlaybackScope,
        autoplay: bool,
    ) {
        let target_entry = {
            let mut g = self.inner.lock();
            Self::stop_active_locked(&mut g, &self.diagnostics, self.network_policy.get_proxy_mode());
            g.auto_recovery_attempted.clear();
            g.queue = tracks
                .into_iter()
                .map(|track| QueueEntry {
                    queue_entry_id: Uuid::new_v4().to_string(),
                    track_id: track.id.clone(),
                    scope: scope.clone(),
                    track,
                })
                .collect();
            if g.playback_order == "shuffle" {
                let mut ids: Vec<String> = g.queue.iter().map(|e| e.queue_entry_id.clone()).collect();
                ids.shuffle(&mut rand::thread_rng());
                g.shuffle_order = ids;
            } else {
                g.shuffle_order.clear();
            }
            g.playback_history.clear();
            if g.queue.is_empty() {
                g.current_entry_id = None;
                g.state = AudioEngineState::Idle;
                g.current_time = 0.0;
                g.duration = 0.0;
                g.error_message.clear();
                let snap = Self::build_snapshot(&g);
                drop(g);
                self.emit_snapshot(&snap);
                return;
            }
            let safe_idx = start_index.min(g.queue.len() - 1);
            let entry = g.queue[safe_idx].clone();
            self.persist_queue_snapshot(&g);
            entry
        };

        self.load_entry(&target_entry, autoplay, true, None, None, false);
    }

    pub fn restore_queue(
        self: &Arc<Self>,
        tracks: Vec<TrackSummary>,
        start_index: usize,
        scope: PlaybackScope,
        playback_order: String,
        repeat_mode: String,
    ) {
        {
            let mut g = self.inner.lock();
            g.playback_order = if playback_order == "shuffle" {
                "shuffle".to_string()
            } else {
                "sequential".to_string()
            };
            g.repeat_mode = match repeat_mode.as_str() {
                "all" | "one" => repeat_mode,
                _ => "off".to_string(),
            };
        }
        self.replace_queue(tracks, start_index, scope, false);
    }

    pub fn append_to_queue(self: &Arc<Self>, tracks: Vec<TrackSummary>, scope: PlaybackScope) {
        if tracks.is_empty() {
            return;
        }
        let load_first = {
            let mut g = self.inner.lock();
            let additions: Vec<QueueEntry> = tracks
                .into_iter()
                .map(|track| QueueEntry {
                    queue_entry_id: Uuid::new_v4().to_string(),
                    track_id: track.id.clone(),
                    scope: scope.clone(),
                    track,
                })
                .collect();
            let mut add_ids: Vec<String> =
                additions.iter().map(|e| e.queue_entry_id.clone()).collect();
            let was_empty = g.current_entry_id.is_none();
            let first = additions.first().cloned();
            g.queue.extend(additions);
            if g.playback_order == "shuffle" {
                add_ids.shuffle(&mut rand::thread_rng());
                g.shuffle_order.extend(add_ids);
            }
            self.persist_queue_snapshot(&g);
            let snap = Self::build_snapshot(&g);
            drop(g);
            self.emit_snapshot(&snap);
            if was_empty {
                first
            } else {
                None
            }
        };

        if let Some(entry) = load_first {
            self.load_entry(&entry, false, true, None, None, false);
        }
    }

    pub fn play_queue_entry(self: &Arc<Self>, queue_entry_id: &str) {
        let entry = {
            let g = self.inner.lock();
            g.queue
                .iter()
                .find(|e| e.queue_entry_id == queue_entry_id)
                .cloned()
        };
        if let Some(entry) = entry {
            self.load_entry(&entry, true, true, None, None, false);
        }
    }

    pub fn next(self: &Arc<Self>) {
        let next_entry = {
            let g = self.inner.lock();
            let id = Self::get_next_entry_id(&g);
            id.and_then(|nid| g.queue.iter().find(|e| e.queue_entry_id == nid).cloned())
        };
        if let Some(entry) = next_entry {
            self.load_entry(&entry, true, true, None, None, false);
        }
    }

    pub fn previous(self: &Arc<Self>) {
        let (target, record_history, restart_only) = {
            let mut g = self.inner.lock();
            let Some(cur_id) = g.current_entry_id.clone() else {
                return;
            };
            if g.playback_order == "shuffle" {
                while g.playback_history.last().map(|s| s.as_str()) == Some(cur_id.as_str()) {
                    g.playback_history.pop();
                }
                if let Some(prev_id) = g.playback_history.last().cloned() {
                    if let Some(entry) = g.queue.iter().find(|e| e.queue_entry_id == prev_id).cloned()
                    {
                        (Some(entry), false, false)
                    } else {
                        (None, false, true)
                    }
                } else if g.repeat_mode == "all" {
                    let order = Self::ordered_entry_ids(&g);
                    let wrapped = order
                        .last()
                        .and_then(|id| g.queue.iter().find(|e| e.queue_entry_id == *id).cloned());
                    (wrapped, true, false)
                } else {
                    (None, false, true)
                }
            } else {
                let pos = g
                    .queue
                    .iter()
                    .position(|e| e.queue_entry_id == cur_id)
                    .unwrap_or(0);
                if pos > 0 {
                    (Some(g.queue[pos - 1].clone()), true, false)
                } else if g.repeat_mode == "all" && !g.queue.is_empty() {
                    (g.queue.last().cloned(), true, false)
                } else {
                    (None, false, true)
                }
            }
        };

        if let Some(entry) = target {
            self.load_entry(&entry, true, record_history, None, None, false);
        } else if restart_only {
            self.restart_current();
        }
    }

    pub fn remove_queue_entry(self: &Arc<Self>, queue_entry_id: &str) {
        let next_action = {
            let mut g = self.inner.lock();
            let removing_current = g.current_entry_id.as_deref() == Some(queue_entry_id);
            let was_active = g.state.is_active();
            let order = Self::ordered_entry_ids(&g);
            let removed_idx = order.iter().position(|id| id == queue_entry_id);
            let replacement_id = removed_idx.and_then(|idx| {
                order
                    .get(idx + 1)
                    .or_else(|| idx.checked_sub(1).and_then(|p| order.get(p)))
                    .cloned()
            });

            g.queue.retain(|e| e.queue_entry_id != queue_entry_id);
            g.shuffle_order.retain(|id| id != queue_entry_id);
            g.playback_history.retain(|id| id != queue_entry_id);
            g.auto_recovery_attempted.remove(queue_entry_id);

            if !removing_current {
                self.persist_queue_snapshot(&g);
                let snap = Self::build_snapshot(&g);
                drop(g);
                self.emit_snapshot(&snap);
                return;
            }

            let replacement = replacement_id
                .and_then(|rid| g.queue.iter().find(|e| e.queue_entry_id == rid).cloned());
            (replacement, was_active)
        };

        match next_action {
            (Some(entry), was_active) => {
                self.load_entry(&entry, was_active, true, None, None, false);
            }
            (None, _) => self.clear_queue(),
        }
    }

    pub fn move_queue_entry(&self, queue_entry_id: &str, target_index: usize) {
        let mut g = self.inner.lock();
        if g.queue.len() < 2 {
            return;
        }
        let Some(src) = g
            .queue
            .iter()
            .position(|e| e.queue_entry_id == queue_entry_id)
        else {
            return;
        };
        let dst = target_index.min(g.queue.len() - 1);
        if src == dst {
            return;
        }
        let entry = g.queue.remove(src);
        g.queue.insert(dst, entry);
        self.persist_queue_snapshot(&g);
        let snap = Self::build_snapshot(&g);
        drop(g);
        self.emit_snapshot(&snap);
    }

    pub fn clear_queue(&self) {
        let mut g = self.inner.lock();
        Self::stop_active_locked(
            &mut g,
            &self.diagnostics,
            self.network_policy.get_proxy_mode(),
        );
        g.queue.clear();
        g.current_entry_id = None;
        g.shuffle_order.clear();
        g.playback_history.clear();
        g.auto_recovery_attempted.clear();
        g.state = AudioEngineState::Idle;
        g.current_time = 0.0;
        g.duration = 0.0;
        g.timeline_offset = 0.0;
        g.error_message.clear();
        g.scrobble_error.clear();
        let snap = Self::build_snapshot(&g);
        drop(g);
        self.emit_snapshot(&snap);
    }

    pub fn toggle(self: &Arc<Self>) {
        let action = {
            let g = self.inner.lock();
            let Some(ref cur_id) = g.current_entry_id else {
                return;
            };
            if g.state.is_active() {
                if let Some(ref ctrl) = g.active_control {
                    ctrl.paused.store(true, Ordering::SeqCst);
                }
                None
            } else if let Some(ref ctrl) = g.active_control {
                if g.state == AudioEngineState::Paused {
                    ctrl.paused.store(false, Ordering::SeqCst);
                    None
                } else {
                    g.queue
                        .iter()
                        .find(|e| e.queue_entry_id == *cur_id)
                        .cloned()
                }
            } else {
                g.queue
                    .iter()
                    .find(|e| e.queue_entry_id == *cur_id)
                    .cloned()
            }
        };
        if let Some(entry) = action {
            self.load_entry(&entry, true, false, None, None, false);
        }
    }

    pub fn pause(&self) {
        let mut g = self.inner.lock();
        if let Some(ref ctrl) = g.active_control {
            ctrl.paused.store(true, Ordering::SeqCst);
        }
        if g.state.is_active() {
            g.state = AudioEngineState::Paused;
            let snap = Self::build_snapshot(&g);
            drop(g);
            self.emit_snapshot(&snap);
        }
    }

    pub fn play(self: &Arc<Self>) {
        let is_active = self.inner.lock().state.is_active();
        if !is_active {
            self.toggle();
        }
    }

    pub fn seek(self: &Arc<Self>, seconds: f64) {
        if !seconds.is_finite() {
            return;
        }
        let transcode_reload = {
            let mut g = self.inner.lock();
            let Some(ref cur_id) = g.current_entry_id else {
                return;
            };
            let Some(entry) = g.queue.iter().find(|e| e.queue_entry_id == *cur_id).cloned() else {
                return;
            };
            let clamped = seconds.clamp(0.0, g.duration.max(entry.track.duration));
            match entry.track.playback.seek_mode {
                PlaybackSeekMode::Unavailable => return,
                PlaybackSeekMode::Native => {
                    if let Some(ref ctrl) = g.active_control {
                        ctrl.request_seek(clamped);
                        g.current_time = clamped;
                        let snap = Self::build_snapshot(&g);
                        drop(g);
                        self.emit_snapshot(&snap);
                        return;
                    }
                    Some((entry, clamped, g.state.is_active(), false))
                }
                PlaybackSeekMode::TranscodeOffset => {
                    Some((entry, clamped.floor(), g.state.is_active(), true))
                }
            }
        };

        if let Some((entry, offset, was_active, is_transcode_offset)) = transcode_reload {
            if is_transcode_offset {
                self.load_entry(&entry, was_active, false, Some(offset as u32), None, true);
            } else {
                self.load_entry(&entry, was_active, false, None, Some(offset), false);
            }
        }
    }

    pub fn retry(self: &Arc<Self>) {
        self.recover_current_entry();
    }

    pub fn set_volume(&self, volume: f64) {
        if !volume.is_finite() {
            return;
        }
        let clamped = volume.clamp(0.0, 1.0);
        let mut g = self.inner.lock();
        g.volume = clamped;
        if let Some(ref ctrl) = g.active_control {
            ctrl.set_volume(clamped as f32);
        }
        let snap = Self::build_snapshot(&g);
        drop(g);
        self.emit_snapshot(&snap);
    }

    pub fn toggle_playback_order(&self) {
        let mut g = self.inner.lock();
        if g.playback_order == "sequential" {
            g.playback_order = "shuffle".to_string();
            let mut ids: Vec<String> = g.queue.iter().map(|e| e.queue_entry_id.clone()).collect();
            ids.shuffle(&mut rand::thread_rng());
            g.shuffle_order = ids;
        } else {
            g.playback_order = "sequential".to_string();
            g.shuffle_order.clear();
        }
        g.playback_history = g.current_entry_id.clone().into_iter().collect();
        self.persist_queue_snapshot(&g);
        let snap = Self::build_snapshot(&g);
        drop(g);
        self.emit_snapshot(&snap);
    }

    pub fn cycle_repeat_mode(&self) {
        let mut g = self.inner.lock();
        g.repeat_mode = match g.repeat_mode.as_str() {
            "off" => "all".to_string(),
            "all" => "one".to_string(),
            _ => "off".to_string(),
        };
        self.persist_queue_snapshot(&g);
        let snap = Self::build_snapshot(&g);
        drop(g);
        self.emit_snapshot(&snap);
    }

    pub fn refresh_queue_tracks(self: &Arc<Self>, fresh_tracks: Vec<TrackSummary>) -> bool {
        let reload_current = {
            let mut g = self.inner.lock();
            if fresh_tracks.len() != g.queue.len()
                || fresh_tracks
                    .iter()
                    .enumerate()
                    .any(|(i, f)| g.queue[i].track_id != f.id)
            {
                return false;
            }
            let current_id = g.current_entry_id.clone();
            let current_idx = current_id
                .as_deref()
                .and_then(|id| g.queue.iter().position(|e| e.queue_entry_id == id));

            for (idx, fresh) in fresh_tracks.iter().enumerate() {
                if Some(idx) != current_idx {
                    g.queue[idx].track.stream_url = fresh.stream_url.clone();
                    g.queue[idx].track.fallback_stream_url = fresh.fallback_stream_url.clone();
                    g.queue[idx].track.playback = fresh.playback.clone();
                }
            }

            let Some(cidx) = current_idx else {
                let snap = Self::build_snapshot(&g);
                drop(g);
                self.emit_snapshot(&snap);
                return true;
            };

            let fresh_cur = &fresh_tracks[cidx];
            let resume_at = g.current_time.clamp(0.0, fresh_cur.duration).floor();
            let should_resume = g.state.is_active();
            if resume_at > 0.0 && fresh_cur.playback.seek_mode == PlaybackSeekMode::Unavailable {
                let snap = Self::build_snapshot(&g);
                drop(g);
                self.emit_snapshot(&snap);
                return true;
            }
            g.queue[cidx].track.stream_url = fresh_cur.stream_url.clone();
            g.queue[cidx].track.fallback_stream_url = fresh_cur.fallback_stream_url.clone();
            g.queue[cidx].track.playback = fresh_cur.playback.clone();
            Some((g.queue[cidx].clone(), resume_at, should_resume))
        };

        if let Some((entry, resume_at, should_resume)) = reload_current {
            if entry.track.playback.seek_mode == PlaybackSeekMode::TranscodeOffset && resume_at > 0.0
            {
                self.load_entry(
                    &entry,
                    should_resume,
                    false,
                    Some(resume_at as u32),
                    None,
                    true,
                );
            } else {
                self.load_entry(
                    &entry,
                    should_resume,
                    false,
                    None,
                    (resume_at > 0.0).then_some(resume_at),
                    false,
                );
            }
        }
        true
    }

    fn restart_current(self: &Arc<Self>) {
        let entry = {
            let g = self.inner.lock();
            g.current_entry_id
                .as_deref()
                .and_then(|id| g.queue.iter().find(|e| e.queue_entry_id == id).cloned())
        };
        if let Some(e) = entry {
            if e.track.playback.seek_mode == PlaybackSeekMode::Native {
                self.seek(0.0);
            } else {
                let active = self.inner.lock().state.is_active();
                self.load_entry(&e, active, false, None, None, false);
            }
        }
    }

    fn recover_current_entry(self: &Arc<Self>) {
        let (entry, resume_at) = {
            let g = self.inner.lock();
            let Some(entry) = g
                .current_entry_id
                .as_deref()
                .and_then(|id| g.queue.iter().find(|e| e.queue_entry_id == id).cloned())
            else {
                return;
            };
            let pos = g.current_time.clamp(0.0, entry.track.duration);
            (entry, pos)
        };

        if entry.track.playback.seek_mode == PlaybackSeekMode::TranscodeOffset && resume_at > 0.0 {
            self.load_entry(&entry, true, false, Some(resume_at as u32), None, true);
        } else {
            self.load_entry(
                &entry,
                true,
                false,
                None,
                (resume_at > 0.0).then_some(resume_at),
                false,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn load_entry(
        self: &Arc<Self>,
        entry: &QueueEntry,
        autoplay: bool,
        record_history: bool,
        transcode_offset: Option<u32>,
        native_initial_seek: Option<f64>,
        force_transcode: bool,
    ) {
        if !autoplay {
            let mut g = self.inner.lock();
            Self::stop_active_locked(
                &mut g,
                &self.diagnostics,
                self.network_policy.get_proxy_mode(),
            );
            g.generation_id += 1;
            g.current_entry_id = Some(entry.queue_entry_id.clone());
            if record_history
                && g.playback_history.last().map(|s| s.as_str()) != Some(&entry.queue_entry_id)
            {
                g.playback_history.push(entry.queue_entry_id.clone());
            }
            g.timeline_offset = transcode_offset.unwrap_or(0) as f64;
            g.current_time = native_initial_seek
                .unwrap_or(g.timeline_offset)
                .clamp(0.0, entry.track.duration.max(0.0));
            g.duration = entry.track.duration;
            g.error_message.clear();
            g.scrobble_error.clear();
            g.state = AudioEngineState::Paused;
            g.active_control = None;
            self.persist_queue_snapshot(&g);
            let snap = Self::build_snapshot(&g);
            drop(g);
            self.emit_snapshot(&snap);
            return;
        }

        let rt_handle = match self.rt_handle.clone().or_else(|| Handle::try_current().ok()) {
            Some(h) => h,
            None => {
                let mut g = self.inner.lock();
                g.state = AudioEngineState::Error;
                g.error_message = "音频后台运行时未初始化。".to_string();
                let snap = Self::build_snapshot(&g);
                drop(g);
                self.emit_snapshot(&snap);
                return;
            }
        };

        let Some(connected) = self.connection.get_session(&entry.scope.session_id) else {
            let mut g = self.inner.lock();
            g.state = AudioEngineState::Error;
            g.error_message = "连接会话已失效，请重新连接服务器。".to_string();
            let snap = Self::build_snapshot(&g);
            drop(g);
            self.emit_snapshot(&snap);
            return;
        };

        let use_transcode =
            force_transcode || entry.track.playback.stream_mode == PlaybackStreamMode::Transcode;
        let settings = self.network_policy.get_settings();
        let mut params = vec![("id", entry.track_id.clone())];
        if use_transcode {
            params.push(("format", "mp3".to_string()));
            params.push(("maxBitRate", settings.playback.max_bit_rate.to_string()));
            params.push(("estimateContentLength", "true".to_string()));
            if let Some(offset) = transcode_offset {
                params.push(("timeOffset", offset.to_string()));
            }
        } else {
            params.push(("format", "raw".to_string()));
        }

        let Ok(upstream_url) = build_endpoint_url(
            &connected.credential.server_url,
            "stream",
            &connected.credential.username,
            &connected.credential.password,
            &params,
        ) else {
            return;
        };

        let (gen_id, control) = {
            let mut g = self.inner.lock();
            Self::stop_active_locked(
                &mut g,
                &self.diagnostics,
                self.network_policy.get_proxy_mode(),
            );
            g.generation_id += 1;
            let gen_id = g.generation_id;
            g.current_entry_id = Some(entry.queue_entry_id.clone());
            if record_history
                && g.playback_history.last().map(|s| s.as_str()) != Some(&entry.queue_entry_id)
            {
                g.playback_history.push(entry.queue_entry_id.clone());
            }
            g.timeline_offset = transcode_offset.unwrap_or(0) as f64;
            g.current_time = native_initial_seek
                .unwrap_or(g.timeline_offset)
                .clamp(0.0, entry.track.duration.max(0.0));
            g.duration = entry.track.duration;
            g.error_message.clear();
            g.scrobble_error.clear();
            g.state = if autoplay {
                AudioEngineState::Loading
            } else {
                AudioEngineState::Paused
            };
            g.active_fallback_url = if !use_transcode {
                entry.track.fallback_stream_url.clone()
            } else {
                None
            };

            let ctrl = PlaybackControl::new(!autoplay, g.volume as f32);
            g.active_control = Some(ctrl.clone());
            self.persist_queue_snapshot(&g);
            let snap = Self::build_snapshot(&g);
            drop(g);
            self.emit_snapshot(&snap);
            (gen_id, ctrl)
        };

        let engine_weak = Arc::downgrade(self);
        let rt_for_cb = rt_handle.clone();
        let on_event: Arc<dyn Fn(DecodeEvent) + Send + Sync> = Arc::new(move |ev| {
            if let Some(engine) = engine_weak.upgrade() {
                engine.handle_decode_event(ev, &rt_for_cb);
            }
        });

        // If autoplay is false (e.g., restored paused queue), don't open HTTP stream until user presses play!
        if !autoplay {
            // Clear active_control so next play() spawns the decode stream cleanly
            let mut g = self.inner.lock();
            if g.generation_id == gen_id {
                g.active_control = None;
            }
            return;
        }

        spawn_decode_thread(DecodeJobConfig {
            generation_id: gen_id,
            client: self.network_policy.audio_http_client(),
            url: upstream_url,
            content_type_hint: entry.track.content_type.clone(),
            is_transcode: use_transcode,
            initial_seek_secs: native_initial_seek,
            rt: rt_handle,
            diagnostics: self.diagnostics.clone(),
            proxy_mode: self.network_policy.get_proxy_mode(),
            control,
            on_event,
        });
    }

    fn handle_decode_event(self: &Arc<Self>, event: DecodeEvent, rt: &Handle) {
        let mut trigger_natural_ended = false;
        let mut trigger_fallback: Option<QueueEntry> = None;
        let mut trigger_auto_recovery = false;
        let mut scrobble_task: Option<(String, String, bool, u64)> = None;

        let snapshot_to_emit = {
            let mut g = self.inner.lock();
            let ev_gen = match &event {
                DecodeEvent::Ready { generation_id, .. }
                | DecodeEvent::Playing { generation_id }
                | DecodeEvent::Paused { generation_id }
                | DecodeEvent::Buffering { generation_id, .. }
                | DecodeEvent::Progress { generation_id, .. }
                | DecodeEvent::Ended { generation_id }
                | DecodeEvent::Error { generation_id, .. } => *generation_id,
            };
            if ev_gen != g.generation_id {
                return;
            }

            let cur_entry = g
                .current_entry_id
                .as_deref()
                .and_then(|id| g.queue.iter().find(|e| e.queue_entry_id == id).cloned());
            let was_active = g.state.is_active();

            match event {
                DecodeEvent::Ready { duration_secs, .. } => {
                    if let Some(d) = duration_secs {
                        if d.is_finite() && d > 0.0 && g.duration <= 0.0 {
                            g.duration = d;
                        }
                    }
                }
                DecodeEvent::Playing { .. } => {
                    Self::finish_buffer_locked(
                        &mut g,
                        &self.diagnostics,
                        self.network_policy.get_proxy_mode(),
                    );
                    g.state = AudioEngineState::Playing;
                    g.error_message.clear();
                }
                DecodeEvent::Paused { .. } => {
                    Self::finish_buffer_locked(
                        &mut g,
                        &self.diagnostics,
                        self.network_policy.get_proxy_mode(),
                    );
                    g.state = AudioEngineState::Paused;
                }
                DecodeEvent::Buffering { active, .. } => {
                    if active {
                        g.state = AudioEngineState::Buffering;
                        if g.buffer.started_at.is_none() {
                            g.buffer.active_entry_id = g.current_entry_id.clone();
                            g.buffer.started_at = Some(Instant::now());
                            self.diagnostics.record(DiagnosticRecordInput {
                                stage: "playback-buffer".to_string(),
                                proxy_mode: self.network_policy.get_proxy_mode(),
                                operation: None,
                                request_context: None,
                                attempt: None,
                                event: Some("buffer-start".to_string()),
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
                    } else {
                        Self::finish_buffer_locked(
                            &mut g,
                            &self.diagnostics,
                            self.network_policy.get_proxy_mode(),
                        );
                        if g.state == AudioEngineState::Buffering {
                            g.state = AudioEngineState::Playing;
                        }
                    }
                }
                DecodeEvent::Progress { segment_secs, .. } => {
                    g.current_time = (g.timeline_offset + segment_secs)
                        .clamp(0.0, g.duration.max(g.timeline_offset + segment_secs));
                }
                DecodeEvent::Ended { .. } => {
                    Self::finish_buffer_locked(
                        &mut g,
                        &self.diagnostics,
                        self.network_policy.get_proxy_mode(),
                    );
                    g.state = AudioEngineState::Ended;
                    trigger_natural_ended = true;
                }
                DecodeEvent::Error {
                    reason,
                    message,
                    can_fallback,
                    ..
                } => {
                    Self::finish_buffer_locked(
                        &mut g,
                        &self.diagnostics,
                        self.network_policy.get_proxy_mode(),
                    );
                    if can_fallback && g.active_fallback_url.take().is_some() {
                        if let Some(entry) = cur_entry.clone() {
                            trigger_fallback = Some(entry);
                        }
                    }
                    if trigger_fallback.is_none() {
                        g.state = AudioEngineState::Error;
                        g.error_message = message;
                        if was_active
                            && matches!(reason, "stream" | "buffer-timeout")
                            && cur_entry
                                .as_ref()
                                .map(|e| e.track.playback.seek_mode != PlaybackSeekMode::Unavailable)
                                .unwrap_or(false)
                        {
                            if let Some(ref eid) = g.current_entry_id.clone() {
                                if g.auto_recovery_attempted.insert(eid.clone()) {
                                    trigger_auto_recovery = true;
                                }
                            }
                        }
                    }
                }
            }

            // Built-in backend Scrobble observation (runs even if WebView is destroyed!)
            if let Some(ref entry) = cur_entry {
                scrobble_task = Self::observe_scrobble(&mut g, entry);
            }

            Self::build_snapshot(&g)
        };

        if let Some((session_id, track_id, submission, played_at_ms)) = scrobble_task {
            self.spawn_scrobble(rt, session_id, track_id, submission, played_at_ms);
        }

        if let Some(entry) = trigger_fallback {
            self.diagnostics.record_audio_fallback();
            self.diagnostics.record(DiagnosticRecordInput {
                stage: "audio-decode".to_string(),
                proxy_mode: self.network_policy.get_proxy_mode(),
                operation: Some("playback-policy".to_string()),
                request_context: None,
                attempt: None,
                event: Some("transcode-fallback".to_string()),
                status: None,
                content_type: entry.track.content_type.clone(),
                response_headers_ms: None,
                response_bytes: None,
                queue_ms: None,
                upstream_ms: None,
                error_category: "none".to_string(),
                error_name: None,
                error_detail: None,
                duration_ms: 0,
            });
            self.load_entry(&entry, true, false, None, None, true);
            return;
        }

        self.emit_snapshot(&snapshot_to_emit);

        if trigger_auto_recovery {
            self.diagnostics.record_audio_auto_recovery();
            self.diagnostics.record(DiagnosticRecordInput {
                stage: "audio-decode".to_string(),
                proxy_mode: self.network_policy.get_proxy_mode(),
                operation: Some("playback-policy".to_string()),
                request_context: None,
                attempt: None,
                event: Some("auto-recovery".to_string()),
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
            let engine_clone = Arc::clone(self);
            rt.spawn(async move {
                engine_clone.recover_current_entry();
            });
            return;
        }

        if trigger_natural_ended {
            let engine_clone = Arc::clone(self);
            rt.spawn(async move {
                let repeat_one = engine_clone.inner.lock().repeat_mode == "one";
                if repeat_one {
                    engine_clone.restart_current();
                    engine_clone.play();
                } else {
                    engine_clone.next();
                }
            });
        }
    }

    fn observe_scrobble(
        g: &mut EngineInner,
        entry: &QueueEntry,
    ) -> Option<(String, String, bool, u64)> {
        if g.scrobble.active_entry_id.as_deref() != Some(entry.queue_entry_id.as_str()) {
            g.scrobble = ScrobbleTracker {
                active_entry_id: Some(entry.queue_entry_id.clone()),
                previous_state: Some(g.state),
                previous_time: g.current_time,
                listened_seconds: 0.0,
                played_at_ms: 0,
                now_playing_sent: false,
                submission_sent: false,
            };
        } else if g.scrobble.previous_state == Some(AudioEngineState::Playing) {
            let delta = g.current_time - g.scrobble.previous_time;
            if delta > 0.0 && delta <= MAX_CONTINUOUS_PROGRESS_SECS {
                g.scrobble.listened_seconds += delta;
            }
        }

        let mut action = None;
        if g.state == AudioEngineState::Playing && !g.scrobble.now_playing_sent {
            g.scrobble.now_playing_sent = true;
            g.scrobble.played_at_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            action = Some((
                entry.scope.session_id.clone(),
                entry.track_id.clone(),
                false,
                g.scrobble.played_at_ms,
            ));
        }

        let threshold = if g.duration > 0.0 {
            (g.duration * 0.5).min(MAX_SUBMISSION_SECS)
        } else {
            MAX_SUBMISSION_SECS
        };

        if g.scrobble.now_playing_sent
            && !g.scrobble.submission_sent
            && (g.scrobble.listened_seconds >= threshold || g.state == AudioEngineState::Ended)
        {
            g.scrobble.submission_sent = true;
            action = Some((
                entry.scope.session_id.clone(),
                entry.track_id.clone(),
                true,
                g.scrobble.played_at_ms,
            ));
        }

        g.scrobble.previous_state = Some(g.state);
        g.scrobble.previous_time = g.current_time;
        action
    }

    fn spawn_scrobble(
        self: &Arc<Self>,
        rt: &Handle,
        session_id: String,
        track_id: String,
        submission: bool,
        played_at_ms: u64,
    ) {
        let Some(connected) = self.connection.get_session(&session_id) else {
            return;
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        let diagnostics = self.diagnostics.clone();
        let engine_weak = Arc::downgrade(self);
        rt.spawn(async move {
            let res = OpenSubsonicClient::scrobble(
                &client,
                &diagnostics,
                proxy_mode,
                &connected.credential.server_url,
                &connected.credential.username,
                &connected.credential.password,
                &track_id,
                submission,
                played_at_ms,
            )
            .await;
            if let Some(engine) = engine_weak.upgrade() {
                let snap = {
                    let mut g = engine.inner.lock();
                    g.scrobble_error = match res {
                        Ok(()) => String::new(),
                        Err(_) => "播放记录暂时未同步；音乐播放不受影响。".to_string(),
                    };
                    Self::build_snapshot(&g)
                };
                engine.emit_snapshot(&snap);
            }
        });
    }

    fn stop_active_locked(
        g: &mut EngineInner,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: crate::models::ProxyMode,
    ) {
        if let Some(ctrl) = g.active_control.take() {
            ctrl.cancel.cancel();
        }
        Self::finish_buffer_locked(g, diagnostics, proxy_mode);
    }

    fn finish_buffer_locked(
        g: &mut EngineInner,
        diagnostics: &NetworkDiagnosticRecorder,
        proxy_mode: crate::models::ProxyMode,
    ) {
        if let Some(started) = g.buffer.started_at.take() {
            g.buffer.active_entry_id = None;
            let duration_ms = (started.elapsed().as_millis() as u64).min(3_600_000);
            diagnostics.record(DiagnosticRecordInput {
                stage: "playback-buffer".to_string(),
                proxy_mode,
                operation: None,
                request_context: None,
                attempt: None,
                event: Some("buffer-end".to_string()),
                status: None,
                content_type: None,
                response_headers_ms: None,
                response_bytes: None,
                queue_ms: None,
                upstream_ms: None,
                error_category: "none".to_string(),
                error_name: None,
                error_detail: None,
                duration_ms,
            });
        }
    }

    pub fn invalidate_session(&self, _session_id: &str) {
        // Keep queue intact only if session differs, otherwise stop cleanly
        self.clear_queue();
        let _ = &self.media_handles;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::{CredentialStore, MemorySecretBackend};
    use crate::models::{PlaybackSeekMode, PlaybackStreamMode, TrackPlaybackInfo};
    use tempfile::tempdir;

    fn sample_track(id: &str) -> TrackSummary {
        TrackSummary {
            id: id.to_string(),
            title: format!("Track {id}"),
            artist: "Artist".to_string(),
            album: "Album".to_string(),
            duration: 180.0,
            track: Some(1),
            disc: Some(1),
            content_type: Some("audio/flac".to_string()),
            cover_url: None,
            stream_url: "sonavi-media://media/abc".to_string(),
            fallback_stream_url: None,
            playback: TrackPlaybackInfo {
                stream_mode: PlaybackStreamMode::Original,
                seek_mode: PlaybackSeekMode::Native,
                reason: "original".to_string(),
            },
            starred: false,
        }
    }

    #[tokio::test]
    async fn manages_queue_order_duplicates_and_removal() {
        let dir = tempdir().unwrap();
        let creds = Arc::new(CredentialStore::with_backend(
            dir.path().to_path_buf(),
            Box::new(MemorySecretBackend::default()),
        ));
        let diag = Arc::new(NetworkDiagnosticRecorder::new());
        let policy = Arc::new(NetworkPolicyService::new(dir.path().to_path_buf()).unwrap());
        let conn = Arc::new(ConnectionService::new(creds, policy.clone(), diag.clone()));
        let handles = Arc::new(MediaHandleRegistry::new());
        let desktop = Arc::new(DesktopStateService::new(dir.path().to_path_buf()));
        let engine = NativeAudioEngine::new(
            conn,
            handles,
            policy,
            diag,
            desktop,
            Some(tokio::runtime::Handle::current()),
        );

        let scope = PlaybackScope {
            session_id: Uuid::new_v4().to_string(),
            server_id: "https://example.com".to_string(),
            account_id: "acc".to_string(),
        };

        // Allow duplicate track IDs with distinct queueEntryId
        engine.replace_queue(
            vec![sample_track("t1"), sample_track("t2"), sample_track("t1")],
            0,
            scope,
            false,
        );
        let snap = engine.snapshot();
        assert_eq!(snap.queue.len(), 3);
        assert_ne!(snap.queue[0].queue_entry_id, snap.queue[2].queue_entry_id);

        let first_id = snap.queue[0].queue_entry_id.clone();
        engine.move_queue_entry(&first_id, 2);
        let moved = engine.snapshot();
        assert_eq!(moved.queue[2].queue_entry_id, first_id);

        engine.remove_queue_entry(&first_id);
        let after_remove = engine.snapshot();
        assert_eq!(after_remove.queue.len(), 2);

        engine.cycle_repeat_mode();
        assert_eq!(engine.snapshot().repeat_mode, "all");
        engine.cycle_repeat_mode();
        assert_eq!(engine.snapshot().repeat_mode, "one");
    }

    #[tokio::test]
    async fn replace_queue_autoplay_from_non_tokio_thread_transitions_state() {
        let dir = tempdir().unwrap();
        let creds = Arc::new(CredentialStore::with_backend(
            dir.path().to_path_buf(),
            Box::new(MemorySecretBackend::default()),
        ));
        let diag = Arc::new(NetworkDiagnosticRecorder::new());
        let policy = Arc::new(NetworkPolicyService::new(dir.path().to_path_buf()).unwrap());
        let conn = Arc::new(ConnectionService::new(creds, policy.clone(), diag.clone()));
        let handles = Arc::new(MediaHandleRegistry::new());
        let desktop = Arc::new(DesktopStateService::new(dir.path().to_path_buf()));
        let engine = NativeAudioEngine::new(
            conn,
            handles,
            policy,
            diag,
            desktop,
            Some(tokio::runtime::Handle::current()),
        );

        let scope = PlaybackScope {
            session_id: Uuid::new_v4().to_string(),
            server_id: "https://example.com".to_string(),
            account_id: "acc".to_string(),
        };

        // Call from a plain OS thread (just like sync Tauri commands & Tray/MediaKey callbacks)
        let engine_clone = engine.clone();
        std::thread::spawn(move || {
            engine_clone.replace_queue(vec![sample_track("t1")], 0, scope, true);
        })
        .join()
        .unwrap();

        let snap = engine.snapshot();
        // Should NOT silently stay Idle — must have updated queue & attempted load (Error here because session is unconnected)
        assert_eq!(snap.queue.len(), 1);
        assert_ne!(snap.state, AudioEngineState::Idle);
    }
}
