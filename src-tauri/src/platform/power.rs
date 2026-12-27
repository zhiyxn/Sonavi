use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
pub enum PowerEvent {
    SuspendOrLock,
    ResumeOrUnlock,
}

#[cfg(target_os = "macos")]
fn detect_sleep_resume(wall_delta_secs: f64, mono_delta_secs: f64) -> bool {
    // On macOS, Instant (mach_absolute_time) pauses during real system sleep while SystemTime
    // advances. Under App Nap timer coalescing, both clocks advance equally (drift ~= 0),
    // so checking positive wall-vs-monotonic drift avoids App Nap false positives.
    (wall_delta_secs - mono_delta_secs) > 10.0
}

#[cfg(target_os = "windows")]
fn detect_sleep_resume(wall_delta_secs: f64, mono_delta_secs: f64) -> bool {
    (wall_delta_secs - mono_delta_secs) > 10.0 || mono_delta_secs > 25.0
}

/// Starts OS-native sleep / screen-lock monitoring where available.
/// On suspend/lock we pause playback immediately; on resume/unlock we refresh connections
/// without automatically resuming playback.
pub fn start_power_monitor(callback: Arc<dyn Fn(PowerEvent) + Send + Sync>) {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        // Lightweight sleep/wake detector using monotonic vs wall-clock drift detection,
        // safe regardless of whether the WebView window is currently alive or destroyed.
        std::thread::Builder::new()
            .name("sonavi-power-monitor".to_string())
            .spawn(move || {
                use std::time::{Duration, Instant, SystemTime};
                let mut last_wall = SystemTime::now();
                let mut last_mono = Instant::now();
                loop {
                    std::thread::sleep(Duration::from_secs(2));
                    let now_wall = SystemTime::now();
                    let now_mono = Instant::now();
                    let mono_delta = now_mono.duration_since(last_mono).as_secs_f64();
                    let wall_delta = now_wall
                        .duration_since(last_wall)
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(mono_delta);
                    if detect_sleep_resume(wall_delta, mono_delta) {
                        callback(PowerEvent::SuspendOrLock);
                        callback(PowerEvent::ResumeOrUnlock);
                    }
                    last_wall = now_wall;
                    last_mono = now_mono;
                }
            })
            .ok();
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = callback;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_ignores_app_nap_timer_coalescing_and_detects_real_sleep() {
        assert!(!detect_sleep_resume(2.0, 2.0));
        // App Nap delays a 2s sleep to 12-15s while both clocks advance together
        assert!(!detect_sleep_resume(12.0, 12.0));
        assert!(!detect_sleep_resume(15.2, 15.0));
        // Minor NTP step (< 10s) should not trigger false suspend/resume
        assert!(!detect_sleep_resume(6.0, 2.0));
        // Real system sleep: wall clock advances while mach_absolute_time pauses
        assert!(detect_sleep_resume(45.0, 2.0));
    }
}
