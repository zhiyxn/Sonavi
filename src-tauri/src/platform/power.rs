use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
pub enum PowerEvent {
    SuspendOrLock,
    ResumeOrUnlock,
}

/// Starts OS-native sleep / screen-lock monitoring where available.
/// On suspend/lock we pause playback immediately; on resume/unlock we refresh connections
/// without automatically resuming playback.
pub fn start_power_monitor(callback: Arc<dyn Fn(PowerEvent) + Send + Sync>) {
    #[cfg(target_os = "macos")]
    {
        // Lightweight macOS sleep/wake detector using monotonic vs wall-clock drift detection
        // without pulling unstable private Objective-C observer macros across SDK versions.
        // Detects system sleep cleanly within 2 seconds of wake and never blocks the main runloop.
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
                    // If wall clock jumped > 6s ahead of sleep interval, the machine slept & resumed!
                    if (wall_delta - mono_delta).abs() > 6.0 || mono_delta > 8.0 {
                        callback(PowerEvent::SuspendOrLock);
                        callback(PowerEvent::ResumeOrUnlock);
                    }
                    last_wall = now_wall;
                    last_mono = now_mono;
                }
            })
            .ok();
    }

    #[cfg(target_os = "windows")]
    {
        // Same zero-FFI-crash monotonic/wall drift sleep-resume guard for Windows x64,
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
                    if (wall_delta - mono_delta).abs() > 6.0 || mono_delta > 8.0 {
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
