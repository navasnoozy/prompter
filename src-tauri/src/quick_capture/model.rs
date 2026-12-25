use serde::Serialize;

pub(crate) const CONTRACT_VERSION: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PermissionState {
    Granted,
    Required,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ShortcutRegistrationState {
    Registered,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CaptureErrorCode {
    PermissionRequired,
    AccessibilityPermissionRequired,
    InvalidRequest,
    ClipboardUnavailable,
    ClipboardChanged,
    ClipboardTooLarge,
    ShortcutKeysHeld,
    ShortcutInvalid,
    ShortcutUnavailable,
    AppNotResponding,
    CopyFailed,
    CopyTimedOut,
    NoText,
    SelectionTooLarge,
    Internal,
}

impl CaptureErrorCode {
    pub(crate) fn user_message(self) -> &'static str {
        match self {
            Self::PermissionRequired => {
                "Quick Capture needs macOS permission before it can copy selected text."
            }
            Self::AccessibilityPermissionRequired => {
                "Quick Capture needs Accessibility permission to read your selection. Enable Prompter under Privacy & Security → Accessibility, then relaunch Prompter."
            }
            Self::InvalidRequest => "The Quick Capture request was invalid.",
            Self::ClipboardUnavailable => {
                "Prompter could not safely access the clipboard. Please try again."
            }
            Self::ClipboardChanged => {
                "The clipboard changed during capture, so Prompter stopped rather than use the wrong text. Please try again."
            }
            Self::ClipboardTooLarge => {
                "Quick Capture cannot safely preserve the current clipboard because it is too large."
            }
            // The shortcut is user-configurable, so these read without naming
            // a specific key combination.
            Self::ShortcutKeysHeld => {
                "Release the shortcut keys, then press the Quick Capture shortcut again."
            }
            Self::ShortcutInvalid => {
                "That key combination cannot be used. Hold ⌘, ⌥, or ⌃ together with another key."
            }
            Self::ShortcutUnavailable => {
                "macOS did not accept that shortcut. Choose a different combination."
            }
            Self::AppNotResponding => {
                "The other app is busy and did not answer. Wait a moment, then use the Quick Capture shortcut again."
            }
            Self::CopyFailed => "Prompter could not copy the selected text.",
            Self::CopyTimedOut => {
                "Nothing was copied. Select some text, then use the Quick Capture shortcut again."
            }
            Self::NoText => "The selected content was not readable as text.",
            Self::SelectionTooLarge => {
                "The selected text is too large. Select less text and try again."
            }
            Self::Internal => "Quick Capture could not finish. Please try again.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CaptureWarningCode {
    ClipboardRestoreFailed,
    WindowUnavailable,
}

impl CaptureWarningCode {
    pub(crate) fn user_message(self) -> &'static str {
        match self {
            Self::ClipboardRestoreFailed => {
                "Text captured, but Prompter could not restore the previous clipboard."
            }
            Self::WindowUnavailable => {
                "Text captured, but Prompter could not bring its window forward."
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShortcutDescriptor {
    /// Canonical accelerator, as normalized by the shortcut module.
    pub(crate) accelerator: String,
    pub(crate) display: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QuickCaptureStatus {
    pub(crate) version: u8,
    pub(crate) shortcut: ShortcutDescriptor,
    pub(crate) registration: ShortcutRegistrationState,
    /// Permission to synthesize the ⌘C keystroke.
    pub(crate) permission: PermissionState,
    /// Accessibility trust, granted separately from `permission`.
    pub(crate) accessibility: PermissionState,
}

impl QuickCaptureStatus {
    pub(crate) fn new(
        shortcut: ShortcutDescriptor,
        registration: ShortcutRegistrationState,
        permission: PermissionState,
        accessibility: PermissionState,
    ) -> Self {
        Self {
            version: CONTRACT_VERSION,
            shortcut,
            registration,
            permission,
            accessibility,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CaptureWarning {
    pub(crate) code: CaptureWarningCode,
    pub(crate) message: String,
}

impl From<CaptureWarningCode> for CaptureWarning {
    fn from(code: CaptureWarningCode) -> Self {
        Self {
            code,
            message: code.user_message().to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum CaptureOutcome {
    Success {
        version: u8,
        request_id: String,
        text: String,
        warnings: Vec<CaptureWarning>,
        duration_ms: u64,
    },
    Failure {
        version: u8,
        request_id: String,
        code: CaptureErrorCode,
        message: String,
        permission: PermissionState,
        accessibility: PermissionState,
        duration_ms: u64,
    },
}

impl CaptureOutcome {
    pub(crate) fn request_id(&self) -> &str {
        match self {
            Self::Success { request_id, .. } | Self::Failure { request_id, .. } => request_id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CaptureReadyEvent {
    pub(crate) version: u8,
    pub(crate) request_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ClipboardTextPayload {
    pub(crate) version: u8,
    pub(crate) text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CaptureCommandError {
    pub(crate) version: u8,
    pub(crate) code: CaptureErrorCode,
    pub(crate) message: String,
}

impl CaptureCommandError {
    pub(crate) fn new(code: CaptureErrorCode) -> Self {
        Self {
            version: CONTRACT_VERSION,
            code,
            message: code.user_message().to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::contract::{self, every_variant};

    #[test]
    fn the_frontend_knows_every_state_and_code() {
        assert_eq!(
            json!(every_variant!(PermissionState { Granted, Required })),
            contract::entry("values", "permission")
        );
        assert_eq!(
            json!(every_variant!(ShortcutRegistrationState {
                Registered,
                Unavailable,
            })),
            contract::entry("values", "shortcutRegistration")
        );
        assert_eq!(
            json!(every_variant!(CaptureErrorCode {
                PermissionRequired,
                AccessibilityPermissionRequired,
                InvalidRequest,
                ClipboardUnavailable,
                ClipboardChanged,
                ClipboardTooLarge,
                ShortcutKeysHeld,
                ShortcutInvalid,
                ShortcutUnavailable,
                AppNotResponding,
                CopyFailed,
                CopyTimedOut,
                NoText,
                SelectionTooLarge,
                Internal,
            })),
            contract::entry("values", "captureErrorCode")
        );
        assert_eq!(
            json!(every_variant!(CaptureWarningCode {
                ClipboardRestoreFailed,
                WindowUnavailable,
            })),
            contract::entry("values", "captureWarningCode")
        );
    }

    #[test]
    fn a_capture_reaches_the_frontend_as_agreed() {
        let success = CaptureOutcome::Success {
            version: CONTRACT_VERSION,
            request_id: "capture-1".into(),
            text: "First line\nSecond line".into(),
            warnings: vec![CaptureWarning {
                code: CaptureWarningCode::ClipboardRestoreFailed,
                message: "A message for the user.".into(),
            }],
            duration_ms: 75,
        };
        let failure = CaptureOutcome::Failure {
            version: CONTRACT_VERSION,
            request_id: "capture-2".into(),
            code: CaptureErrorCode::NoText,
            message: "A message for the user.".into(),
            permission: PermissionState::Granted,
            accessibility: PermissionState::Required,
            duration_ms: 12,
        };

        assert_eq!(json!(success), contract::entry("replies", "captureSuccess"));
        assert_eq!(json!(failure), contract::entry("replies", "captureFailure"));
    }

    #[test]
    fn clipboard_text_and_errors_reach_the_frontend_as_agreed() {
        assert_eq!(
            json!(ClipboardTextPayload {
                version: CONTRACT_VERSION,
                text: "Copied text".into(),
            }),
            contract::entry("replies", "clipboardText")
        );
        assert_eq!(
            json!(CaptureCommandError {
                version: CONTRACT_VERSION,
                code: CaptureErrorCode::ShortcutUnavailable,
                message: "A message for the user.".into(),
            }),
            contract::entry("errors", "quickCapture")
        );
    }

    #[test]
    fn shortcut_rejection_messages_never_name_a_fixed_key_combination() {
        // The shortcut is configurable, so guidance that hardcodes one would
        // be wrong for every user who changed it.
        for code in [
            CaptureErrorCode::ShortcutKeysHeld,
            CaptureErrorCode::AppNotResponding,
            CaptureErrorCode::CopyTimedOut,
        ] {
            let message = code.user_message();
            for glyph in ["⌘", "⇧", "⌃", "⌥"] {
                assert!(
                    !message.contains(glyph),
                    "{code:?} names {glyph}, which is wrong once the user rebinds the shortcut"
                );
            }
        }
    }
}
