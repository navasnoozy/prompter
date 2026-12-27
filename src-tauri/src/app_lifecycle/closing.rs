//! Closes the main window, which hides the app.
//!
//! That goes wrong in full screen. If the next app has no window, macOS leaves
//! this one on the screen and only gives the keyboard to that app. If the app is
//! hidden while the window is on its way out, macOS 26 can lose the window. So a
//! window that is closed in full screen leaves it first, and the app is hidden
//! when macOS says that the window is back.

use std::sync::atomic::{AtomicBool, Ordering};

use log::{info, warn};
use tauri::{AppHandle, Manager, Runtime, Window};

use super::window_geometry;
use crate::platform;

/// Whether the window was closed in full screen and still has to come out of it.
#[derive(Debug, Default)]
pub(crate) struct PendingClose(AtomicBool);

/// Finishes a close that has to wait for the window to come out of full screen.
pub(crate) fn wait_for_full_screen<R: Runtime>(window: &Window<R>) -> Result<(), String> {
    let closed = window.clone();
    platform::when_full_screen_settles(window, move || {
        if closed
            .state::<PendingClose>()
            .0
            .swap(false, Ordering::AcqRel)
        {
            close(&closed);
        }
    })
}

/// Hides the app, or lets the window leave full screen before that. Runs on the
/// main thread, and can be called again at any time.
pub(crate) fn close<R: Runtime>(window: &Window<R>) {
    let app = window.app_handle();
    let in_full_screen = window.is_fullscreen().unwrap_or(false);
    app.state::<PendingClose>()
        .0
        .store(in_full_screen, Ordering::Release);

    if in_full_screen {
        match platform::leave_full_screen(window) {
            Ok(()) => info!(
                target: "prompter::lifecycle",
                "event=red_close action=leave_full_screen outcome=success"
            ),
            Err(error) => warn!(
                target: "prompter::lifecycle",
                "event=red_close action=leave_full_screen outcome=failure reason={error}"
            ),
        }
        return;
    }

    // Recorded before the app hides, so a hide that fails cannot also cost the
    // user the frame they left the window at.
    window_geometry::persist(app);
    match app.hide() {
        // `scripts/measure-app.sh` waits for this event.
        Ok(()) => info!(
            target: "prompter::lifecycle",
            "event=red_close action=hide outcome=success pid={}",
            std::process::id()
        ),
        Err(error) => warn!(
            target: "prompter::lifecycle",
            "event=red_close action=hide outcome=failure reason={error}"
        ),
    }
}

/// Lets the window stay, because the user wants it back before it has gone.
pub(crate) fn cancel<R: Runtime>(app: &AppHandle<R>) {
    app.state::<PendingClose>()
        .0
        .store(false, Ordering::Release);
}
