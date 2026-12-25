//! Lets Prompter hold back a quit that macOS starts.
//!
//! ⌘Q, Quit in the Dock and a logout all reach AppKit as `terminate:`. Before
//! it tears anything down, AppKit asks the application delegate
//! `applicationShouldTerminate:`. That delegate belongs to tao, which does not
//! implement the method, so AppKit always goes ahead and Tauri only hears of
//! the quit at `RunEvent::Exit`. This module supplies the missing answer.

use std::{mem, ptr, sync::OnceLock};

use objc2::{
    ffi,
    runtime::{AnyClass, AnyObject, Imp, Sel},
    sel, MainThreadMarker,
};
use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};

type ShouldTerminate =
    extern "C-unwind" fn(&AnyObject, Sel, *const AnyObject) -> NSApplicationTerminateReply;

/// A method that returns an `NSUInteger` and takes one object, after the
/// receiver and selector that every method takes.
const SHOULD_TERMINATE_TYPES: &std::ffi::CStr = c"Q@:@";

static HOLD_QUIT: OnceLock<Box<dyn Fn() -> bool + Send + Sync>> = OnceLock::new();

/// Asks `hold` on the main thread each time macOS wants the application to
/// quit. When it returns `true` the application keeps running, and the caller
/// has to quit once it is ready.
///
/// A held quit is refused instead of postponed with `NSTerminateLater`. AppKit
/// waits for a postponed reply inside `terminate:`, in a nested event loop that
/// `AppHandle::exit` cannot end. The cost is that a held quit also cancels the
/// logout that asked for it.
pub(crate) fn hold_system_quit_while(
    hold: impl Fn() -> bool + Send + Sync + 'static,
) -> Result<(), String> {
    let main_thread = MainThreadMarker::new()
        .ok_or_else(|| "the quit guard must be installed on the main thread".to_string())?;
    let delegate = NSApplication::sharedApplication(main_thread)
        .delegate()
        .ok_or_else(|| "the application has no delegate yet".to_string())?;
    let delegate: &AnyObject = (*delegate).as_ref();
    let class = delegate.class();
    let selector = sel!(applicationShouldTerminate:);
    if class.responds_to(selector) {
        return Err("the application delegate already decides when to quit".into());
    }
    HOLD_QUIT
        .set(Box::new(hold))
        .map_err(|_| "the quit guard is already installed".to_string())?;

    // SAFETY: The class is registered and lives for the whole process, and the
    // Objective-C runtime locks it while adding a method. The function has the
    // signature AppKit declares for this selector, `SHOULD_TERMINATE_TYPES`
    // describes that signature, and `Imp` is only its type-erased pointer.
    let added = unsafe {
        ffi::class_addMethod(
            ptr::from_ref::<AnyClass>(class).cast_mut(),
            selector,
            mem::transmute::<ShouldTerminate, Imp>(application_should_terminate),
            SHOULD_TERMINATE_TYPES.as_ptr(),
        )
    };
    if added.as_bool() {
        Ok(())
    } else {
        Err("the Objective-C runtime refused the quit guard".into())
    }
}

extern "C-unwind" fn application_should_terminate(
    _delegate: &AnyObject,
    _selector: Sel,
    _sender: *const AnyObject,
) -> NSApplicationTerminateReply {
    if HOLD_QUIT.get().is_some_and(|hold| hold()) {
        NSApplicationTerminateReply::TerminateCancel
    } else {
        NSApplicationTerminateReply::TerminateNow
    }
}
