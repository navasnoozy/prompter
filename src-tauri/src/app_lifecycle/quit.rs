use log::{info, warn};
use tauri::{AppHandle, Runtime};

use crate::{platform, quick_capture};

/// Makes ⌘Q, Quit in the Dock and a logout wait for an active Quick Capture,
/// as the menu-bar item's Quit does. Failure is non-fatal: those would then
/// quit at once, even during a capture.
pub(crate) fn install_quit_guard<R: Runtime>(app: &AppHandle<R>) {
    let guarded_app = app.clone();
    match platform::hold_system_quit_while(move || {
        quick_capture::defer_exit_if_capturing(&guarded_app)
    }) {
        Ok(()) => info!(
            target: "prompter::lifecycle",
            "event=quit_guard_install outcome=success"
        ),
        Err(error) => warn!(
            target: "prompter::lifecycle",
            "event=quit_guard_install outcome=failure reason={error}"
        ),
    }
}
