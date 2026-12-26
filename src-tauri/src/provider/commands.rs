use log::info;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State, Webview};

use super::{
    bridge::is_valid_request_id,
    config::Provider,
    error::{operation_failed, ProviderCommandError, ProviderErrorCode},
    geometry::PaneInsets,
    new_chat::{self, NewChatMatcher},
    panes::ProviderPanes,
    placement, webview,
};
use crate::{platform, prompt::PromptInput};

const FILL_PROMPT_SOURCE: &str = include_str!("fill_prompt.js");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FillScriptInput<'a> {
    provider: &'static str,
    request_id: &'a str,
    display_name: &'static str,
    selectors: &'static [&'static str],
    expected_host: &'static str,
    prompt: &'a str,
    /// Present only when this placement should reset the conversation first.
    new_chat: Option<NewChatScriptInput<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NewChatScriptInput<'a> {
    selectors: &'static [&'static str],
    labels: &'static [&'static str],
    fresh_paths: &'static [&'static str],
    matcher: Option<&'a NewChatMatcher>,
}

/// Asks a placement to open a blank conversation before filling the prompt.
/// The optional matcher describes the provider's "New chat" control for pages
/// whose built-in selectors have aged out.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct NewChatRequest {
    #[serde(default)]
    matcher: Option<NewChatMatcher>,
}

/// The webview of a provider whose pane is open.
fn open_pane(
    app: &AppHandle,
    panes: &ProviderPanes,
    provider: Provider,
) -> Result<Webview, ProviderCommandError> {
    let config = provider.config();
    if panes.open_generation(provider).is_none() {
        return Err(ProviderCommandError::new(
            ProviderErrorCode::NavigationBlocked,
            format!(
                "The {} browser is still initializing. Reopen it and try again.",
                config.display_name
            ),
        ));
    }
    app.get_webview(config.webview_label).ok_or_else(|| {
        ProviderCommandError::new(
            ProviderErrorCode::WebviewMissing,
            format!("The {} panel is still loading.", config.display_name),
        )
    })
}

#[tauri::command]
pub(crate) async fn show_provider_webview(
    app: AppHandle,
    panes: State<'_, ProviderPanes>,
    provider: Provider,
) -> Result<(), ProviderCommandError> {
    let _operation = panes.begin_operation().await;
    let config = provider.config();

    for inactive in Provider::ALL
        .into_iter()
        .filter(|candidate| *candidate != provider)
    {
        if let Some(webview) = app.get_webview(inactive.config().webview_label) {
            platform::hide_provider_pane(&webview).map_err(|error| {
                operation_failed(format!(
                    "Could not hide the inactive embedded provider: {error}"
                ))
            })?;
        }
    }

    match app.get_webview(config.webview_label) {
        Some(webview) if panes.open_generation(provider).is_some() => {
            platform::prepare_provider_pane(&webview).map_err(operation_failed)?;
            placement::apply(&app, provider, &webview)?;
            webview.show().map_err(|error| {
                operation_failed(format!("Could not show the embedded browser: {error}"))
            })?;
        }
        existing => {
            // A webview that is not recorded as open is unobserved: its
            // navigation controls and loading state would be dead. Recreate it.
            if let Some(webview) = existing {
                webview::close(
                    &app,
                    provider,
                    &webview,
                    "Could not close the unobserved provider page",
                )
                .await?;
            }
            webview::create(&app, provider).await?;
        }
    }

    // `scripts/check-app.sh` and `scripts/measure-app.sh` wait for this event.
    info!(
        target: "prompter::provider",
        "event=provider_pane_shown provider={}",
        config.id
    );
    Ok(())
}

/// Takes over the layout of the interface. Not `async`, so that it runs at once
/// on the main thread: from a task, an older layout could arrive last.
#[tauri::command]
pub(crate) fn resize_provider_webview(
    app: AppHandle,
    provider: Provider,
    insets: PaneInsets,
) -> Result<(), ProviderCommandError> {
    placement::adopt(&app, provider, insets)
}

// Does not compile any more if that command becomes `async`.
const _: fn(AppHandle, Provider, PaneInsets) -> Result<(), ProviderCommandError> =
    resize_provider_webview;

#[tauri::command]
pub(crate) async fn set_provider_visibility(
    app: AppHandle,
    panes: State<'_, ProviderPanes>,
    provider: Provider,
    visible: bool,
) -> Result<(), ProviderCommandError> {
    let _operation = panes.begin_operation().await;
    for candidate in Provider::ALL {
        let Some(webview) = app.get_webview(candidate.config().webview_label) else {
            continue;
        };
        let should_show = visible && candidate == provider;
        let result = if should_show {
            webview.show()
        } else {
            platform::hide_provider_pane(&webview)
        };
        result.map_err(|error| {
            operation_failed(format!("Could not update the embedded browser: {error}"))
        })?;
    }
    Ok(())
}

/// Composes the prompt natively and places it into the provider's editor in a
/// single IPC round trip. Never submits; the user presses Send.
#[tauri::command]
pub(crate) async fn place_prompt(
    app: AppHandle,
    panes: State<'_, ProviderPanes>,
    provider: Provider,
    composition: PromptInput,
    request_id: String,
    new_chat: Option<NewChatRequest>,
) -> Result<(), ProviderCommandError> {
    let _operation = panes.begin_operation().await;
    let prompt = composition.compose()?;
    let config = provider.config();
    let webview = open_pane(&app, &panes, provider)?;
    let current_url = webview.url().map_err(|error| {
        operation_failed(format!(
            "Could not read the {} page: {error}",
            config.display_name
        ))
    })?;

    if !provider.accepts_fill_url(&current_url) {
        return Err(ProviderCommandError::new(
            ProviderErrorCode::WrongHost,
            format!(
                "{} is showing a sign-in or external page. Finish signing in and return to {} before placing the prompt.",
                config.display_name, config.expected_fill_host
            ),
        ));
    }

    // Sanitize before the pane is touched: a rejected matcher must fail the
    // command outright rather than leave a half-reset conversation behind.
    let sanitized_matcher = new_chat
        .as_ref()
        .and_then(|request| request.matcher.as_ref())
        .map(NewChatMatcher::sanitized)
        .transpose()?;
    let script = provider_fill_script(
        provider,
        &request_id,
        &prompt,
        new_chat.is_some().then_some(NewChatScriptInput {
            selectors: config.new_chat_selectors,
            labels: config.new_chat_labels,
            fresh_paths: config.fresh_chat_paths,
            matcher: sanitized_matcher.as_ref(),
        }),
    )?;

    // The last check that can refuse. Only then does the pane get the keyboard.
    // The interface has shown it before. Showing it here as well could bring it
    // back over a dialog that has opened since.
    panes.begin_request(provider, &request_id)?;
    let dispatched = webview.set_focus().and_then(|()| webview.eval(script));
    if let Err(error) = dispatched {
        panes.end_request(provider, &request_id);
        return Err(operation_failed(format!(
            "Could not place the prompt in {}: {error}",
            config.display_name
        )));
    }

    Ok(())
}

/// Resets a pane to a blank conversation by navigating to the provider's
/// new-chat address.
///
/// This is the mechanism that always works and never wins on speed: it
/// reloads the whole single-page app. Callers reach for it when the in-page
/// control cannot be found, and users can reach for it directly. The pane
/// keeps its cookie store, so the session survives the reload.
#[tauri::command]
pub(crate) async fn open_provider_new_chat(
    app: AppHandle,
    panes: State<'_, ProviderPanes>,
    provider: Provider,
    url: Option<String>,
) -> Result<(), ProviderCommandError> {
    let _operation = panes.begin_operation().await;
    let config = provider.config();
    let target = new_chat::resolve_new_chat_url(provider, url.as_deref())?;

    let webview = open_pane(&app, &panes, provider)?;

    // The document about to be replaced may still be running a fill script.
    // Its `prompter://` answer can never arrive, so the placement is dropped
    // now rather than left to time out.
    panes.abandon_request(provider);

    webview.navigate(target).map_err(|error| {
        operation_failed(format!(
            "Could not open a new {} chat: {error}",
            config.display_name
        ))
    })?;

    info!(
        target: "prompter::provider",
        "event=new_chat_navigated provider={} custom_url={}",
        config.id,
        url.is_some()
    );
    Ok(())
}

fn provider_fill_script(
    provider: Provider,
    request_id: &str,
    prompt: &str,
    new_chat: Option<NewChatScriptInput<'_>>,
) -> Result<String, ProviderCommandError> {
    if !is_valid_request_id(request_id) {
        return Err(ProviderCommandError::new(
            ProviderErrorCode::InvalidRequest,
            "The prompt request identifier is invalid.",
        ));
    }
    let config = provider.config();
    let input = FillScriptInput {
        provider: config.id,
        request_id,
        display_name: config.display_name,
        selectors: config.editor_selectors,
        expected_host: config.expected_fill_host,
        prompt,
        new_chat,
    };
    let input_json = serde_json::to_string(&input).map_err(|error| {
        operation_failed(format!("Could not prepare the provider prompt: {error}"))
    })?;

    Ok(format!("void ({FILL_PROMPT_SOURCE})({input_json});"))
}

#[cfg(test)]
mod tests {
    use super::{
        provider_fill_script, NewChatMatcher, NewChatRequest, NewChatScriptInput, Provider,
    };
    use crate::contract;

    #[test]
    fn a_new_chat_request_from_the_frontend_is_read_as_agreed() {
        let call = contract::entry("commands", "place_prompt");
        let request: NewChatRequest = serde_json::from_value(call["newChat"].clone())
            .expect("the frontend's request should be readable");

        assert_eq!(
            serde_json::json!({ "matcher": request.matcher }),
            call["newChat"]
        );
    }

    fn new_chat_input(provider: Provider, matcher: Option<&NewChatMatcher>) -> NewChatScriptInput {
        let config = provider.config();
        NewChatScriptInput {
            selectors: config.new_chat_selectors,
            labels: config.new_chat_labels,
            fresh_paths: config.fresh_chat_paths,
            matcher,
        }
    }

    #[test]
    fn fill_script_escapes_input_and_never_submits() {
        let script = provider_fill_script(
            Provider::Chatgpt,
            "request-1",
            "A quote: \"hello\"\nA slash: \\",
            None,
        )
        .unwrap();

        assert!(script.contains("#prompt-textarea"));
        assert!(script.contains("request-1"));
        assert!(script.contains("\\\"hello\\\""));
        assert!(script.contains("\\nA slash: \\\\"));
        assert!(!script.contains("requestSubmit"));
        assert!(!script.contains(".submit("));
        assert!(!script.contains("KeyboardEvent"));
        assert!(!script.contains("send-button"));
    }

    #[test]
    fn fill_script_rejects_invalid_request_ids() {
        assert!(provider_fill_script(Provider::Chatgpt, "", "prompt", None).is_err());
        assert!(provider_fill_script(Provider::Chatgpt, "bad\nid", "prompt", None).is_err());
    }

    /// Placement without a reset must not carry any new-chat instructions into
    /// the page: an accidental `newChat` payload would clear a conversation the
    /// user meant to continue.
    #[test]
    fn fill_script_omits_the_reset_step_unless_it_was_requested() {
        let script = provider_fill_script(Provider::Chatgpt, "request-1", "prompt", None).unwrap();
        assert!(script.contains("\"newChat\":null"));
        assert!(!script.contains("create-new-chat-button"));
    }

    #[test]
    fn fill_script_carries_reset_signals_as_data_not_code() {
        let matcher = NewChatMatcher {
            test_id: Some("create-new-chat-button".into()),
            label: Some("New chat".into()),
            href: Some("/".into()),
            attributes: Vec::new(),
        };
        let script = provider_fill_script(
            Provider::Chatgpt,
            "request-1",
            "prompt",
            Some(new_chat_input(Provider::Chatgpt, Some(&matcher))),
        )
        .unwrap();

        // The matcher travels inside the JSON argument, so a value containing
        // markup or quotes can never become script text.
        assert!(script.contains("\"testId\":\"create-new-chat-button\""));
        assert!(script.contains("\"freshPaths\":[\"/\"]"));
        assert!(script.contains("\"labels\":[\"new chat\"]"));

        // A matcher that tries to break out of its own string literal must
        // survive as an inert value. The script is `void (SOURCE)(JSON);`, and
        // JSON never contains `)(`, so the last one is the argument boundary.
        let hostile_label = "\");alert(1);//";
        let hostile = NewChatMatcher {
            label: Some(hostile_label.into()),
            ..NewChatMatcher::default()
        };
        let escaped = provider_fill_script(
            Provider::Gemini,
            "request-2",
            "prompt",
            Some(new_chat_input(Provider::Gemini, Some(&hostile))),
        )
        .unwrap();

        let argument = escaped
            .rsplit_once(")(")
            .expect("the script passes its input as one argument")
            .1
            .strip_suffix(");")
            .expect("the script call is terminated");
        let parsed: serde_json::Value =
            serde_json::from_str(argument).expect("the argument must be valid JSON");
        assert_eq!(parsed["newChat"]["matcher"]["label"], hostile_label);
    }
}
