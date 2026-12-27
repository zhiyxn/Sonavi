use super::{Sender, Signal};
use block2::RcBlock;
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSString,
};
use std::ptr::NonNull;

fn observe(center: &NSNotificationCenter, name: &NSString, tx: Sender<Signal>, signal: Signal) {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        let _ = tx.send(signal);
    });
    // SAFETY: the block owns a thread-safe sender, never accesses the notification
    // and uses no object filter or operation queue. The center retains the observer
    // until removal; these four subscriptions live for the application lifetime.
    let _observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
    };
}

pub(super) fn subscribe(tx: Sender<Signal>) {
    let distributed = NSDistributedNotificationCenter::defaultCenter();
    observe(
        &distributed,
        &NSString::from_str("com.apple.screenIsLocked"),
        tx.clone(),
        Signal::Lock,
    );
    observe(
        &distributed,
        &NSString::from_str("com.apple.screenIsUnlocked"),
        tx.clone(),
        Signal::Unlock,
    );
    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: both immutable AppKit notification names are available on macOS 13+.
    unsafe {
        observe(
            &workspace,
            NSWorkspaceWillSleepNotification,
            tx.clone(),
            Signal::Sleep,
        );
        observe(&workspace, NSWorkspaceDidWakeNotification, tx, Signal::Wake);
    }
}
