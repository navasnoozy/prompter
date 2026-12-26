use objc2::{rc::Retained, MainThreadMarker};
use objc2_app_kit::NSWindow;
use tauri::{Runtime, Window};

/// The native window behind Prompter's window. Only the main thread gets it,
/// because AppKit allows its use nowhere else.
pub(super) fn native_window<R: Runtime>(window: &Window<R>) -> Result<Retained<NSWindow>, String> {
    let _main_thread = MainThreadMarker::new()
        .ok_or_else(|| "the native window belongs to the main thread".to_string())?;
    let native_window = window
        .ns_window()
        .map_err(|error| format!("could not access the native window: {error}"))?;
    // SAFETY: On macOS, `ns_window` is the NSWindow of this live window or
    // null, which `retain` answers with `None`. This is the main thread.
    unsafe { Retained::retain(native_window.cast::<NSWindow>()) }
        .ok_or_else(|| "Tauri returned a null native window".to_string())
}
