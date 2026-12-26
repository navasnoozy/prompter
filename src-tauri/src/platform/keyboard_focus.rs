//! Decides which web view gets the keys.
//!
//! A page can move the focus only among its own elements. Which view gets the
//! keys is up to AppKit. As seen on macOS 26, a pane that has them keeps them
//! when the window comes to the front again, and when it is hidden, they go to
//! the window, which ignores them.

use objc2_app_kit::NSView;
use tauri::{AppHandle, Manager, Runtime, Webview};

use super::provider_pane::with_native_webview;
use crate::MAIN_WINDOW_LABEL;

/// Gives the keyboard to Prompter's own page.
pub(crate) fn focus_interface<R: Runtime>(app: &AppHandle<R>) {
    let result = app
        .get_webview(MAIN_WINDOW_LABEL)
        .ok_or(tauri::Error::WebviewNotFound)
        .and_then(|interface| interface.set_focus());
    if let Err(error) = result {
        log::warn!(
            target: "prompter::lifecycle",
            "event=interface_focus_failed reason={error}"
        );
    }
}

/// Hides a pane. If it has the keyboard, Prompter's own page gets it.
pub(crate) fn hide_provider_pane(pane: &Webview) -> tauri::Result<()> {
    let app = pane.app_handle().clone();
    with_native_webview(pane, move |view| {
        let has_keyboard = view
            .window()
            .and_then(|window| window.firstResponder())
            .and_then(|responder| responder.downcast::<NSView>().ok())
            .is_some_and(|responder| responder.isDescendantOf(view));
        if has_keyboard {
            focus_interface(&app);
        }
    })?;
    pane.hide()
}
