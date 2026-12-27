use super::{Sender, Signal};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::{
        LibraryLoader::GetModuleHandleW,
        RemoteDesktop::{
            WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
            NOTIFY_FOR_THIS_SESSION,
        },
    },
    UI::WindowsAndMessaging::*,
};

static EVENTS: OnceLock<Sender<Signal>> = OnceLock::new();

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let signal = match (msg, w as u32) {
        (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => Signal::Lock,
        (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => Signal::Unlock,
        (WM_POWERBROADCAST, PBT_APMSUSPEND) => Signal::Sleep,
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC) => Signal::Wake,
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    };
    if let Some(tx) = EVENTS.get() {
        let _ = tx.send(signal);
    }
    if msg == WM_POWERBROADCAST {
        1
    } else {
        0
    }
}

pub(super) fn subscribe(tx: Sender<Signal>) {
    if EVENTS.set(tx).is_err() {
        return;
    }
    // A hidden top-level window receives power broadcasts and survives destruction
    // of the main WebView. Its owner thread also runs the message pump.
    let _ = std::thread::Builder::new()
        .name("sonavi-session-events".into())
        .spawn(|| {
            let class: Vec<u16> = "SonaviSessionEvents".encode_utf16().chain([0]).collect();
            // SAFETY: class is NUL terminated and lives throughout the message loop.
            // All HWND operations and cleanup run on the creating thread.
            unsafe {
                let instance = GetModuleHandleW(null());
                let descriptor = WNDCLASSW {
                    lpfnWndProc: Some(window_proc),
                    hInstance: instance,
                    lpszClassName: class.as_ptr(),
                    ..Default::default()
                };
                if RegisterClassW(&descriptor) == 0 {
                    return;
                }
                let hwnd = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    class.as_ptr(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    instance,
                    null(),
                );
                if !hwnd.is_null() {
                    let mut registered =
                        WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) != 0;
                    // Remote Desktop Services may still be starting at login.
                    if !registered {
                        SetTimer(hwnd, 1, 5000, None);
                    }
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                        if !registered && msg.message == WM_TIMER {
                            registered =
                                WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) != 0;
                            if registered {
                                KillTimer(hwnd, 1);
                            }
                        }
                        DispatchMessageW(&msg);
                    }
                    if registered {
                        WTSUnRegisterSessionNotification(hwnd);
                    }
                    DestroyWindow(hwnd);
                }
                UnregisterClassW(class.as_ptr(), instance);
            }
        });
}
