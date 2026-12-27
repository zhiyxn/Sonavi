use std::sync::{
    mpsc::{self, Sender},
    Arc,
};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[derive(Clone, Copy)]
enum Signal {
    Lock,
    Unlock,
    Sleep,
    Wake,
}

#[derive(Default)]
struct PowerState {
    locked: bool,
    sleeping: bool,
}

impl PowerState {
    fn handle(&mut self, signal: Signal) -> Option<PowerEvent> {
        let suspended = self.locked || self.sleeping;
        match signal {
            Signal::Lock => self.locked = true,
            Signal::Unlock => self.locked = false,
            Signal::Sleep => self.sleeping = true,
            Signal::Wake => self.sleeping = false,
        }
        match (suspended, self.locked || self.sleeping) {
            (false, true) => Some(PowerEvent::SuspendOrLock),
            (true, false) => Some(PowerEvent::ResumeOrUnlock),
            _ => None,
        }
    }
}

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
        let (tx, rx) = mpsc::channel();
        #[cfg(target_os = "macos")]
        macos::subscribe(tx);
        #[cfg(target_os = "windows")]
        windows::subscribe(tx);
        let _ = std::thread::Builder::new()
            .name("sonavi-power-monitor".into())
            .spawn(move || {
                use std::time::{Duration, Instant, SystemTime};
                let mut state = PowerState::default();
                let mut last_wall = SystemTime::now();
                let mut last_mono = Instant::now();
                loop {
                    let event = rx.recv_timeout(Duration::from_secs(2));
                    let now = SystemTime::now();
                    let elapsed = last_mono.elapsed().as_secs_f64();
                    let wall = now
                        .duration_since(last_wall)
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(elapsed);
                    last_mono = Instant::now();
                    last_wall = now;
                    match event {
                        Ok(signal) => {
                            if let Some(action) = state.handle(signal) {
                                callback(action);
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            // Only infer a missed sleep cycle if no native event was delivered.
                            if !state.locked
                                && !state.sleeping
                                && detect_sleep_resume(wall, elapsed)
                            {
                                callback(PowerEvent::SuspendOrLock);
                                callback(PowerEvent::ResumeOrUnlock);
                            }
                        }
                    }
                }
            });
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = callback;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_and_sleep_overlap_without_premature_resume() {
        let mut state = PowerState::default();
        assert!(matches!(
            state.handle(Signal::Lock),
            Some(PowerEvent::SuspendOrLock)
        ));
        assert!(state.handle(Signal::Sleep).is_none());
        assert!(state.handle(Signal::Wake).is_none());
        assert!(matches!(
            state.handle(Signal::Unlock),
            Some(PowerEvent::ResumeOrUnlock)
        ));
        assert!(state.handle(Signal::Unlock).is_none());
        assert!(matches!(
            state.handle(Signal::Lock),
            Some(PowerEvent::SuspendOrLock)
        ));
        assert!(matches!(
            state.handle(Signal::Unlock),
            Some(PowerEvent::ResumeOrUnlock)
        ));
    }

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
