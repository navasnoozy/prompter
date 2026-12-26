use serde::Serialize;

pub(crate) const PROVIDER_CONTRACT_VERSION: u8 = 1;

/// Stable machine-readable codes for provider command failures. The frontend
/// branches on `code`; `message` is ready-to-display user copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProviderErrorCode {
    WindowMissing,
    WebviewMissing,
    WebviewOperationFailed,
    InvalidBounds,
    InvalidRequest,
    NavigationBlocked,
    WrongHost,
    EditorNotFound,
    EditorUpdateFailed,
    /// The provider's own "New chat" control could not be identified in the
    /// page. Recoverable: the caller falls back to a navigation-based reset.
    NewChatUnavailable,
    MissingInstruction,
    MissingText,
    PromptTooLarge,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProviderCommandError {
    pub(crate) version: u8,
    pub(crate) code: ProviderErrorCode,
    pub(crate) message: String,
}

impl ProviderCommandError {
    pub(crate) fn new(code: ProviderErrorCode, message: impl Into<String>) -> Self {
        Self {
            version: PROVIDER_CONTRACT_VERSION,
            code,
            message: message.into(),
        }
    }
}

pub(super) fn operation_failed(message: impl Into<String>) -> ProviderCommandError {
    ProviderCommandError::new(ProviderErrorCode::WebviewOperationFailed, message)
}

impl ProviderErrorCode {
    pub(crate) fn from_bridge_value(value: &str) -> Option<Self> {
        match value {
            "wrong_host" => Some(Self::WrongHost),
            "editor_not_found" => Some(Self::EditorNotFound),
            "editor_update_failed" => Some(Self::EditorUpdateFailed),
            "new_chat_unavailable" => Some(Self::NewChatUnavailable),
            "internal" => Some(Self::WebviewOperationFailed),
            _ => None,
        }
    }
}

impl From<crate::prompt::PromptComposeError> for ProviderCommandError {
    fn from(error: crate::prompt::PromptComposeError) -> Self {
        use crate::prompt::PromptComposeError;

        let code = match error {
            PromptComposeError::MissingInstruction => ProviderErrorCode::MissingInstruction,
            PromptComposeError::MissingText => ProviderErrorCode::MissingText,
            PromptComposeError::TooLarge => ProviderErrorCode::PromptTooLarge,
        };
        Self::new(code, error.user_message())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::json;

    use super::*;
    use crate::contract::{self, every_variant};

    #[test]
    fn a_provider_error_reaches_the_frontend_as_agreed() {
        assert_eq!(
            json!(every_variant!(ProviderErrorCode {
                WindowMissing,
                WebviewMissing,
                WebviewOperationFailed,
                InvalidBounds,
                InvalidRequest,
                NavigationBlocked,
                WrongHost,
                EditorNotFound,
                EditorUpdateFailed,
                NewChatUnavailable,
                MissingInstruction,
                MissingText,
                PromptTooLarge,
            })),
            contract::entry("values", "providerErrorCode")
        );
        assert_eq!(
            json!(ProviderCommandError::new(
                ProviderErrorCode::WrongHost,
                "A message for the user.",
            )),
            contract::entry("errors", "provider")
        );
    }

    /// Prompter ignores an answer with an unknown code, so the user would wait
    /// for the time limit and never read the message.
    #[test]
    fn every_code_of_the_page_script_is_known() {
        let mut codes: BTreeSet<&str> = include_str!("fill_prompt.js")
            .split('"')
            .filter(|text| text.contains('_'))
            .filter(|text| text.bytes().all(|c| c == b'_' || c.is_ascii_lowercase()))
            .collect();
        assert!(codes.contains("wrong_host"), "found only {codes:?}");
        // What the script sends when it names no code.
        codes.insert("internal");

        for code in codes {
            assert!(
                ProviderErrorCode::from_bridge_value(code).is_some(),
                "{code}"
            );
        }
    }

    #[test]
    fn compose_errors_map_to_stable_codes_and_messages() {
        use crate::prompt::PromptComposeError;

        let error = ProviderCommandError::from(PromptComposeError::TooLarge);
        assert_eq!(error.code, ProviderErrorCode::PromptTooLarge);
        assert_eq!(error.message, PromptComposeError::TooLarge.user_message());

        assert_eq!(
            ProviderCommandError::from(PromptComposeError::MissingInstruction).code,
            ProviderErrorCode::MissingInstruction
        );
        assert_eq!(
            ProviderCommandError::from(PromptComposeError::MissingText).code,
            ProviderErrorCode::MissingText
        );
    }
}
