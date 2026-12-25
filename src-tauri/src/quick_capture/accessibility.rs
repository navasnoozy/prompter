//! The part of the macOS Accessibility API that Quick Capture needs.
//!
//! Only this module can make an [`AccessibilityElement`], so whoever has one
//! knows that it really is an element, and the `unsafe` calls stay in here.

use std::{ffi::c_void, ptr};

use core_foundation::{
    base::{Boolean, CFType, CFTypeID, CFTypeRef, TCFType},
    boolean::CFBoolean,
    dictionary::{CFDictionary, CFDictionaryRef},
    string::{CFString, CFStringRef},
};

use super::service::BackendFailure;

type AXUIElementRef = *const c_void;
type AXError = i32;

const AX_SUCCESS: AXError = 0;
/// Returned by every Accessibility call when the process is not trusted in
/// System Settings → Privacy & Security → Accessibility. It is the one AX
/// error that means "ask the user for permission" rather than "this element
/// has nothing to offer".
const AX_ERROR_API_DISABLED: AXError = -25211;
/// How long one call may wait for an app that does not answer. Such an app
/// would otherwise hold up the capture, and a quit that waits for the capture,
/// for as long as macOS allows.
const TIMEOUT_SECONDS: f32 = 1.0;

// SAFETY: The declarations match `AXUIElement.h`. The functions marked `safe`
// take no arguments and ask nothing of the caller.
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    safe fn AXIsProcessTrusted() -> Boolean;
    safe fn AXUIElementCreateSystemWide() -> AXUIElementRef;
    safe fn AXUIElementGetTypeID() -> CFTypeID;
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> Boolean;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> AXError;
    fn AXUIElementGetPid(element: AXUIElementRef, pid: *mut i32) -> AXError;
    fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, timeout_in_seconds: f32) -> AXError;
    static kAXTrustedCheckOptionPrompt: CFStringRef;
}

pub(super) fn is_trusted() -> bool {
    AXIsProcessTrusted() != 0
}

/// Asks macOS to show its permission prompt.
///
/// The prompt is advisory: macOS only records the grant once the user toggles
/// Prompter in System Settings, so read the status again instead of expecting
/// an answer here.
pub(super) fn request_trust() {
    // SAFETY: The framework defines this constant string, and it is never null.
    let prompt = unsafe { CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt) };
    let options = CFDictionary::from_CFType_pairs(&[(prompt, CFBoolean::true_value())]);
    // SAFETY: `options` stays alive during the call, and holds the one option
    // the function documents, with the type it documents.
    let _ = unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) };
}

/// One control in any running application.
#[derive(PartialEq)]
pub(super) struct AccessibilityElement(CFType);

impl AccessibilityElement {
    /// The control that has the keyboard focus, if its application says so.
    pub(super) fn focused() -> Result<Option<Self>, BackendFailure> {
        let Some(system) = Self::system_wide() else {
            return Ok(None);
        };
        Ok(system
            .attribute("AXFocusedUIElement")?
            // The other application decides what it answers.
            .filter(|answer| answer.type_of() == AXUIElementGetTypeID())
            .map(Self))
    }

    fn system_wide() -> Option<Self> {
        let element = AXUIElementCreateSystemWide();
        if element.is_null() {
            return None;
        }
        // SAFETY: The pointer is not null, and a function with `Create` in its
        // name hands the object over to its caller.
        let element = Self(unsafe { CFType::wrap_under_create_rule(element) });
        // Set on this element, the limit applies to every Accessibility call of
        // the process, and every capture starts here. If macOS refuses it, its
        // own limit stays in place.
        // SAFETY: `element` keeps the object alive during the call.
        let _ = unsafe { AXUIElementSetMessagingTimeout(element.as_ptr(), TIMEOUT_SECONDS) };
        Some(element)
    }

    /// The selected text, if the control publishes one.
    pub(super) fn selected_text(&self) -> Result<Option<CFString>, BackendFailure> {
        Ok(self
            .attribute("AXSelectedText")?
            .and_then(CFType::downcast_into))
    }

    /// The process that owns the control.
    pub(super) fn process_id(&self) -> Option<i32> {
        let mut pid = 0;
        // SAFETY: `self` keeps the element alive, and `pid` is valid for the
        // one integer the function writes.
        let result = unsafe { AXUIElementGetPid(self.as_ptr(), &mut pid) };
        (result == AX_SUCCESS && pid > 0).then_some(pid)
    }

    /// Reads one attribute. `Ok(None)` means the element genuinely has no value
    /// for it — plenty of applications publish no focused control — while `Err`
    /// is reserved for the process-wide denial that makes every Accessibility
    /// call fail. Collapsing the two is what surfaced a missing permission as
    /// an unexplained clipboard error.
    fn attribute(&self, name: &str) -> Result<Option<CFType>, BackendFailure> {
        let name = CFString::new(name);
        let mut value: CFTypeRef = ptr::null();
        // SAFETY: `self` and `name` keep both objects alive during the call, and
        // `value` is valid for the one pointer the function writes.
        let result = unsafe {
            AXUIElementCopyAttributeValue(self.as_ptr(), name.as_concrete_TypeRef(), &mut value)
        };
        if result == AX_ERROR_API_DISABLED {
            return Err(BackendFailure::AccessibilityDenied);
        }
        if result != AX_SUCCESS || value.is_null() {
            return Ok(None);
        }
        // SAFETY: The pointer is not null, and a function with `Copy` in its
        // name hands the object over to its caller.
        Ok(Some(unsafe { CFType::wrap_under_create_rule(value) }))
    }

    fn as_ptr(&self) -> AXUIElementRef {
        self.0.as_CFTypeRef()
    }
}
