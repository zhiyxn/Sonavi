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
use crate::media_handles::{MediaHandle, MediaHandleRegistry};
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
    last_observed: Option<Instant>,
    listened_seconds: f64,
    played_at_ms: u64,
    now_playing_sent: bool,
    submission_sent: bool,
    seeked: bool,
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
    cover_lookup_attempted: HashSet<String>,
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
            cover_lookup_attempted: HashSet::new(),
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
            can_go_next: Self::get_next_entry_id(g).is_some(),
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
                cover_art_id: e.cover_art_id.clone(),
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

    fn queue_entry(&self, mut track: TrackSummary, scope: &PlaybackScope) -> QueueEntry {
        let mut cover_art_id = track
            .cover_url
            .as_deref()
            .and_then(|url| self.media_handles.resolve(url))
            .and_then(|handle| match handle {
                MediaHandle::Cover {
                    session_id,
                    resource_id,
                } if session_id == scope.session_id && !resource_id.trim().is_empty() => {
                    Some(resource_id)
                }
                _ => None,
            });
        // If the UI clicked a track cached prior to a sleep/lock handle rotation on the same
        // active session, re-mint a fresh current-epoch cover URL so PlayerBar doesn't 404.
        if cover_art_id.is_none() && self.connection.get_session(&scope.session_id).is_some() {
            if let Some(renewed_id) = track.cover_url.as_deref().and_then(|url| {
                self.media_handles
                    .resolve_cover_for_renewal(url, &scope.session_id)
            }) {
                track.cover_url = Some(self.media_handles.create(MediaHandle::Cover {
                    session_id: scope.session_id.clone(),
                    resource_id: renewed_id.clone(),
                }));
                cover_art_id = Some(renewed_id);
            }
        }
        QueueEntry {
            queue_entry_id: Uuid::new_v4().to_string(),
            track_id: track.id.clone(),
            scope: scope.clone(),
            track,
            cover_art_id,
        }
    }

    fn shuffled_ids(entries: &[QueueEntry], first: Option<&str>) -> Vec<String> {
        let mut ids: Vec<_> = entries.iter().map(|e| e.queue_entry_id.clone()).collect();
        if let Some(idx) = ids.iter().position(|id| Some(id.as_str()) == first) {
            ids.swap(0, idx);
            ids[1..].shuffle(&mut rand::thread_rng());
        } else {
            ids.shuffle(&mut rand::thread_rng());
        }
        ids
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
        // This also runs for every progress snapshot. The queue mutation paths
        // keep shuffle_order in sync, so no copy of the entire order is needed.
        let shuffle = g.playback_order == "shuffle";
        let id_at = |idx: usize| {
            if shuffle {
                g.shuffle_order.get(idx)
            } else {
                g.queue.get(idx).map(|e| &e.queue_entry_id)
            }
        };
        let Some(cur) = g.current_entry_id.as_ref() else {
            return id_at(0).cloned();
        };
        let pos = if shuffle {
            g.shuffle_order.iter().position(|id| id == cur)
        } else {
            g.queue.iter().position(|e| &e.queue_entry_id == cur)
        };
        match pos.and_then(|i| id_at(i + 1)) {
            Some(next) => Some(next.clone()),
            None if g.repeat_mode == "all" => id_at(0).cloned(),
            None => None,
        }
    }

    pub fn replace_queue(
        self: &Arc<Self>,
        tracks: Vec<TrackSummary>,
        start_index: usize,
        scope: PlaybackScope,
        autoplay: bool,
    ) {
        if tracks.is_empty() {
            self.clear_queue();
            return;
        }
        let target_entry = {
            let mut g = self.inner.lock();
            Self::stop_active_locked(
                &mut g,
                &self.diagnostics,
                self.network_policy.get_proxy_mode(),
            );
            g.auto_recovery_attempted.clear();
            g.cover_lookup_attempted.clear();
            g.queue = tracks
                .into_iter()
                .map(|track| self.queue_entry(track, &scope))
                .collect();
            let entry = g.queue[start_index.min(g.queue.len() - 1)].clone();
            g.shuffle_order = if g.playback_order == "shuffle" {
                Self::shuffled_ids(&g.queue, Some(&entry.queue_entry_id))
            } else {
                Vec::new()
            };
            g.playback_history.clear();
            entry
        };

        self.load_entry(&target_entry, autoplay, true, 0.0, None);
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
                .map(|track| self.queue_entry(track, &scope))
                .collect();
            let was_empty = g.current_entry_id.is_none();
            let first = additions.first().cloned();
            if g.playback_order == "shuffle" {
                let head = first
                    .as_ref()
                    .filter(|_| was_empty)
                    .map(|e| e.queue_entry_id.as_str());
                g.shuffle_order.extend(Self::shuffled_ids(&additions, head));
            }
            g.queue.extend(additions);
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
            self.load_entry(&entry, false, true, 0.0, None);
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
            self.load_entry(&entry, true, true, 0.0, None);
        }
    }

    pub fn next(self: &Arc<Self>) {
        let next_entry = {
            let g = self.inner.lock();
            let id = Self::get_next_entry_id(&g);
            id.and_then(|nid| g.queue.iter().find(|e| e.queue_entry_id == nid).cloned())
        };
        if let Some(entry) = next_entry {
            self.load_entry(&entry, true, true, 0.0, None);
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
                    if let Some(entry) = g
                        .queue
                        .iter()
                        .find(|e| e.queue_entry_id == prev_id)
                        .cloned()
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
            self.load_entry(&entry, true, record_history, 0.0, None);
        } else if restart_only {
            self.restart_current();
        }
    }

    pub fn remove_queue_entry(self: &Arc<Self>, queue_entry_id: &str) {
        let next_action = {
            let mut g = self.inner.lock();
            if g.queue.len() == 1 && g.queue[0].queue_entry_id == queue_entry_id {
                self.reset_queue_locked(g, None);
                return;
            }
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
                self.load_entry(&entry, was_active, true, 0.0, None);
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
        self.reset_queue_locked(self.inner.lock(), None);
    }

    fn reset_queue_locked(
        &self,
        mut g: parking_lot::MutexGuard<'_, EngineInner>,
        invalidated_session: Option<&str>,
    ) {
        if let Some(sid) = invalidated_session {
            if !g.queue.iter().any(|entry| entry.scope.session_id == sid) {
                return;
            }
        } else if let Some(session) = self.connection.get_current_session() {
            if self
                .desktop_state
                .clear_queue_for(&session.account_hash())
                .is_err()
            {
                g.error_message = "无法清除保存的队列，请重试。".into();
                let snap = Self::build_snapshot(&g);
                drop(g);
                self.emit_snapshot(&snap);
                return;
            }
        }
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
        g.cover_lookup_attempted.clear();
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
        let (entry, start_at, generation) = {
            let mut g = self.inner.lock();
            let Some(cur_id) = &g.current_entry_id else {
                return;
            };
            if let Some(ctrl) = &g.active_control {
                if g.state.is_active() || g.state == AudioEngineState::Paused {
                    let next_paused = !ctrl.paused.load(Ordering::SeqCst);
                    ctrl.paused.store(next_paused, Ordering::SeqCst);
                    if next_paused {
                        g.state = AudioEngineState::Paused;
                    } else if g.state == AudioEngineState::Paused {
                        g.state = AudioEngineState::Loading;
                    }
                    let snap = Self::build_snapshot(&g);
                    drop(g);
                    self.emit_snapshot(&snap);
                    return;
                }
            }
            let Some(entry) = g.queue.iter().find(|e| e.queue_entry_id == *cur_id) else {
                return;
            };
            let start_at = if g.state == AudioEngineState::Paused {
                g.current_time
            } else {
                0.0
            };
            (entry.clone(), start_at, g.generation_id)
        };
        self.load_entry(&entry, true, false, start_at, Some(generation));
    }

    /// Discard the old network stream (also cancels pending retries), but retain
    /// the paused position and queue even when there is no WebView to rehydrate.
    pub fn suspend_for_system(&self) {
        let mut g = self.inner.lock();
        Self::stop_active_locked(
            &mut g,
            &self.diagnostics,
            self.network_policy.get_proxy_mode(),
        );
        if g.state.is_active() {
            g.state = AudioEngineState::Paused;
        }
        let snap = Self::build_snapshot(&g);
        drop(g);
        self.emit_snapshot(&snap);
    }

    pub fn renew_session_handles(&self, session_id: &str) {
        let mut g = self.inner.lock();
        let bitrate = self.network_policy.get_settings().playback.max_bit_rate;
        self.media_handles.revoke_session(session_id);
        for entry in g
            .queue
            .iter_mut()
            .filter(|entry| entry.scope.session_id == session_id)
        {
            let audio_url = |transcode: bool| {
                self.media_handles.create(MediaHandle::Audio {
                    session_id: session_id.into(),
                    resource_id: entry.track_id.clone(),
                    stream_mode: Some(if transcode { "transcode" } else { "original" }.into()),
                    max_bit_rate: transcode.then_some(bitrate),
                    time_offset: None,
                })
            };
            entry.track.stream_url =
                audio_url(entry.track.playback.stream_mode == PlaybackStreamMode::Transcode);
            if entry.track.fallback_stream_url.is_some() {
                entry.track.fallback_stream_url = Some(audio_url(true));
            }
            entry.track.cover_url = entry.cover_art_id.as_ref().map(|id| {
                self.media_handles.create(MediaHandle::Cover {
                    session_id: session_id.into(),
                    resource_id: id.clone(),
                })
            });
        }
        let snap = Self::build_snapshot(&g);
        drop(g);
        self.emit_snapshot(&snap);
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
        let (entry, target, active, generation) = {
            let mut g = self.inner.lock();
            let Some(entry) = g
                .queue
                .iter()
                .find(|e| Some(&e.queue_entry_id) == g.current_entry_id.as_ref())
                .cloned()
            else {
                return;
            };
            if entry.track.playback.seek_mode == PlaybackSeekMode::Unavailable {
                return;
            }
            let max_duration = g.duration.max(entry.track.duration).max(0.0);
            let target = if max_duration > 0.0 {
                seconds.clamp(0.0, max_duration)
            } else {
                seconds.max(0.0)
            };
            g.scrobble.seeked = true;
            g.scrobble.previous_state = None;
            if entry.track.playback.seek_mode == PlaybackSeekMode::Native {
                if let Some(ctrl) = &g.active_control {
                    ctrl.request_seek(target);
                    g.current_time = target;
                    let snap = Self::build_snapshot(&g);
                    drop(g);
                    self.emit_snapshot(&snap);
                    return;
                }
            }
            (entry, target, g.state.is_active(), g.generation_id)
        };
        self.load_entry(&entry, active, false, target, Some(generation));
    }

    pub fn retry(self: &Arc<Self>) {
        self.recover_current_entry(None);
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
            g.shuffle_order = Self::shuffled_ids(&g.queue, g.current_entry_id.as_deref());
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
            let effective_duration = g.duration.max(fresh_cur.duration).max(0.0);
            let resume_at = if effective_duration > 0.0 {
                g.current_time.clamp(0.0, effective_duration).floor()
            } else {
                g.current_time.max(0.0).floor()
            };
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
            Some((
                g.queue[cidx].clone(),
                resume_at,
                should_resume,
                g.generation_id,
            ))
        };

        if let Some((entry, resume_at, should_resume, generation)) = reload_current {
            self.load_entry(&entry, should_resume, false, resume_at, Some(generation));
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
                self.load_entry(&e, active, false, 0.0, None);
            }
        }
    }

    fn recover_current_entry(self: &Arc<Self>, expected: Option<u64>) {
        let (entry, pos, generation) = {
            let g = self.inner.lock();
            if expected
                .is_some_and(|gen| gen != g.generation_id || g.state != AudioEngineState::Error)
            {
                return;
            }
            let Some(entry) = g
                .queue
                .iter()
                .find(|e| Some(&e.queue_entry_id) == g.current_entry_id.as_ref())
            else {
                return;
            };
            (entry.clone(), g.current_time, g.generation_id)
        };
        self.load_entry(&entry, true, false, pos, Some(generation));
    }

    fn load_entry(
        self: &Arc<Self>,
        entry: &QueueEntry,
        autoplay: bool,
        record_history: bool,
        start_at: f64,
        expected_generation: Option<u64>,
    ) {
        let mut g = self.inner.lock();
        if expected_generation.is_some_and(|gen| gen != g.generation_id)
            || !g
                .queue
                .iter()
                .any(|e| e.queue_entry_id == entry.queue_entry_id)
        {
            return;
        }
        Self::stop_active_locked(
            &mut g,
            &self.diagnostics,
            self.network_policy.get_proxy_mode(),
        );
        let gen_id = g.generation_id;
        let same_entry = g.current_entry_id.as_ref() == Some(&entry.queue_entry_id);
        let effective_duration = if same_entry {
            g.duration.max(entry.track.duration).max(0.0)
        } else {
            entry.track.duration.max(0.0)
        };
        g.current_entry_id = Some(entry.queue_entry_id.clone());
        if record_history && g.playback_history.last() != Some(&entry.queue_entry_id) {
            g.playback_history.push(entry.queue_entry_id.clone());
        }
        let start_at = if effective_duration > 0.0 {
            start_at.clamp(0.0, effective_duration)
        } else {
            start_at.max(0.0)
        };
        let (native_initial_seek, transcode_offset) = match entry.track.playback.seek_mode {
            PlaybackSeekMode::Native => ((start_at > 0.0).then_some(start_at), None),
            PlaybackSeekMode::TranscodeOffset => {
                (None, (start_at >= 1.0).then_some(start_at as u32))
            }
            PlaybackSeekMode::Unavailable => (None, None),
        };
        g.timeline_offset = transcode_offset.unwrap_or_default() as f64;
        g.current_time = native_initial_seek.unwrap_or(g.timeline_offset);
        g.duration = effective_duration;
        g.error_message.clear();
        g.scrobble_error.clear();
        if g.scrobble.active_entry_id.as_ref() != Some(&entry.queue_entry_id) {
            g.scrobble = ScrobbleTracker {
                active_entry_id: Some(entry.queue_entry_id.clone()),
                seeked: start_at > 0.0,
                ..Default::default()
            };
        }
        g.scrobble.previous_state = None;
        let should_backfill_cover = entry.cover_art_id.is_none()
            && entry.track.cover_url.is_none()
            && g.cover_lookup_attempted.insert(entry.track_id.clone());
        self.persist_queue_snapshot(&g);

        let rt_handle = self
            .rt_handle
            .clone()
            .or_else(|| Handle::try_current().ok());
        let connected = self.connection.get_session(&entry.scope.session_id);

        if should_backfill_cover {
            if let Some(ref rt) = rt_handle {
                if connected.is_some() {
                    self.spawn_cover_backfill(
                        rt,
                        entry.scope.session_id.clone(),
                        entry.track_id.clone(),
                    );
                }
            }
        }

        // A restored or paused entry must not open a stream until resumed.
        if !autoplay {
            g.state = AudioEngineState::Paused;
            let snap = Self::build_snapshot(&g);
            drop(g);
            self.emit_snapshot(&snap);
            return;
        }
        let (Some(rt_handle), Some(connected)) = (rt_handle, connected) else {
            g.state = AudioEngineState::Error;
            g.error_message = "音频运行时或会话不可用，请重新连接服务器。".into();
            let snap = Self::build_snapshot(&g);
            drop(g);
            self.emit_snapshot(&snap);
            return;
        };
        let use_transcode = entry.track.playback.stream_mode == PlaybackStreamMode::Transcode;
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
            g.state = AudioEngineState::Error;
            g.error_message = "无法创建音频请求，请重新连接服务器。".into();
            let snap = Self::build_snapshot(&g);
            drop(g);
            self.emit_snapshot(&snap);
            return;
        };

        g.state = AudioEngineState::Loading;
        g.active_fallback_url = if !use_transcode {
            entry.track.fallback_stream_url.clone()
        } else {
            None
        };
        let control = PlaybackControl::new(false, g.volume as f32);
        g.active_control = Some(control.clone());
        let snap = Self::build_snapshot(&g);
        drop(g);
        self.emit_snapshot(&snap);

        let engine_weak = Arc::downgrade(self);
        let rt_for_cb = rt_handle.clone();
        let on_event: Arc<dyn Fn(DecodeEvent) + Send + Sync> = Arc::new(move |ev| {
            if let Some(engine) = engine_weak.upgrade() {
                engine.handle_decode_event(ev, &rt_for_cb);
            }
        });

        if control.cancel.is_cancelled() {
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
        let mut next_entry = None;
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
            if ev_gen != g.generation_id || g.current_entry_id.is_none() {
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
                    g.active_control = None;
                    next_entry = if g.repeat_mode == "one" {
                        cur_entry.clone()
                    } else {
                        Self::get_next_entry_id(&g)
                            .and_then(|id| g.queue.iter().find(|e| e.queue_entry_id == id).cloned())
                    };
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
                    g.active_control = None;
                    if can_fallback && reason == "decode" {
                        if let (Some(url), Some(current)) =
                            (g.active_fallback_url.take(), cur_entry.as_ref())
                        {
                            if let Some(entry) = g
                                .queue
                                .iter_mut()
                                .find(|e| e.queue_entry_id == current.queue_entry_id)
                            {
                                let can_seek = self
                                    .connection
                                    .get_session(&entry.scope.session_id)
                                    .is_some_and(|session| {
                                        session.supports_extension("transcodeOffset")
                                    });
                                entry.track.stream_url = url;
                                entry.track.fallback_stream_url = None;
                                entry.track.playback.stream_mode = PlaybackStreamMode::Transcode;
                                entry.track.playback.seek_mode = if can_seek {
                                    PlaybackSeekMode::TranscodeOffset
                                } else {
                                    PlaybackSeekMode::Unavailable
                                };
                                entry.track.playback.reason =
                                    "原始音频解码失败，已切换至 MP3 兼容转码。".into();
                                trigger_fallback = Some(entry.clone());
                            }
                        }
                    }
                    if trigger_fallback.is_none() {
                        g.state = AudioEngineState::Error;
                        g.error_message = message;
                        if reason == "seek" {
                            g.current_time = 0.0;
                            g.timeline_offset = 0.0;
                        }
                        if was_active
                            && matches!(reason, "stream" | "buffer-timeout")
                            && cur_entry
                                .as_ref()
                                .map(|e| {
                                    e.track.playback.seek_mode != PlaybackSeekMode::Unavailable
                                })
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

        if let (Some((session_id, track_id, submission, played_at_ms)), Some(entry_id)) =
            (scrobble_task, snapshot_to_emit.current_entry_id.clone())
        {
            self.spawn_scrobble(rt, session_id, track_id, submission, played_at_ms, entry_id);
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
            self.load_entry(
                &entry,
                snapshot_to_emit.state.is_active(),
                false,
                snapshot_to_emit.current_time,
                Some(snapshot_to_emit.generation_id),
            );
            return;
        }

        let generation = snapshot_to_emit.generation_id;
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
                engine_clone.recover_current_entry(Some(generation));
            });
            return;
        }

        if let Some(entry) = next_entry {
            let engine = Arc::clone(self);
            rt.spawn(async move {
                engine.load_entry(&entry, true, true, 0.0, Some(generation));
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
                seeked: g.current_time > 0.0,
                ..Default::default()
            };
        } else if g.scrobble.previous_state == Some(AudioEngineState::Playing) {
            let delta = g.current_time - g.scrobble.previous_time;
            if delta > 0.0 && delta <= MAX_CONTINUOUS_PROGRESS_SECS {
                g.scrobble.listened_seconds += delta;
            } else if delta > MAX_CONTINUOUS_PROGRESS_SECS
                && g.scrobble
                    .last_observed
                    .is_some_and(|last| delta > last.elapsed().as_secs_f64() + 1.0)
            {
                // A large change without corresponding elapsed time is a jump,
                // even when a decoder omitted a seek notification.
                g.scrobble.seeked = true;
            }
        }
        g.scrobble.last_observed = Some(Instant::now());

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
            && (g.scrobble.listened_seconds >= threshold
                || (g.state == AudioEngineState::Ended && !g.scrobble.seeked))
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

    fn spawn_cover_backfill(
        self: &Arc<Self>,
        rt: &Handle,
        session_id: String,
        track_id: String,
    ) {
        let Some(connected) = self.connection.get_session(&session_id) else {
            return;
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        let diagnostics = self.diagnostics.clone();
        let engine_weak = Arc::downgrade(self);
        rt.spawn(async move {
            let Ok(raw_track) = OpenSubsonicClient::get_song(
                &client,
                &diagnostics,
                proxy_mode,
                &connected.credential.server_url,
                &connected.credential.username,
                &connected.credential.password,
                &track_id,
            )
            .await
            else {
                return;
            };
            let Some(cover_art_id) = raw_track.cover_art_id else {
                return;
            };
            let Some(engine) = engine_weak.upgrade() else {
                return;
            };
            if engine.connection.get_session(&session_id).is_none() {
                return;
            }
            let cover_url = engine.media_handles.create(MediaHandle::Cover {
                session_id: session_id.clone(),
                resource_id: cover_art_id.clone(),
            });
            let snap = {
                let mut g = engine.inner.lock();
                let mut changed = false;
                for entry in g.queue.iter_mut() {
                    if entry.scope.session_id == session_id
                        && entry.track_id == track_id
                        && entry.cover_art_id.is_none()
                    {
                        entry.cover_art_id = Some(cover_art_id.clone());
                        entry.track.cover_url = Some(cover_url.clone());
                        changed = true;
                    }
                }
                if !changed {
                    return;
                }
                engine.persist_queue_snapshot(&g);
                Self::build_snapshot(&g)
            };
            engine.emit_snapshot(&snap);
        });
    }

    fn spawn_scrobble(
        self: &Arc<Self>,
        rt: &Handle,
        session_id: String,
        track_id: String,
        submission: bool,
        played_at_ms: u64,
        entry_id: String,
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
                    if g.current_entry_id.as_ref() != Some(&entry_id) {
                        return;
                    }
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
        g.generation_id += 1;
        g.active_fallback_url = None;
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

    pub fn invalidate_session(&self, session_id: &str) {
        self.reset_queue_locked(self.inner.lock(), Some(session_id));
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

    fn fixture() -> (tempfile::TempDir, Arc<NativeAudioEngine>, PlaybackScope) {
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

        (dir, engine, scope)
    }

    #[tokio::test]
    async fn shuffle_pins_selected_first_and_visits_all_other_entries() {
        let (_dir, engine, scope) = fixture();
        for index in 0..4 {
            let tracks = (0..4).map(|i| sample_track(&i.to_string())).collect();
            engine.restore_queue(tracks, index, scope.clone(), "shuffle".into(), "off".into());
            assert!(engine.snapshot().can_go_next);
            let mut g = engine.inner.lock();
            let mut visited = HashSet::from([g.current_entry_id.clone().unwrap()]);
            while let Some(id) = NativeAudioEngine::get_next_entry_id(&g) {
                assert!(visited.insert(id.clone()));
                g.current_entry_id = Some(id);
            }
            assert_eq!(visited.len(), 4);
            drop(g);
            engine.toggle_playback_order();
            engine.toggle_playback_order();
            assert!(engine.snapshot().can_go_next);
        }
    }

    #[tokio::test]
    async fn clear_rejects_old_decode_and_deferred_commands() {
        let (_dir, engine, scope) = fixture();
        engine.replace_queue(vec![sample_track("a")], 0, scope, false);
        let old = engine.snapshot();
        let generation_id = old.generation_id;
        engine.clear_queue();
        engine.handle_decode_event(DecodeEvent::Playing { generation_id }, &Handle::current());
        engine.load_entry(&old.queue[0], true, true, 0.0, Some(generation_id));
        engine.recover_current_entry(Some(generation_id));
        assert!(engine.snapshot().queue.is_empty());
        assert_eq!(engine.snapshot().state, AudioEngineState::Idle);
        assert!(engine.snapshot().generation_id > generation_id);
    }

    #[tokio::test]
    async fn fallback_updates_mode_and_disables_unsupported_seeks() {
        let (_dir, engine, scope) = fixture();
        let mut track = sample_track("a");
        track.fallback_stream_url = Some("sonavi-media://media/fallback".into());
        engine.replace_queue(vec![track], 0, scope, false);
        let generation_id = engine.snapshot().generation_id;
        let fallback = engine.snapshot().queue[0].track.fallback_stream_url.clone();
        engine.inner.lock().active_fallback_url = fallback;
        engine.handle_decode_event(
            DecodeEvent::Error {
                generation_id,
                reason: "decode",
                message: "test".into(),
                can_fallback: true,
            },
            &Handle::current(),
        );
        let snap = engine.snapshot();
        let track = &snap.queue[0].track;
        assert_eq!(track.playback.stream_mode, PlaybackStreamMode::Transcode);
        assert_eq!(track.playback.seek_mode, PlaybackSeekMode::Unavailable);
        assert!(track.fallback_stream_url.is_none());
        assert!(track.stream_url.ends_with("fallback"));
        engine.seek(90.);
        assert_eq!(engine.snapshot().current_time, 0.);
    }

    #[tokio::test]
    async fn sparse_playback_needs_elapsed_time_to_count_as_natural_end() {
        let (_dir, engine, scope) = fixture();
        engine.replace_queue(vec![sample_track("a")], 0, scope, false);
        let entry = engine.snapshot().queue[0].clone();
        for elapsed in [0, 178] {
            let mut g = EngineInner::default();
            g.duration = 180.;
            g.state = AudioEngineState::Playing;
            NativeAudioEngine::observe_scrobble(&mut g, &entry);
            g.current_time = 1.;
            NativeAudioEngine::observe_scrobble(&mut g, &entry);
            g.scrobble.last_observed =
                Some(Instant::now() - std::time::Duration::from_secs(elapsed));
            g.current_time = 179.;
            assert!(NativeAudioEngine::observe_scrobble(&mut g, &entry).is_none());
            g.state = AudioEngineState::Ended;
            assert_eq!(
                NativeAudioEngine::observe_scrobble(&mut g, &entry).map(|a| a.2),
                (elapsed == 178).then_some(true)
            );
        }
    }

    #[tokio::test]
    async fn seek_to_end_does_not_submit_but_real_progress_does() {
        let (_dir, engine, scope) = fixture();
        engine.replace_queue(vec![sample_track("a")], 0, scope, false);
        let entry = engine.snapshot().queue[0].clone();
        {
            let mut g = engine.inner.lock();
            g.state = AudioEngineState::Playing;
            assert!(
                !NativeAudioEngine::observe_scrobble(&mut g, &entry)
                    .unwrap()
                    .2
            );
            g.current_time = 1.;
            NativeAudioEngine::observe_scrobble(&mut g, &entry);
            g.active_control = Some(PlaybackControl::new(false, 1.));
        }
        engine.seek(179.);
        let mut g = engine.inner.lock();
        NativeAudioEngine::observe_scrobble(&mut g, &entry);
        g.state = AudioEngineState::Ended;
        assert!(NativeAudioEngine::observe_scrobble(&mut g, &entry).is_none());
        assert_eq!(g.scrobble.listened_seconds, 1.);
        g.state = AudioEngineState::Playing;
        for pos in 0..=88 {
            g.current_time = pos as f64;
            assert!(NativeAudioEngine::observe_scrobble(&mut g, &entry).is_none());
        }
        g.current_time = 89.;
        assert!(
            NativeAudioEngine::observe_scrobble(&mut g, &entry)
                .unwrap()
                .2
        );
        assert!(NativeAudioEngine::observe_scrobble(&mut g, &entry).is_none());
    }

    #[tokio::test]
    async fn manages_queue_order_duplicates_and_removal() {
        let (_dir, engine, scope) = fixture();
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
        let (_dir, engine, scope) = fixture();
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

    #[tokio::test]
    async fn seek_error_resets_position_so_retry_restarts_from_zero() {
        let (_dir, engine, scope) = fixture();
        engine.replace_queue(vec![sample_track("a")], 0, scope, false);
        engine.seek(90.0);
        assert_eq!(engine.snapshot().current_time, 90.0);
        let generation_id = engine.snapshot().generation_id;
        engine.handle_decode_event(
            DecodeEvent::Error {
                generation_id,
                reason: "seek",
                message: "无法恢复播放位置，请从头播放。".into(),
                can_fallback: false,
            },
            &Handle::current(),
        );
        let snap = engine.snapshot();
        assert_eq!(snap.state, AudioEngineState::Error);
        assert_eq!(snap.current_time, 0.0);
    }

    #[tokio::test]
    async fn non_seek_resume_preserves_scrobble_natural_end_eligibility() {
        let (_dir, engine, scope) = fixture();
        engine.replace_queue(vec![sample_track("a")], 0, scope, false);
        let entry = engine.snapshot().queue[0].clone();
        {
            let mut g = engine.inner.lock();
            g.state = AudioEngineState::Playing;
            NativeAudioEngine::observe_scrobble(&mut g, &entry);
            g.current_time = 30.0;
            assert!(!g.scrobble.seeked);
        }
        engine.suspend_for_system();
        assert_eq!(engine.snapshot().current_time, 30.0);
        // Simulate resume/recovery reload of the same queue entry at 30.0s (not a user seek)
        let generation = engine.snapshot().generation_id;
        engine.load_entry(&entry, false, false, 30.0, Some(generation));
        let mut g = engine.inner.lock();
        assert!(!g.scrobble.seeked);
        g.state = AudioEngineState::Ended;
        assert_eq!(
            NativeAudioEngine::observe_scrobble(&mut g, &entry).map(|a| a.2),
            Some(true)
        );
    }

    #[tokio::test]
    async fn zero_metadata_duration_preserves_probed_duration_across_seek_and_reload() {
        let (_dir, engine, scope) = fixture();
        let mut track = sample_track("a");
        track.duration = 0.0;
        engine.replace_queue(vec![track], 0, scope, false);
        let generation_id = engine.snapshot().generation_id;
        engine.handle_decode_event(
            DecodeEvent::Ready {
                generation_id,
                duration_secs: Some(210.0),
            },
            &Handle::current(),
        );
        assert_eq!(engine.snapshot().duration, 210.0);
        engine.seek(90.0);
        let snap = engine.snapshot();
        assert_eq!(snap.duration, 210.0);
        assert_eq!(snap.current_time, 90.0);
    }

    #[tokio::test]
    async fn toggle_during_loading_flips_paused_and_updates_state() {
        let (_dir, engine, scope) = fixture();
        engine.replace_queue(vec![sample_track("a")], 0, scope, false);
        let ctrl = PlaybackControl::new(false, 1.0);
        {
            let mut g = engine.inner.lock();
            g.state = AudioEngineState::Loading;
            g.active_control = Some(ctrl.clone());
        }
        engine.toggle();
        assert!(ctrl.paused.load(Ordering::SeqCst));
        assert_eq!(engine.snapshot().state, AudioEngineState::Paused);

        engine.toggle();
        assert!(!ctrl.paused.load(Ordering::SeqCst));
        assert_eq!(engine.snapshot().state, AudioEngineState::Loading);
    }
}
