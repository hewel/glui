use std::{ptr::NonNull, sync::Mutex};

use block2::RcBlock;
use objc2_app_kit::{
    NSColor, NSColorSpace, NSSystemColorsDidChangeNotification, NSWorkspace,
    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};

use super::{PreferenceTracker, SystemPreferences, rgb};

pub(super) fn platform_preferences(locale: String) -> SystemPreferences {
    let workspace = NSWorkspace::sharedWorkspace();
    let accent = NSColor::controlAccentColor()
        .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())
        .and_then(|color| {
            rgb((
                color.redComponent(),
                color.greenComponent(),
                color.blueComponent(),
            ))
        });
    SystemPreferences {
        high_contrast: workspace.accessibilityDisplayShouldIncreaseContrast(),
        reduced_motion: workspace.accessibilityDisplayShouldReduceMotion(),
        accent,
        color_scheme: None,
        locale,
    }
}

pub(in crate::app) struct Watcher {
    remove_observers: Box<dyn Fn()>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        (self.remove_observers)();
    }
}

pub(in crate::app) fn start_watcher(
    initial: SystemPreferences,
    emit: impl Fn(SystemPreferences) + Send + Sync + 'static,
) -> Option<Watcher> {
    let tracker = Mutex::new(PreferenceTracker::new(initial));
    let refresh = move || {
        let locale = tracker.lock().unwrap().last_emitted.locale.clone();
        let raw = platform_preferences(locale);
        let next = tracker.lock().unwrap().update(raw);
        if let Some(next) = next {
            emit(next);
        }
    };
    let refresh = std::sync::Arc::new(refresh);
    let notify = refresh.clone();
    let block = RcBlock::new(move |_: NonNull<NSNotification>| notify());
    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    let colors = NSNotificationCenter::defaultCenter();
    let queue = NSOperationQueue::mainQueue();
    // SAFETY: Both names are AppKit constants. No sender filter; the owned,
    // thread-safe block runs on the main queue and ignores the notification pointer.
    unsafe {
        let display_token = workspace.addObserverForName_object_queue_usingBlock(
            Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
            None,
            Some(&queue),
            &block,
        );
        let color_token = colors.addObserverForName_object_queue_usingBlock(
            Some(NSSystemColorsDidChangeNotification),
            None,
            Some(&queue),
            &block,
        );
        let watcher = Watcher {
            // Keep each retained token paired with its registering center.
            remove_observers: Box::new(move || {
                workspace.removeObserver(display_token.as_ref());
                colors.removeObserver(color_token.as_ref());
            }),
        };
        // Catch changes between the synchronous startup read and registration.
        refresh();
        Some(watcher)
    }
}
