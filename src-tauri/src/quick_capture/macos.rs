use std::{
    ptr, thread,
    time::{Duration, Instant},
};

use core_foundation::{
    base::{Boolean, CFIndex, CFRange, TCFType},
    string::{kCFStringEncodingUTF8, CFString, CFStringGetBytes},
};

use core_graphics::{
    event::{CGEvent, CGEventFlags, CGEventTapLocation, KeyCode},
    event_source::{CGEventSource, CGEventSourceStateID},
};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_app_kit::{
    NSPasteboard, NSPasteboardItem, NSPasteboardTypeString, NSPasteboardWriting, NSWorkspace,
};
use objc2_core_graphics::{
    CGEventFlags as NativeEventFlags, CGEventSource as NativeEventSource,
    CGEventSourceStateID as NativeEventSourceStateId, CGPreflightPostEventAccess,
    CGRequestPostEventAccess,
};
use objc2_foundation::{NSArray, NSData, NSString, NSURL};

use super::{
    accessibility::{self, AccessibilityElement},
    service::{
        BackendFailure, CaptureBackend, CapturePermissions, ClipboardSnapshot, RestoreDisposition,
        MAX_CAPTURE_BYTES,
    },
};

const POLL_INTERVAL: Duration = Duration::from_millis(20);
const MAX_CLIPBOARD_ITEMS: usize = 128;
const MAX_REPRESENTATIONS_PER_ITEM: usize = 128;
const MAX_CLIPBOARD_SNAPSHOT_BYTES: usize = 64 * 1024 * 1024;
const MAX_TYPE_IDENTIFIER_BYTES: usize = 4 * 1024;
const ACCESSIBILITY_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

#[derive(Debug, PartialEq, Eq)]
struct PasteboardRepresentation {
    type_identifier: String,
    data: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
struct PasteboardItemSnapshot {
    representations: Vec<PasteboardRepresentation>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StringConversionFailure {
    InvalidUtf8,
    TooLarge,
}

pub(crate) struct PasteboardSnapshot {
    change_count: isize,
    target: CaptureTarget,
    items: Vec<PasteboardItemSnapshot>,
}

/// What a capture is aimed at, at the best fidelity the frontmost application
/// is willing to publish.
///
/// Accessibility gives the exact focused control, which is the strongest guard
/// against pasting one app's clipboard transaction into another. Plenty of
/// applications publish no focused element at all, so capture degrades to
/// process identity there rather than failing: the synthesized ⌘C never needed
/// Accessibility, only the guard did.
enum CaptureTarget {
    FocusedElement {
        pid: i32,
        element: AccessibilityElement,
    },
    Process {
        pid: i32,
    },
}

impl CaptureTarget {
    fn resolve() -> Result<Self, BackendFailure> {
        let pid = frontmost_process_id()?;
        match AccessibilityElement::focused()? {
            Some(element) if element.process_id() == Some(pid) => {
                Ok(Self::FocusedElement { pid, element })
            }
            _ => Ok(Self::Process { pid }),
        }
    }

    fn pid(&self) -> i32 {
        match self {
            Self::FocusedElement { pid, .. } | Self::Process { pid } => *pid,
        }
    }

    /// Re-resolves the target and reports whether it is still the one the
    /// capture started against, comparing at the same fidelity it was captured
    /// with so a degraded target never silently tightens or loosens the guard.
    fn is_still_current(&self) -> Result<bool, BackendFailure> {
        if frontmost_process_id()? != self.pid() {
            return Ok(false);
        }
        let Self::FocusedElement { pid, element } = self else {
            return Ok(true);
        };
        let Some(focused_now) = AccessibilityElement::focused()? else {
            return Ok(false);
        };
        Ok(focused_now == *element && focused_now.process_id() == Some(*pid))
    }
}

impl ClipboardSnapshot for PasteboardSnapshot {
    fn change_count(&self) -> isize {
        self.change_count
    }
}

pub(crate) struct MacCaptureBackend;

impl MacCaptureBackend {
    /// Quick Capture depends on two macOS grants that are recorded separately
    /// even though System Settings shows them in one pane: posting the ⌘C
    /// keystroke needs post-event access, while reading the focused control
    /// needs Accessibility trust. Reporting only the first is what let the app
    /// show a green permission row while every capture failed.
    pub(crate) fn permission_state() -> CapturePermissions {
        CapturePermissions {
            post_event: CGPreflightPostEventAccess(),
            accessibility: accessibility::is_trusted(),
        }
    }

    pub(crate) fn request_permission() -> CapturePermissions {
        let current = Self::permission_state();
        if !current.post_event {
            let _ = CGRequestPostEventAccess();
        }
        if !current.accessibility {
            accessibility::request_trust();
        }
        Self::permission_state()
    }

    pub(crate) fn read_current_text() -> Result<String, BackendFailure> {
        read_general_pasteboard_text(None)
    }

    pub(crate) fn open_accessibility_settings() -> Result<(), BackendFailure> {
        let value = NSString::from_str(ACCESSIBILITY_SETTINGS_URL);
        let url = NSURL::URLWithString(&value).ok_or(BackendFailure::CopyFailed)?;

        if NSWorkspace::sharedWorkspace().openURL(&url) {
            Ok(())
        } else {
            Err(BackendFailure::CopyFailed)
        }
    }
}

impl CaptureBackend for MacCaptureBackend {
    type Snapshot = PasteboardSnapshot;

    fn permissions(&self) -> CapturePermissions {
        Self::permission_state()
    }

    fn wait_for_shortcut_release(&self, timeout: Duration) -> Result<(), BackendFailure> {
        let deadline = Instant::now() + timeout;

        loop {
            let flags = NativeEventSource::flags_state(NativeEventSourceStateId::HIDSystemState);
            if !holds_shortcut_modifier(flags) {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(BackendFailure::ShortcutKeysHeld);
            }
            thread::sleep(POLL_INTERVAL);
        }
    }

    fn read_selected_text(&self) -> Result<Option<String>, BackendFailure> {
        read_accessibility_selected_text()
    }

    fn snapshot_clipboard(&self) -> Result<Self::Snapshot, BackendFailure> {
        snapshot_general_pasteboard()
    }

    fn validate_capture_target(
        &self,
        snapshot: &Self::Snapshot,
        expected_change_count: isize,
    ) -> Result<(), BackendFailure> {
        // The clipboard comes last. Asking the other app takes time, and what is
        // copied meanwhile must not be taken for the selection.
        if !snapshot.target.is_still_current()?
            || NSPasteboard::generalPasteboard().changeCount() != expected_change_count
        {
            return Err(BackendFailure::ClipboardChanged);
        }
        Ok(())
    }

    /// Presses ⌘C the way `CGEvent.h` asks for. ⌘ is pressed and released like
    /// any other key, because macOS takes a modifier for held until an event
    /// comes without it. The source is not the one for hardware, which
    /// `wait_for_shortcut_release` asks what the user holds.
    fn copy_current_selection(&self) -> Result<(), BackendFailure> {
        let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState)
            .map_err(|_| BackendFailure::CopyFailed)?;
        let command = CGEventFlags::CGEventFlagCommand;
        // All events are made before the first is posted, so that a failure
        // cannot leave ⌘ pressed.
        let events = [
            (KeyCode::COMMAND, true, command),
            (KeyCode::ANSI_C, true, command),
            (KeyCode::ANSI_C, false, command),
            (KeyCode::COMMAND, false, CGEventFlags::CGEventFlagNull),
        ]
        .into_iter()
        .map(|(key, is_pressed, modifiers)| {
            let event = CGEvent::new_keyboard_event(source.clone(), key, is_pressed)?;
            event.set_flags(modifiers);
            Ok(event)
        })
        .collect::<Result<Vec<CGEvent>, ()>>()
        .map_err(|()| BackendFailure::CopyFailed)?;

        for event in events {
            event.post(CGEventTapLocation::HID);
        }
        Ok(())
    }

    fn wait_for_clipboard_change(
        &self,
        initial_change_count: isize,
        timeout: Duration,
    ) -> Result<isize, BackendFailure> {
        let deadline = Instant::now() + timeout;

        loop {
            let current_change_count = NSPasteboard::generalPasteboard().changeCount();
            if current_change_count != initial_change_count {
                return Ok(current_change_count);
            }
            if Instant::now() >= deadline {
                return Err(BackendFailure::CopyTimedOut);
            }
            thread::sleep(POLL_INTERVAL);
        }
    }

    fn read_clipboard_text(&self, expected_change_count: isize) -> Result<String, BackendFailure> {
        read_general_pasteboard_text(Some(expected_change_count))
    }

    fn restore_clipboard_if_unchanged(
        &self,
        snapshot: Self::Snapshot,
        expected_change_count: isize,
    ) -> Result<RestoreDisposition, BackendFailure> {
        restore_pasteboard_items(
            &NSPasteboard::generalPasteboard(),
            snapshot.items,
            expected_change_count,
        )
    }
}

/// Whether a key is down that would turn the synthesized ⌘C into another
/// command. The user can put any of these into the shortcut. Caps Lock is not
/// among them, because it stays on for as long as the user likes.
fn holds_shortcut_modifier(flags: NativeEventFlags) -> bool {
    flags.intersects(
        NativeEventFlags::MaskCommand
            | NativeEventFlags::MaskShift
            | NativeEventFlags::MaskAlternate
            | NativeEventFlags::MaskControl,
    )
}

fn read_general_pasteboard_text(
    expected_change_count: Option<isize>,
) -> Result<String, BackendFailure> {
    let pasteboard = NSPasteboard::generalPasteboard();
    let initial_change_count = pasteboard.changeCount();
    if expected_change_count.is_some_and(|expected| expected != initial_change_count) {
        return Err(BackendFailure::ClipboardChanged);
    }

    // SAFETY: AppKit defines this constant string, and it never changes.
    let plain_text = unsafe { NSPasteboardTypeString };
    let value = pasteboard
        .stringForType(plain_text)
        .ok_or(BackendFailure::NoText)?;
    let text =
        ns_string_to_bounded_utf8(&value, MAX_CAPTURE_BYTES).map_err(|failure| match failure {
            StringConversionFailure::InvalidUtf8 => BackendFailure::NoText,
            StringConversionFailure::TooLarge => BackendFailure::SelectionTooLarge,
        })?;

    if pasteboard.changeCount() != initial_change_count {
        return Err(BackendFailure::ClipboardChanged);
    }
    Ok(text)
}

/// Reads the focused control's selected text directly through macOS
/// Accessibility whenever the target application exposes it. This is both
/// faster and safer than touching the clipboard. Unsupported controls fall
/// back to the guarded clipboard transaction below.
fn read_accessibility_selected_text() -> Result<Option<String>, BackendFailure> {
    let target = CaptureTarget::resolve()?;
    let CaptureTarget::FocusedElement { element, .. } = &target else {
        return Ok(None);
    };
    let Some(selected) = element.selected_text()? else {
        return Ok(None);
    };
    let text = match cf_string_to_bounded_utf8(&selected, MAX_CAPTURE_BYTES) {
        Ok(text) => text,
        // A malformed Accessibility string is unsupported, so use the guarded
        // clipboard fallback instead of calling conversion APIs that assume
        // the external CFString is valid UTF-8.
        Err(StringConversionFailure::InvalidUtf8) => return Ok(None),
        Err(StringConversionFailure::TooLarge) => return Err(BackendFailure::SelectionTooLarge),
    };

    if !target.is_still_current()? {
        return Err(BackendFailure::ClipboardChanged);
    }
    Ok(Some(text))
}

fn frontmost_process_id() -> Result<i32, BackendFailure> {
    NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .map(|application| application.processIdentifier())
        .filter(|pid| *pid > 0)
        .ok_or(BackendFailure::ClipboardUnavailable)
}

fn ns_string_to_bounded_utf8(
    value: &NSString,
    max_bytes: usize,
) -> Result<String, StringConversionFailure> {
    let pointer: *const NSString = value;
    // SAFETY: CFString and NSString are toll-free bridged. The get-rule wrapper
    // retains the object for the duration of the checked conversion.
    let value = unsafe { CFString::wrap_under_get_rule(pointer.cast()) };
    cf_string_to_bounded_utf8(&value, max_bytes)
}

fn cf_string_to_bounded_utf8(
    value: &CFString,
    max_bytes: usize,
) -> Result<String, StringConversionFailure> {
    let character_count = value.char_len();
    if character_count < 0 {
        return Err(StringConversionFailure::InvalidUtf8);
    }
    if character_count == 0 {
        return Ok(String::new());
    }
    // Every valid UTF-8 encoding requires at least one byte per UTF-16 code
    // unit. Reject obviously oversized external strings before asking Core
    // Foundation to scan their entire contents.
    if usize::try_from(character_count).map_err(|_| StringConversionFailure::TooLarge)? > max_bytes
    {
        return Err(StringConversionFailure::TooLarge);
    }

    let mut byte_count: CFIndex = 0;
    // SAFETY: `value` is a live string, and the range covers exactly its
    // characters. Without a buffer, the function only counts the bytes.
    let converted_characters = unsafe {
        CFStringGetBytes(
            value.as_concrete_TypeRef(),
            CFRange {
                location: 0,
                length: character_count,
            },
            kCFStringEncodingUTF8,
            0,
            0 as Boolean,
            ptr::null_mut(),
            0,
            &mut byte_count,
        )
    };
    if converted_characters != character_count || byte_count < 0 {
        return Err(StringConversionFailure::InvalidUtf8);
    }

    let byte_count = usize::try_from(byte_count).map_err(|_| StringConversionFailure::TooLarge)?;
    if byte_count > max_bytes {
        return Err(StringConversionFailure::TooLarge);
    }

    let mut bytes = vec![0; byte_count];
    let mut bytes_used: CFIndex = 0;
    // SAFETY: As above, and the buffer has room for the number of bytes that is
    // passed along with it.
    let converted_characters = unsafe {
        CFStringGetBytes(
            value.as_concrete_TypeRef(),
            CFRange {
                location: 0,
                length: character_count,
            },
            kCFStringEncodingUTF8,
            0,
            0 as Boolean,
            bytes.as_mut_ptr(),
            CFIndex::try_from(byte_count).map_err(|_| StringConversionFailure::TooLarge)?,
            &mut bytes_used,
        )
    };
    if converted_characters != character_count
        || usize::try_from(bytes_used).ok() != Some(byte_count)
    {
        return Err(StringConversionFailure::InvalidUtf8);
    }
    String::from_utf8(bytes).map_err(|_| StringConversionFailure::InvalidUtf8)
}

fn snapshot_general_pasteboard() -> Result<PasteboardSnapshot, BackendFailure> {
    let pasteboard = NSPasteboard::generalPasteboard();
    let change_count = pasteboard.changeCount();
    let target = CaptureTarget::resolve()?;
    let items = read_pasteboard_items(&pasteboard)?;

    if pasteboard.changeCount() != change_count || !target.is_still_current()? {
        return Err(BackendFailure::ClipboardChanged);
    }

    Ok(PasteboardSnapshot {
        change_count,
        target,
        items,
    })
}

/// Copies every representation of every item, within the limits.
fn read_pasteboard_items(
    pasteboard: &NSPasteboard,
) -> Result<Vec<PasteboardItemSnapshot>, BackendFailure> {
    let pasteboard_items = pasteboard.pasteboardItems();
    let item_count = pasteboard_items.as_ref().map_or(0, |items| items.len());

    if item_count > MAX_CLIPBOARD_ITEMS {
        return Err(BackendFailure::ClipboardTooLarge);
    }
    let items = pasteboard_items
        .map(|items| items.to_vec())
        .unwrap_or_default();

    let mut total_bytes = 0usize;
    let mut snapshots = Vec::with_capacity(items.len());

    for item in items {
        let item_types = item.types();
        if item_types.is_empty() {
            return Err(BackendFailure::ClipboardUnavailable);
        }
        if item_types.len() > MAX_REPRESENTATIONS_PER_ITEM {
            return Err(BackendFailure::ClipboardTooLarge);
        }
        let types = item_types.to_vec();

        let mut representations = Vec::with_capacity(types.len());
        for data_type in types {
            let type_identifier = ns_string_to_bounded_utf8(&data_type, MAX_TYPE_IDENTIFIER_BYTES)
                .map_err(|failure| match failure {
                    StringConversionFailure::InvalidUtf8 => BackendFailure::ClipboardUnavailable,
                    StringConversionFailure::TooLarge => BackendFailure::ClipboardTooLarge,
                })?;
            let type_bytes = type_identifier.len();
            let data = item
                .dataForType(&data_type)
                .ok_or(BackendFailure::ClipboardUnavailable)?;
            let data_length = data.length();
            total_bytes = total_bytes
                .checked_add(type_bytes)
                .and_then(|total| total.checked_add(data_length))
                .ok_or(BackendFailure::ClipboardTooLarge)?;
            if total_bytes > MAX_CLIPBOARD_SNAPSHOT_BYTES {
                return Err(BackendFailure::ClipboardTooLarge);
            }

            representations.push(PasteboardRepresentation {
                type_identifier,
                data: data.to_vec(),
            });
        }
        snapshots.push(PasteboardItemSnapshot { representations });
    }

    Ok(snapshots)
}

/// Puts the items back, unless something else was copied since.
fn restore_pasteboard_items(
    pasteboard: &NSPasteboard,
    items: Vec<PasteboardItemSnapshot>,
    expected_change_count: isize,
) -> Result<RestoreDisposition, BackendFailure> {
    if pasteboard.changeCount() != expected_change_count {
        return Ok(RestoreDisposition::SkippedExternalChange);
    }

    if items.is_empty() {
        pasteboard.clearContents();
        return Ok(RestoreDisposition::Restored);
    }

    let mut writable_items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> =
        Vec::with_capacity(items.len());

    for item_snapshot in items {
        let item = NSPasteboardItem::new();
        for representation in item_snapshot.representations {
            let data_type = NSString::from_str(&representation.type_identifier);
            let data = NSData::with_bytes(&representation.data);
            if !item.setData_forType(&data, &data_type) {
                return Err(BackendFailure::RestoreFailed);
            }
        }
        writable_items.push(ProtocolObject::from_retained(item));
    }

    if pasteboard.changeCount() != expected_change_count {
        return Ok(RestoreDisposition::SkippedExternalChange);
    }

    let objects = NSArray::from_retained_slice(&writable_items);
    pasteboard.clearContents();
    if pasteboard.writeObjects(&objects) {
        Ok(RestoreDisposition::Restored)
    } else {
        Err(BackendFailure::RestoreFailed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capture_waits_for_every_modifier_a_shortcut_can_contain() {
        for modifier in [
            NativeEventFlags::MaskCommand,
            NativeEventFlags::MaskShift,
            NativeEventFlags::MaskAlternate,
            NativeEventFlags::MaskControl,
        ] {
            assert!(holds_shortcut_modifier(
                modifier | NativeEventFlags::MaskAlphaShift
            ));
        }

        assert!(!holds_shortcut_modifier(NativeEventFlags::MaskAlphaShift));
        assert!(!holds_shortcut_modifier(NativeEventFlags::empty()));
    }

    #[test]
    fn bounded_cf_string_conversion_preserves_unicode_and_enforces_bytes() {
        let value = CFString::new("é🙂");

        assert_eq!(cf_string_to_bounded_utf8(&value, 6), Ok("é🙂".to_string()));
        assert_eq!(
            cf_string_to_bounded_utf8(&value, 5),
            Err(StringConversionFailure::TooLarge)
        );
        assert_eq!(
            cf_string_to_bounded_utf8(&CFString::new(""), 0),
            Ok(String::new())
        );
    }

    #[test]
    fn bounded_cf_string_conversion_rejects_unpaired_surrogates() {
        let code_units = [0xD800_u16, 0x0061];
        // SAFETY: The pointer and the length describe `code_units`, which the
        // function copies, and `Create` hands the new string over.
        let value = unsafe {
            CFString::wrap_under_create_rule(core_foundation::string::CFStringCreateWithCharacters(
                core_foundation::base::kCFAllocatorDefault,
                code_units.as_ptr(),
                code_units.len() as CFIndex,
            ))
        };

        assert_eq!(
            cf_string_to_bounded_utf8(&value, MAX_CAPTURE_BYTES),
            Err(StringConversionFailure::InvalidUtf8)
        );
    }

    #[test]
    fn the_clipboard_gets_every_representation_back() {
        let pasteboard = test_pasteboard("round-trip");
        let text = PasteboardItemSnapshot {
            representations: vec![
                PasteboardRepresentation {
                    type_identifier: "public.utf8-plain-text".into(),
                    data: "Clipboard ✨".as_bytes().to_vec(),
                },
                PasteboardRepresentation {
                    type_identifier: "app.prompter.test-binary".into(),
                    data: vec![0, 1, 2, 3, 254, 255],
                },
            ],
        };
        let binary = PasteboardItemSnapshot {
            representations: vec![PasteboardRepresentation {
                type_identifier: "app.prompter.test-binary".into(),
                data: vec![7; 4096],
            }],
        };
        let count = pasteboard.changeCount();
        assert_eq!(
            restore_pasteboard_items(&pasteboard, vec![text, binary], count),
            Ok(RestoreDisposition::Restored)
        );
        let original = read_pasteboard_items(&pasteboard).expect("the items should be readable");
        assert_eq!(original.len(), 2);

        copy_text(&pasteboard, "captured text");
        let captured = pasteboard.changeCount();
        assert_eq!(
            restore_pasteboard_items(&pasteboard, original, captured),
            Ok(RestoreDisposition::Restored)
        );

        let restored = read_pasteboard_items(&pasteboard).expect("the items should be readable");
        assert_eq!(restored.len(), 2);
        assert_eq!(
            restored[0].representations[0].data,
            "Clipboard ✨".as_bytes()
        );
        assert_eq!(restored[0].representations[1].data, [0, 1, 2, 3, 254, 255]);
        assert_eq!(restored[1].representations[0].data, [7; 4096]);
        pasteboard.clearContents();
    }

    #[test]
    fn a_newer_copy_is_not_overwritten() {
        let pasteboard = test_pasteboard("newer-copy");
        copy_text(&pasteboard, "captured text");
        let captured = pasteboard.changeCount();
        copy_text(&pasteboard, "copied by the user meanwhile");

        assert_eq!(
            restore_pasteboard_items(&pasteboard, Vec::new(), captured),
            Ok(RestoreDisposition::SkippedExternalChange)
        );
        let items = read_pasteboard_items(&pasteboard).expect("the items should be readable");
        assert_eq!(
            items[0].representations[0].data,
            b"copied by the user meanwhile"
        );
        pasteboard.clearContents();
    }

    /// An empty clipboard of its own, so no test touches the user's.
    fn test_pasteboard(name: &str) -> Retained<NSPasteboard> {
        let name = NSString::from_str(&format!("app.prompter.tests.{name}"));
        let pasteboard = NSPasteboard::pasteboardWithName(&name);
        pasteboard.clearContents();
        pasteboard
    }

    fn copy_text(pasteboard: &NSPasteboard, text: &str) {
        pasteboard.clearContents();
        // SAFETY: AppKit defines this constant string, and it never changes.
        let plain_text = unsafe { NSPasteboardTypeString };
        assert!(pasteboard.setString_forType(&NSString::from_str(text), plain_text));
    }
}
