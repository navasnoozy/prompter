//! Lets the pages rest while macOS hides the app.
//!
//! WebKit blinks a page's text cursor for as long as it takes the page's window
//! for the key window of the app, seen or not. It asks after a window has
//! changed, but a moment late. As seen on macOS 15 and 26, macOS has hidden the
//! app by then, and AppKit names the hidden window as the key window, until the
//! app is inactive a few hundredths of a second later. No window changes at that
//! point, so WebKit does not ask again. The text cursor goes on blinking where
//! nobody sees it, for several minutes and several percent of a processor core.

use std::{cell::Cell, ptr::NonNull};

use block2::RcBlock;
use objc2::MainThreadOnly;
use objc2_app_kit::{
    NSApplication, NSApplicationDidHideNotification, NSApplicationDidUnhideNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter};
use tauri::{Runtime, Window};

use super::main_window::native_window;

/// Takes the key window off the screen when macOS has hidden the app, and puts
/// it back when macOS shows the app again.
///
/// AppKit keeps the windows of a hidden app, names one of them as the key window
/// and puts them all back. A window that was ordered out is none of them, so this
/// has to put it back itself. macOS hides the app for the red button, ⌘W, ⌘H and
/// the Dock alike, and brings it back for ⌘Tab without a word to Tauri, so this
/// follows macOS and not the app's own commands.
pub(crate) fn rest_while_hidden<R: Runtime>(window: &Window<R>) -> Result<(), String> {
    let window = native_window(window)?;
    let app = NSApplication::sharedApplication(window.mtm());
    let taken = Cell::new(false);
    let follow = RcBlock::new(move |_: NonNull<NSNotification>| {
        if app.isHidden() {
            // Two kinds of windows belong to macOS alone. One on its way into or
            // out of full screen stays on the screen, and needs the keyboard
            // there. Putting back one on its way into the Dock would undo that,
            // and AppKit was seen to stand still for seconds then.
            let off_the_screen = !window.isVisible() && !window.isMiniaturized();
            if off_the_screen && app.keyWindow().as_ref() == Some(&window) {
                window.orderOut(None);
                taken.set(true);
            }
        } else if taken.take() {
            window.makeKeyAndOrderFront(None);
        }
    });

    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: Both names are constants of AppKit, which posts them on the main
    // thread. Without a queue the block runs right there, so nothing it holds
    // ever leaves the main thread. The center keeps it as long as the app runs.
    unsafe {
        for name in [
            NSApplicationDidHideNotification,
            NSApplicationDidUnhideNotification,
        ] {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &follow);
        }
    }
    Ok(())
}
