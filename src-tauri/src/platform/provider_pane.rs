use objc2_app_kit::NSAutoresizingMaskOptions;
use objc2_web_kit::WKWebView;
use tauri::Webview;

const PROVIDER_CORNER_RADIUS: f64 = 16.0;

/// Runs `action` with the native view of a provider pane, on the main thread.
///
/// From any other thread this only queues the action, so `Ok` does not mean
/// that it ran.
pub(super) fn with_native_webview(
    webview: &Webview,
    action: impl FnOnce(&WKWebView) + Send + 'static,
) -> tauri::Result<()> {
    webview.with_webview(|platform_webview| {
        // SAFETY: On macOS, `inner` is the pane's WKWebView. Tauri runs this
        // closure on the main thread and keeps the view alive until it returns.
        // The reference cannot outlive it.
        let native_webview = unsafe { &*platform_webview.inner().cast::<WKWebView>() };
        action(native_webview);
    })
}

/// Sets what wry leaves open on the native view of a provider pane.
///
/// **New windows.** On macOS, WebKit lets a page open a window at any time. A
/// pane passes such links on to the default browser, so a page could open tabs
/// there without end. With this setting it needs a click or a key press first,
/// as in Safari.
///
/// **Corners.** They are rounded like the frame around the pane.
///
/// **Size.** The pane is pinned to all four edges of the view that hosts it, so
/// AppKit resizes it in the same frame as the window.
///
/// wry creates child WebViews with `NSViewMinYMargin` — a fixed-size view held
/// against the top of its host. That leaves the pane the wrong size the instant
/// the window changes, and correcting it means a round trip out to the frontend
/// and back, which lags a live drag and stalls entirely while the window is
/// occluded. A fully sizable mask makes the common case free and exact: the
/// pane's insets are already zero-margin on every edge, so tracking the host
/// view reproduces the layout the frontend asked for without any IPC at all.
///
/// Placement still re-derives the pane's rect after the window settles. The
/// mask keeps it right during the change; the re-derivation keeps it right
/// afterwards, when the layout itself — not just the window — may have moved.
pub(crate) fn prepare_provider_pane(webview: &Webview) -> Result<(), String> {
    with_native_webview(webview, |view| {
        // SAFETY: The view is alive, and this closure runs on the main thread.
        // `configuration` returns a copy, but the preferences in it are the
        // object that the view itself uses.
        unsafe {
            view.configuration()
                .preferences()
                .setJavaScriptCanOpenWindowsAutomatically(false);
        }
        view.setWantsLayer(true);
        if let Some(layer) = view.layer() {
            layer.setCornerRadius(PROVIDER_CORNER_RADIUS);
            layer.setMasksToBounds(true);
        }
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
    })
    .map_err(|error| format!("Could not prepare the embedded browser: {error}"))
}
