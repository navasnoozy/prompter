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
            // Two kinds of windows are left to macOS. One on its way into full
            // screen cannot be hidden, and needs the keyboard where it is. Putting
            // back one on its way into the Dock would undo that, and AppKit was
            // seen to stand still for seconds then.
            //
            // `isVisible` cannot tell. On macOS 26, AppKit sometimes does not
            // finish the way out of full screen. Then the window is gone, AppKit
            // takes it for visible, and nobody else puts it back.
            let hidden_by_macos = window.canHide() && !window.isMiniaturized();
            if hidden_by_macos && app.keyWindow().as_ref() == Some(&window) {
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
