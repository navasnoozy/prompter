use tauri::{AppHandle, Manager, Runtime};

use crate::MAIN_WINDOW_LABEL;

/// Gives the keyboard to Prompter's own page.
///
/// A page can move the focus only among its own elements. AppKit decides which
/// view gets the keys: the pane that has them keeps them when the window comes
/// to the front again, and when it is hidden, they may go to no view at all.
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
