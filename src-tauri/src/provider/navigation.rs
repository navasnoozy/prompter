//! Browser controls for the provider panes: what the frontend may ask for, and
//! how it learns what WebKit reports.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State, Webview};

use super::{
    config::Provider,
    error::{ProviderCommandError, ProviderErrorCode},
    panes::{ProviderNavigationState, ProviderPanes},
};
use crate::{platform, MAIN_WINDOW_LABEL};

pub(super) const PROVIDER_NAVIGATION_EVENT: &str = "prompter://provider-navigation-state";

fn operation_failed(message: impl Into<String>) -> ProviderCommandError {
    ProviderCommandError::new(ProviderErrorCode::WebviewOperationFailed, message)
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProviderNavigationAction {
    Back,
    Forward,
    Reload,
    Stop,
}

impl From<ProviderNavigationAction> for platform::NativeNavigationAction {
    fn from(action: ProviderNavigationAction) -> Self {
        match action {
            ProviderNavigationAction::Back => Self::Back,
            ProviderNavigationAction::Forward => Self::Forward,
            ProviderNavigationAction::Reload => Self::Reload,
            ProviderNavigationAction::Stop => Self::Stop,
        }
    }
}

fn emit_navigation_state(app: &AppHandle, state: ProviderNavigationState) {
    if let Err(error) = app.emit_to(MAIN_WINDOW_LABEL, PROVIDER_NAVIGATION_EVENT, state) {
        log::warn!(
            target: "prompter::provider",
            "event=navigation_state_emit_failed reason={error}"
        );
    }
}

/// Every report from WebKit passes through here, whether it arrives on its own
/// or as the result of a browser control.
fn record_native_snapshot(
    app: &AppHandle,
    provider: Provider,
    generation: u64,
    snapshot: platform::NativeNavigationSnapshot,
) {
    let changed = app
        .state::<ProviderPanes>()
        .observe(provider, generation, snapshot);
    if let Some(state) = changed {
        emit_navigation_state(app, state);
    }
}

/// Records a newly created pane as open and starts to follow its page. If that
/// fails, the caller has to close the pane.
pub(super) async fn open(
    app: &AppHandle,
    webview: &Webview,
    provider: Provider,
) -> Result<(), ProviderCommandError> {
    let initial = app.state::<ProviderPanes>().open(provider);
    emit_navigation_state(app, initial);

    let observer_app = app.clone();
    platform::observe_provider_navigation(webview, initial.generation, move |snapshot| {
        record_native_snapshot(&observer_app, provider, initial.generation, snapshot);
    })
    .await
    .map_err(operation_failed)
}

/// Records that a pane is about to be closed, so nothing can target it any more.
pub(super) fn retire(app: &AppHandle, provider: Provider) {
    if let Some(state) = app.state::<ProviderPanes>().retire(provider) {
        emit_navigation_state(app, state);
    }
}

#[tauri::command]
pub(crate) fn get_provider_navigation_state(
    panes: State<'_, ProviderPanes>,
    provider: Provider,
) -> ProviderNavigationState {
    panes.state(provider)
}

#[tauri::command]
pub(crate) async fn control_provider_navigation(
    app: AppHandle,
    panes: State<'_, ProviderPanes>,
    provider: Provider,
    generation: u64,
    action: ProviderNavigationAction,
) -> Result<ProviderNavigationState, ProviderCommandError> {
    if panes.open_generation(provider) != Some(generation) {
        // The provider was closed or recreated after the UI rendered. A stale
        // click must never control the replacement WebView.
        return Ok(panes.state(provider));
    }

    let Some(webview) = app.get_webview(provider.config().webview_label) else {
        return Err(ProviderCommandError::new(
            ProviderErrorCode::WebviewMissing,
            format!(
                "The {} panel is not available.",
                provider.config().display_name
            ),
        ));
    };

    // Re-checked on the main thread immediately before the typed WebKit call,
    // so a pane closed while this command was queued is never controlled.
    let guard_app = app.clone();
    let snapshot = platform::control_provider_navigation(&webview, action.into(), move || {
        guard_app.state::<ProviderPanes>().open_generation(provider) == Some(generation)
    })
    .await
    .map_err(operation_failed)?;

    if let Some(snapshot) = snapshot {
        record_native_snapshot(&app, provider, generation, snapshot);
    }
    Ok(panes.state(provider))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{self, every_variant};

    #[test]
    fn the_frontend_knows_every_navigation_action() {
        assert_eq!(
            serde_json::json!(every_variant!(ProviderNavigationAction {
                Back,
                Forward,
                Reload,
                Stop,
            })),
            contract::entry("values", "providerNavigationAction")
        );
    }

    #[test]
    fn navigation_action_contract_is_closed_and_snake_case() {
        let cases = [
            ("\"back\"", ProviderNavigationAction::Back),
            ("\"forward\"", ProviderNavigationAction::Forward),
            ("\"reload\"", ProviderNavigationAction::Reload),
            ("\"stop\"", ProviderNavigationAction::Stop),
        ];
        for (value, expected) in cases {
            assert_eq!(
                serde_json::from_str::<ProviderNavigationAction>(value).unwrap(),
                expected
            );
        }
        for invalid in ["\"close\"", "\"Back\"", "\"\"", "null"] {
            assert!(serde_json::from_str::<ProviderNavigationAction>(invalid).is_err());
        }
    }

    #[test]
    fn every_navigation_action_maps_to_the_matching_native_operation() {
        let cases = [
            (
                ProviderNavigationAction::Back,
                platform::NativeNavigationAction::Back,
            ),
            (
                ProviderNavigationAction::Forward,
                platform::NativeNavigationAction::Forward,
            ),
            (
                ProviderNavigationAction::Reload,
                platform::NativeNavigationAction::Reload,
            ),
            (
                ProviderNavigationAction::Stop,
                platform::NativeNavigationAction::Stop,
            ),
        ];

        for (action, expected) in cases {
            assert_eq!(platform::NativeNavigationAction::from(action), expected);
        }
    }
}
