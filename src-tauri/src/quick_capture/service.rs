use std::time::Duration;

use super::model::{CaptureErrorCode, CaptureWarningCode};
use crate::prompt::MAX_PROMPT_BYTES;

pub(crate) const MAX_CAPTURE_BYTES: usize = MAX_PROMPT_BYTES;
pub(crate) const CLIPBOARD_CHANGE_TIMEOUT: Duration = Duration::from_millis(1_500);
pub(crate) const SHORTCUT_RELEASE_TIMEOUT: Duration = Duration::from_millis(1_000);

pub(crate) trait ClipboardSnapshot {
    fn change_count(&self) -> isize;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BackendFailure {
    ClipboardUnavailable,
    ClipboardChanged,
    ClipboardTooLarge,
    SelectionTooLarge,
    ShortcutKeysHeld,
    CopyFailed,
    CopyTimedOut,
    NoText,
    RestoreFailed,
    AccessibilityDenied,
    AppNotResponding,
}

/// The two macOS grants Quick Capture needs. They live in the same System
/// Settings pane but are recorded independently, so they are reported and
/// requested independently too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CapturePermissions {
    /// Allows synthesizing the ⌘C keystroke.
    pub(crate) post_event: bool,
    /// Allows reading the focused control, which every capture guards against.
    pub(crate) accessibility: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RestoreDisposition {
    Restored,
    SkippedExternalChange,
}

pub(crate) trait CaptureBackend {
    type Snapshot: ClipboardSnapshot;

    fn permissions(&self) -> CapturePermissions;
    fn wait_for_shortcut_release(&self, timeout: Duration) -> Result<(), BackendFailure>;
    fn read_selected_text(&self) -> Result<Option<String>, BackendFailure>;
    fn snapshot_clipboard(&self) -> Result<Self::Snapshot, BackendFailure>;
    fn validate_capture_target(
        &self,
        snapshot: &Self::Snapshot,
        expected_change_count: isize,
    ) -> Result<(), BackendFailure>;
    fn copy_current_selection(&self) -> Result<(), BackendFailure>;
    fn wait_for_clipboard_change(
        &self,
        initial_change_count: isize,
        timeout: Duration,
    ) -> Result<isize, BackendFailure>;
    fn read_clipboard_text(&self, expected_change_count: isize) -> Result<String, BackendFailure>;
    fn restore_clipboard_if_unchanged(
        &self,
        snapshot: Self::Snapshot,
        expected_change_count: isize,
    ) -> Result<RestoreDisposition, BackendFailure>;
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CapturedSelection {
    pub(crate) text: String,
    pub(crate) warning: Option<CaptureWarningCode>,
}

pub(crate) fn capture_selection<B: CaptureBackend>(
    backend: &B,
) -> Result<CapturedSelection, CaptureErrorCode> {
    let permissions = backend.permissions();
    if !permissions.post_event {
        return Err(CaptureErrorCode::PermissionRequired);
    }
    if !permissions.accessibility {
        return Err(CaptureErrorCode::AccessibilityPermissionRequired);
    }

    backend
        .wait_for_shortcut_release(SHORTCUT_RELEASE_TIMEOUT)
        .map_err(map_backend_failure)?;

    // Some editors publish an empty selection although text is selected. VS Code
    // does so for long selections. Only a copy can tell, so an empty answer
    // counts as none.
    let selected_text = backend
        .read_selected_text()
        .map_err(map_backend_failure)?
        .filter(|text| !text.is_empty());
    if let Some(text) = selected_text {
        return validate_text(text).map(|text| CapturedSelection {
            text,
            warning: None,
        });
    }

    let snapshot = backend.snapshot_clipboard().map_err(map_backend_failure)?;
    let initial_change_count = snapshot.change_count();

    backend
        .validate_capture_target(&snapshot, initial_change_count)
        .map_err(map_backend_failure)?;
    backend
        .copy_current_selection()
        .map_err(map_backend_failure)?;
    let captured_change_count = backend
        .wait_for_clipboard_change(initial_change_count, CLIPBOARD_CHANGE_TIMEOUT)
        .map_err(map_backend_failure)?;

    let text_result = backend
        .validate_capture_target(&snapshot, captured_change_count)
        .and_then(|_| backend.read_clipboard_text(captured_change_count))
        .map_err(map_backend_failure)
        .and_then(validate_text);
    let restore_result = backend.restore_clipboard_if_unchanged(snapshot, captured_change_count);

    match (text_result, restore_result) {
        (Ok(text), Ok(RestoreDisposition::Restored)) => Ok(CapturedSelection {
            text,
            warning: None,
        }),
        (Ok(_), Ok(RestoreDisposition::SkippedExternalChange)) => {
            Err(CaptureErrorCode::ClipboardChanged)
        }
        (Ok(text), Err(_)) => Ok(CapturedSelection {
            text,
            warning: Some(CaptureWarningCode::ClipboardRestoreFailed),
        }),
        // A permission failure explains both halves at once and is the only
        // one the user can act on, so it outranks the generic clipboard report.
        (Err(error @ CaptureErrorCode::AccessibilityPermissionRequired), Err(_)) => Err(error),
        (Err(_), Err(_)) => Err(CaptureErrorCode::ClipboardUnavailable),
        (Err(_), Ok(RestoreDisposition::SkippedExternalChange)) => {
            Err(CaptureErrorCode::ClipboardChanged)
        }
        (Err(error), Ok(RestoreDisposition::Restored)) => Err(error),
    }
}

pub(crate) fn validate_text(text: String) -> Result<String, CaptureErrorCode> {
    // Some web editors keep U+FEFF in an empty line. It is as invisible as a
    // space, but Rust does not count it as one.
    if text
        .chars()
        .all(|character| character.is_whitespace() || character == '\u{feff}')
    {
        return Err(CaptureErrorCode::NoText);
    }
    if text.len() > MAX_CAPTURE_BYTES {
        return Err(CaptureErrorCode::SelectionTooLarge);
    }
    Ok(text)
}

pub(crate) fn map_backend_failure(failure: BackendFailure) -> CaptureErrorCode {
    match failure {
        BackendFailure::ClipboardUnavailable | BackendFailure::RestoreFailed => {
            CaptureErrorCode::ClipboardUnavailable
        }
        BackendFailure::ClipboardChanged => CaptureErrorCode::ClipboardChanged,
        BackendFailure::ClipboardTooLarge => CaptureErrorCode::ClipboardTooLarge,
        BackendFailure::SelectionTooLarge => CaptureErrorCode::SelectionTooLarge,
        BackendFailure::ShortcutKeysHeld => CaptureErrorCode::ShortcutKeysHeld,
        BackendFailure::CopyFailed => CaptureErrorCode::CopyFailed,
        BackendFailure::CopyTimedOut => CaptureErrorCode::CopyTimedOut,
        BackendFailure::NoText => CaptureErrorCode::NoText,
        BackendFailure::AccessibilityDenied => CaptureErrorCode::AccessibilityPermissionRequired,
        BackendFailure::AppNotResponding => CaptureErrorCode::AppNotResponding,
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::VecDeque};

    use super::*;

    #[derive(Clone, Copy, Debug)]
    struct FakeSnapshot(isize);

    impl ClipboardSnapshot for FakeSnapshot {
        fn change_count(&self) -> isize {
            self.0
        }
    }

    struct FakeBackend {
        permissions: CapturePermissions,
        release_result: Result<(), BackendFailure>,
        snapshot_result: Result<FakeSnapshot, BackendFailure>,
        copy_result: Result<(), BackendFailure>,
        wait_result: Result<isize, BackendFailure>,
        text_result: Result<String, BackendFailure>,
        restore_result: Result<RestoreDisposition, BackendFailure>,
        selected_text_result: Result<Option<String>, BackendFailure>,
        /// For the check before the copy and the one after it.
        target_results: [Result<(), BackendFailure>; 2],
        validated_change_counts: RefCell<Vec<isize>>,
        calls: RefCell<VecDeque<&'static str>>,
    }

    impl FakeBackend {
        fn success(text: &str) -> Self {
            Self {
                permissions: CapturePermissions {
                    post_event: true,
                    accessibility: true,
                },
                release_result: Ok(()),
                snapshot_result: Ok(FakeSnapshot(10)),
                copy_result: Ok(()),
                wait_result: Ok(11),
                text_result: Ok(text.into()),
                restore_result: Ok(RestoreDisposition::Restored),
                selected_text_result: Ok(None),
                target_results: [Ok(()), Ok(())],
                validated_change_counts: RefCell::new(Vec::new()),
                calls: RefCell::new(VecDeque::new()),
            }
        }

        fn calls(&self) -> Vec<&'static str> {
            self.calls.borrow().iter().copied().collect()
        }
    }

    impl CaptureBackend for FakeBackend {
        type Snapshot = FakeSnapshot;

        fn permissions(&self) -> CapturePermissions {
            self.calls.borrow_mut().push_back("permission");
            self.permissions
        }

        fn wait_for_shortcut_release(&self, _timeout: Duration) -> Result<(), BackendFailure> {
            self.calls.borrow_mut().push_back("release");
            self.release_result
        }

        fn read_selected_text(&self) -> Result<Option<String>, BackendFailure> {
            self.calls.borrow_mut().push_back("selected");
            self.selected_text_result.clone()
        }

        fn snapshot_clipboard(&self) -> Result<Self::Snapshot, BackendFailure> {
            self.calls.borrow_mut().push_back("snapshot");
            self.snapshot_result
        }

        fn validate_capture_target(
            &self,
            _snapshot: &Self::Snapshot,
            expected_change_count: isize,
        ) -> Result<(), BackendFailure> {
            self.calls.borrow_mut().push_back("target");
            let mut change_counts = self.validated_change_counts.borrow_mut();
            change_counts.push(expected_change_count);
            self.target_results[change_counts.len() - 1]
        }

        fn copy_current_selection(&self) -> Result<(), BackendFailure> {
            self.calls.borrow_mut().push_back("copy");
            self.copy_result
        }

        fn wait_for_clipboard_change(
            &self,
            _initial_change_count: isize,
            _timeout: Duration,
        ) -> Result<isize, BackendFailure> {
            self.calls.borrow_mut().push_back("wait");
            self.wait_result
        }

        fn read_clipboard_text(
            &self,
            _expected_change_count: isize,
        ) -> Result<String, BackendFailure> {
            self.calls.borrow_mut().push_back("read");
            self.text_result.clone()
        }

        fn restore_clipboard_if_unchanged(
            &self,
            _snapshot: Self::Snapshot,
            _expected_change_count: isize,
        ) -> Result<RestoreDisposition, BackendFailure> {
            self.calls.borrow_mut().push_back("restore");
            self.restore_result
        }
    }

    #[test]
    fn denied_permission_never_touches_the_clipboard() {
        let mut backend = FakeBackend::success("text");
        backend.permissions.post_event = false;

        assert_eq!(
            capture_selection(&backend),
            Err(CaptureErrorCode::PermissionRequired)
        );
        assert_eq!(backend.calls(), vec!["permission"]);
    }

    #[test]
    fn missing_accessibility_trust_is_reported_as_its_own_permission() {
        let mut backend = FakeBackend::success("text");
        backend.permissions.accessibility = false;

        assert_eq!(
            capture_selection(&backend),
            Err(CaptureErrorCode::AccessibilityPermissionRequired)
        );
        assert_eq!(backend.calls(), vec!["permission"]);
    }

    #[test]
    fn accessibility_denial_mid_capture_is_never_reported_as_a_clipboard_fault() {
        let mut backend = FakeBackend::success("text");
        backend.snapshot_result = Err(BackendFailure::AccessibilityDenied);

        assert_eq!(
            capture_selection(&backend),
            Err(CaptureErrorCode::AccessibilityPermissionRequired)
        );
    }

    #[test]
    fn successful_capture_is_exact_and_restores_in_order() {
        let backend = FakeBackend::success("Line one\n✨ Line two");

        let captured = capture_selection(&backend).expect("capture should succeed");

        assert_eq!(captured.text, "Line one\n✨ Line two");
        assert_eq!(captured.warning, None);
        assert_eq!(*backend.validated_change_counts.borrow(), vec![10, 11]);
        assert_eq!(
            backend.calls(),
            vec![
                "permission",
                "release",
                "selected",
                "snapshot",
                "target",
                "copy",
                "wait",
                "target",
                "read",
                "restore"
            ]
        );
    }

    #[test]
    fn nothing_is_copied_once_the_target_has_changed() {
        let mut backend = FakeBackend::success("text");
        backend.target_results[0] = Err(BackendFailure::ClipboardChanged);

        assert_eq!(
            capture_selection(&backend),
            Err(CaptureErrorCode::ClipboardChanged)
        );
        assert_eq!(
            backend.calls(),
            vec!["permission", "release", "selected", "snapshot", "target"]
        );
    }

    #[test]
    fn a_copy_is_undone_unread_if_the_target_cannot_be_checked_again() {
        let mut backend = FakeBackend::success("text");
        backend.target_results[1] = Err(BackendFailure::AppNotResponding);

        assert_eq!(
            capture_selection(&backend),
            Err(CaptureErrorCode::AppNotResponding)
        );
        assert_eq!(
            backend.calls(),
            vec![
                "permission",
                "release",
                "selected",
                "snapshot",
                "target",
                "copy",
                "wait",
                "target",
                "restore"
            ]
        );
    }

    #[test]
    fn blank_capture_still_restores_the_original_clipboard() {
        let backend = FakeBackend::success("   \n");

        assert_eq!(capture_selection(&backend), Err(CaptureErrorCode::NoText));
        assert_eq!(backend.calls().last(), Some(&"restore"));
    }

    #[test]
    fn oversized_capture_still_restores_the_original_clipboard() {
        let backend = FakeBackend::success(&"x".repeat(MAX_CAPTURE_BYTES + 1));

        assert_eq!(
            capture_selection(&backend),
            Err(CaptureErrorCode::SelectionTooLarge)
        );
        assert_eq!(backend.calls().last(), Some(&"restore"));
    }

    #[test]
    fn external_clipboard_change_is_not_overwritten_or_returned_as_capture() {
        let mut backend = FakeBackend::success("Captured");
        backend.restore_result = Ok(RestoreDisposition::SkippedExternalChange);

        assert_eq!(
            capture_selection(&backend),
            Err(CaptureErrorCode::ClipboardChanged)
        );
    }

    #[test]
    fn restore_failure_does_not_discard_captured_text() {
        let mut backend = FakeBackend::success("Captured");
        backend.restore_result = Err(BackendFailure::RestoreFailed);

        let captured = capture_selection(&backend).expect("capture should succeed");

        assert_eq!(captured.text, "Captured");
        assert_eq!(
            captured.warning,
            Some(CaptureWarningCode::ClipboardRestoreFailed)
        );
    }

    #[test]
    fn timeout_never_reads_stale_clipboard_text() {
        let mut backend = FakeBackend::success("Old clipboard text");
        backend.wait_result = Err(BackendFailure::CopyTimedOut);

        assert_eq!(
            capture_selection(&backend),
            Err(CaptureErrorCode::CopyTimedOut)
        );
        assert_eq!(
            backend.calls(),
            vec![
                "permission",
                "release",
                "selected",
                "snapshot",
                "target",
                "copy",
                "wait"
            ]
        );
    }

    #[test]
    fn accessibility_selection_avoids_the_clipboard_transaction() {
        let mut backend = FakeBackend::success("clipboard fallback");
        backend.selected_text_result = Ok(Some("Direct selection".into()));

        let captured = capture_selection(&backend).expect("capture should succeed");

        assert_eq!(captured.text, "Direct selection");
        assert_eq!(backend.calls(), vec!["permission", "release", "selected"]);
    }

    #[test]
    fn an_empty_accessibility_selection_falls_back_to_the_clipboard() {
        let mut backend = FakeBackend::success("A long selection in an editor");
        backend.selected_text_result = Ok(Some(String::new()));

        let captured = capture_selection(&backend).expect("capture should succeed");

        assert_eq!(captured.text, "A long selection in an editor");
        assert_eq!(backend.calls().last(), Some(&"restore"));
    }

    #[test]
    fn a_blank_accessibility_selection_is_final() {
        let mut backend = FakeBackend::success("clipboard fallback");
        backend.selected_text_result = Ok(Some(" \n".into()));

        assert_eq!(capture_selection(&backend), Err(CaptureErrorCode::NoText));
        assert_eq!(backend.calls(), vec!["permission", "release", "selected"]);
    }

    #[test]
    fn an_app_that_does_not_answer_is_not_asked_to_copy() {
        let mut backend = FakeBackend::success("text");
        backend.selected_text_result = Err(BackendFailure::AppNotResponding);

        assert_eq!(
            capture_selection(&backend),
            Err(CaptureErrorCode::AppNotResponding)
        );
        assert_eq!(backend.calls(), vec!["permission", "release", "selected"]);
    }

    #[test]
    fn text_is_blank_when_nothing_in_it_is_visible() {
        for blank in ["", " \n\t", "\u{a0}", "\u{feff}", "\n\u{feff}\n"] {
            assert_eq!(
                validate_text(blank.into()),
                Err(CaptureErrorCode::NoText),
                "{blank:?}"
            );
        }
        assert_eq!(
            validate_text("\u{feff}Text".into()),
            Ok("\u{feff}Text".into())
        );
    }

    #[test]
    fn unsafe_snapshot_aborts_before_copy() {
        let mut backend = FakeBackend::success("text");
        backend.snapshot_result = Err(BackendFailure::ClipboardUnavailable);

        assert_eq!(
            capture_selection(&backend),
            Err(CaptureErrorCode::ClipboardUnavailable)
        );
        assert_eq!(
            backend.calls(),
            vec!["permission", "release", "selected", "snapshot"]
        );
    }
}
