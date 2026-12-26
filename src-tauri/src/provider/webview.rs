//! Creates and closes the web view of a provider pane. Callers hold
//! `ProviderPanes::begin_operation`, so nobody else works on the pane meanwhile.

use log::{debug, info, warn};
use tauri::{
    webview::{NewWindowResponse, WebviewBuilder},
    AppHandle, Manager, Url, Webview, WebviewUrl,
};

use super::{
    bridge,
    config::Provider,
    error::{operation_failed, ProviderCommandError, ProviderErrorCode},
    navigation, placement,
};
use crate::{platform, MAIN_WINDOW_LABEL};

/// Opens the provider's page in a new pane, where that pane belongs.
pub(super) async fn create(
    app: &AppHandle,
    provider: Provider,
) -> Result<(), ProviderCommandError> {
    let config = provider.config();
    let window = app.get_window(MAIN_WINDOW_LABEL).ok_or_else(|| {
        ProviderCommandError::new(
            ProviderErrorCode::WindowMissing,
            "The Prompter window was not found.",
        )
    })?;
    let external_url = config
        .url
        .parse()
        .map_err(|error| operation_failed(format!("Invalid provider URL: {error}")))?;
    let bridge_app = app.clone();
    let popup_app = app.clone();
    let popup_label = config.webview_label.to_string();

    let builder = WebviewBuilder::new(config.webview_label, WebviewUrl::External(external_url))
        .focused(false)
        .on_navigation(move |url| {
            if url.scheme() == "prompter" {
                bridge::handle_provider_bridge_url(&bridge_app, provider, url);
                return false;
            }

            // Everything else loads in the pane, exactly as it would in a
            // browser tab.
            //
            // This hook cannot police navigation, and must not try. WebKit
            // consults it for *every* WKNavigationAction, and wry forwards
            // only the URL string (wry 0.55.1 wkwebview/navigation.rs) — it
            // drops `targetFrame.isMainFrame` and `navigationType`. So a page
            // loading its own iframe (Google's app-switcher widget, sign-in
            // frames, embedded viewers) is indistinguishable here from the
            // user clicking a link. Judging one as the other is what sent
            // Gemini's `ogs.google.com` widget to the default browser on
            // every launch.
            //
            // Placement safety does not rest on this hook and never did:
            // `fill_prompt.js` re-verifies protocol/host/port in-page at
            // every step, and placement waits while KVO reports that the main
            // frame is loading. Links that open a new window are handed off
            // below, where the page needs a click first.
            true
        })
        // Unlike `on_navigation`, this hook carries the signal that one
        // lacks. It is backed by `WKUIDelegate` `createWebViewWithConfiguration:`,
        // which fires only for `window.open` and `target="_blank"`, and
        // `prepare_provider_pane` makes WebKit ignore those unless the user has
        // just clicked or pressed a key. So reaching here means the user asked
        // for a new window, which is exactly when handing off is correct.
        .on_new_window(move |url, _| {
            // Sign-in flows open this way. Keep them in the pane so the
            // session lands in the same cookie store the provider page uses.
            if provider.keeps_new_window_in_pane(&url) {
                if let Some(webview) = popup_app.get_webview(&popup_label) {
                    if let Err(error) = webview.navigate(url) {
                        warn!(
                            target: "prompter::provider",
                            "event=popup_navigation_failed reason={error}"
                        );
                    }
                }
            } else {
                open_url_externally(&popup_app, &url);
            }
            NewWindowResponse::Deny
        });

    let place = placement::current(app, provider)?;
    let webview = window
        .add_child(builder, place.position, place.size)
        .map_err(|error| {
            operation_failed(format!("Could not embed the provider browser: {error}"))
        })?;
    if let Err(error) = set_up(app, provider, &webview).await {
        discard(app, provider, &webview).await;
        return Err(error);
    }

    // `scripts/check-app.sh` counts this event, `scripts/measure-app.sh` reads
    // its time.
    info!(
        target: "prompter::provider",
        "event=provider_pane_created provider={}",
        config.id
    );
    Ok(())
}

async fn set_up(
    app: &AppHandle,
    provider: Provider,
    webview: &Webview,
) -> Result<(), ProviderCommandError> {
    platform::prepare_provider_pane(webview).map_err(operation_failed)?;
    // `add_child` seeds the pane's frame through a different code path than
    // every later placement takes. Placing the pane again here makes
    // `set_bounds` the single authority for where a pane sits. It also catches
    // up with a window that changed its size while the pane was being created,
    // when nothing could move the pane yet.
    placement::apply(app, provider, webview)?;
    navigation::open(app, webview, provider).await
}

/// Removes a pane that failed its own setup. The setup error is what the caller
/// needs to see, so a cleanup failure is logged rather than replacing it.
async fn discard(app: &AppHandle, provider: Provider, webview: &Webview) {
    if let Err(error) = close(
        app,
        provider,
        webview,
        "Could not close the provider after setup failed",
    )
    .await
    {
        warn!(
            target: "prompter::provider",
            "event=provider_setup_cleanup_failed reason={}",
            error.message
        );
    }
}

/// Tears a provider pane down in the order that keeps state consistent: retire
/// it so stale frontend actions cannot target it, remove the KVO observer while
/// the WKWebView is still alive, then close.
pub(super) async fn close(
    app: &AppHandle,
    provider: Provider,
    webview: &Webview,
    failure_context: &str,
) -> Result<(), ProviderCommandError> {
    navigation::retire(app, provider);
    platform::detach_provider_navigation_observer(app, provider.config().webview_label)
        .await
        .map_err(operation_failed)?;
    webview
        .close()
        .map_err(|error| operation_failed(format!("{failure_context}: {error}")))
}

/// Hands a user-requested new window to the default browser. Only the scheme
/// and host are ever logged: paths and query strings routinely carry session
/// tokens, so the full URL never reaches the log file.
fn open_url_externally(app: &AppHandle, url: &Url) {
    // Allow http:// and https:// to open in the user's default browser.
    // Block javascript:, data:, file:, and other dangerous schemes that
    // could execute code or access local files outside the sandbox.
    if !matches!(url.scheme(), "https" | "http") {
        debug!(
            target: "prompter::provider",
            "event=external_open_skipped scheme={}",
            url.scheme()
        );
        return;
    }

    // Handing control to another application is a visible, user-affecting
    // hand-off, so it is recorded at info. Its absence is diagnostic too: a
    // browser window that opens with no line here did not come from Prompter.
    info!(
        target: "prompter::provider",
        "event=external_open host={}",
        url.host_str().unwrap_or("unknown")
    );

    let target = url.to_string();
    let dispatched = app.run_on_main_thread(move || {
        if let Err(open_error) = platform::open_in_default_browser(&target) {
            warn!(
                target: "prompter::provider",
                "event=external_open_failed reason={open_error}"
            );
        }
    });
    if let Err(dispatch_error) = dispatched {
        warn!(
            target: "prompter::provider",
            "event=external_open_dispatch_failed reason={dispatch_error}"
        );
    }
}
