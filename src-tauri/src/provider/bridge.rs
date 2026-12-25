use std::collections::HashMap;

use log::{error, warn};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Url};

use super::{
    config::Provider,
    error::{ProviderErrorCode, PROVIDER_CONTRACT_VERSION},
    panes::ProviderPanes,
};
use crate::MAIN_WINDOW_LABEL;

pub(super) const MAX_REQUEST_ID_LENGTH: usize = 128;
const MAX_BRIDGE_MESSAGE_LENGTH: usize = 600;
const PROMPT_FILLED_EVENT: &str = "prompter://prompt-filled";
const PROVIDER_ERROR_EVENT: &str = "prompter://provider-error";

/// Request identifiers connect a placement with the `prompter://` address that
/// the provider page answers with, so they have to fit into one.
pub(super) fn is_valid_request_id(request_id: &str) -> bool {
    !request_id.is_empty()
        && request_id.len() <= MAX_REQUEST_ID_LENGTH
        && !request_id.chars().any(char::is_control)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProviderFilledPayload {
    version: u8,
    provider: Provider,
    request_id: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProviderErrorPayload {
    version: u8,
    provider: Provider,
    request_id: String,
    code: ProviderErrorCode,
    message: String,
}

#[derive(Debug, PartialEq)]
pub(super) enum BridgeEventKind {
    Filled,
    Error {
        code: ProviderErrorCode,
        message: String,
    },
}

#[derive(Debug, PartialEq)]
pub(super) struct BridgeEvent {
    provider: Provider,
    request_id: String,
    kind: BridgeEventKind,
}

/// The reasons are fixed texts. They are logged, and whatever else is known here
/// was chosen by the page.
pub(super) fn parse_bridge_event(
    url: &Url,
    expected_provider: Provider,
) -> Result<BridgeEvent, &'static str> {
    if url.scheme() != "prompter" {
        return Err("Unexpected provider bridge scheme.");
    }

    let event_name = url
        .host_str()
        .ok_or("The provider bridge event is missing.")?;
    let values: HashMap<String, String> = url.query_pairs().into_owned().collect();
    let provider = values
        .get("provider")
        .ok_or("The provider bridge response is missing its provider.")?
        .parse::<Provider>()?;
    if provider != expected_provider {
        return Err("The provider bridge response does not match the active provider.");
    }

    let request_id = values
        .get("requestId")
        .ok_or("The provider bridge response is missing its request.")?;
    if !is_valid_request_id(request_id) {
        return Err("The prompt request identifier is invalid.");
    }

    let kind = match event_name {
        "filled" => BridgeEventKind::Filled,
        "error" => {
            let code = values
                .get("code")
                .and_then(|code| ProviderErrorCode::from_bridge_value(code))
                .ok_or("The provider bridge error code is invalid.")?;
            let message = values
                .get("message")
                .filter(|message| !message.trim().is_empty())
                .map(|message| message.chars().take(MAX_BRIDGE_MESSAGE_LENGTH).collect())
                .unwrap_or_else(|| "The provider connection failed.".into());
            BridgeEventKind::Error { code, message }
        }
        _ => return Err("Unknown provider bridge event."),
    };

    Ok(BridgeEvent {
        provider,
        request_id: request_id.to_string(),
        kind,
    })
}

pub(super) fn handle_provider_bridge_url(app: &AppHandle, expected_provider: Provider, url: &Url) {
    let event = match parse_bridge_event(url, expected_provider) {
        Ok(event) => event,
        Err(error) => {
            warn!(
                target: "prompter::provider",
                "event=bridge_response_invalid reason={error}"
            );
            return;
        }
    };

    let panes = app.state::<ProviderPanes>();
    if !panes.end_request(event.provider, &event.request_id) {
        warn!(
            target: "prompter::provider",
            "event=bridge_response_stale provider={}",
            event.provider.config().id
        );
        return;
    }

    let result = match event.kind {
        BridgeEventKind::Filled => app.emit_to(
            MAIN_WINDOW_LABEL,
            PROMPT_FILLED_EVENT,
            ProviderFilledPayload {
                version: PROVIDER_CONTRACT_VERSION,
                provider: event.provider,
                request_id: event.request_id,
            },
        ),
        BridgeEventKind::Error { code, message } => app.emit_to(
            MAIN_WINDOW_LABEL,
            PROVIDER_ERROR_EVENT,
            ProviderErrorPayload {
                version: PROVIDER_CONTRACT_VERSION,
                provider: event.provider,
                request_id: event.request_id,
                code,
                message,
            },
        ),
    };

    if let Err(error) = result {
        error!(
            target: "prompter::provider",
            "event=bridge_response_delivery_failed reason={error}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract;

    #[test]
    fn the_result_of_a_placement_reaches_the_frontend_as_agreed() {
        assert_eq!(
            serde_json::json!(ProviderFilledPayload {
                version: PROVIDER_CONTRACT_VERSION,
                provider: Provider::Chatgpt,
                request_id: "request-1".into(),
            }),
            contract::entry("events", PROMPT_FILLED_EVENT)
        );
        assert_eq!(
            serde_json::json!(ProviderErrorPayload {
                version: PROVIDER_CONTRACT_VERSION,
                provider: Provider::Gemini,
                request_id: "request-2".into(),
                code: ProviderErrorCode::EditorNotFound,
                message: "A message for the user.".into(),
            }),
            contract::entry("events", PROVIDER_ERROR_EVENT)
        );
    }

    #[test]
    fn bridge_validation_checks_provider_request_and_event() {
        let url =
            Url::parse("prompter://filled?provider=chatgpt&requestId=request-1&message=ignored")
                .unwrap();
        assert_eq!(
            parse_bridge_event(&url, Provider::Chatgpt).unwrap(),
            BridgeEvent {
                provider: Provider::Chatgpt,
                request_id: "request-1".into(),
                kind: BridgeEventKind::Filled,
            }
        );
        assert!(parse_bridge_event(&url, Provider::Gemini).is_err());

        let missing_request =
            Url::parse("prompter://filled?provider=chatgpt").expect("URL should parse");
        assert!(parse_bridge_event(&missing_request, Provider::Chatgpt).is_err());

        let unknown =
            Url::parse("prompter://unknown?provider=chatgpt&requestId=request-1").unwrap();
        assert!(parse_bridge_event(&unknown, Provider::Chatgpt).is_err());
    }

    #[test]
    fn request_id_validation_rejects_empty_oversized_and_control_ids() {
        assert!(is_valid_request_id("request-1"));
        assert!(!is_valid_request_id(""));
        assert!(!is_valid_request_id(&"x".repeat(MAX_REQUEST_ID_LENGTH + 1)));
        assert!(!is_valid_request_id("bad\nid"));
    }

    #[test]
    fn bridge_errors_require_a_stable_allowlisted_code() {
        let valid = Url::parse(
            "prompter://error?provider=chatgpt&requestId=request-1&code=editor_not_found&message=Missing",
        )
        .unwrap();
        assert!(matches!(
            parse_bridge_event(&valid, Provider::Chatgpt).unwrap().kind,
            BridgeEventKind::Error {
                code: ProviderErrorCode::EditorNotFound,
                ..
            }
        ));

        let unknown = Url::parse(
            "prompter://error?provider=chatgpt&requestId=request-1&code=unknown&message=Missing",
        )
        .unwrap();
        assert!(parse_bridge_event(&unknown, Provider::Chatgpt).is_err());
    }
}
