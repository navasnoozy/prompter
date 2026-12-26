//! Loads the provider's page while the interface is still starting. Neither
//! needs the other, so a start does not have to wait for them one by one.

use log::{info, warn};
use tauri::{AppHandle, Manager};

use super::{config::Provider, panes::ProviderPanes, placement, webview};
use crate::settings;

/// Opens the provider that was used last, out of sight until the interface has
/// a place for it.
///
/// Nothing depends on this pane. If it is missing, the interface creates one
/// and reports what goes wrong then.
pub(crate) fn preload(app: &AppHandle) {
    // Before the task, because the lock around the settings panics inside one.
    let provider = Provider::from_setting(settings::read_string(app, settings::PROVIDER_KEY));
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let panes = app.state::<ProviderPanes>();
        let _operation = panes.begin_operation().await;
        if app.get_webview(provider.config().webview_label).is_some() {
            return;
        }

        let created = match placement::out_of_sight(&app) {
            Ok(rect) => webview::create(&app, provider, rect).await,
            Err(error) => Err(error),
        };
        match created {
            // `scripts/check-app.sh` waits for this event. Without it, nobody
            // would notice that the interface has to open the page itself.
            Ok(()) => info!(
                target: "prompter::provider",
                "event=provider_preloaded provider={}",
                provider.config().id
            ),
            Err(error) => warn!(
                target: "prompter::provider",
                "event=provider_preload_failed provider={} reason={}",
                provider.config().id,
                error.message
            ),
        }
    });
}
