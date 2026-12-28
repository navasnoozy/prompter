//! Follows the window into full screen and out of it.
//!
//! AppKit moves a window there and back in an animation, and says when it is
//! through. As seen on macOS 15 and 26, a request that comes on the way is
//! ignored if the window is going in. If it is coming out, the window goes back
//! in.

use std::{ptr::NonNull, rc::Rc};

use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSResponder, NSWindowCollectionBehavior, NSWindowDidEnterFullScreenNotification,
    NSWindowDidExitFullScreenNotification, NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};
use tauri::{Runtime, Window};

use super::main_window::native_window;

/// Tells AppKit that the window can go into full screen.
///
/// Without this, AppKit works it out each time it draws the title bar, and the
/// answer is no as long as it takes the app for one that has no windows. If the
/// answer changes while AppKit draws the title bar, it adds a button to the views
/// it is going through, and the app crashes. As seen on macOS 15 and 26, the
/// answer changes for a moment when macOS hides a program that is in no app
/// bundle, like the tests.
pub(crate) fn allow_full_screen<R: Runtime>(window: &Window<R>) -> Result<(), String> {
    let window = native_window(window)?;
    window.setCollectionBehavior(
        window.collectionBehavior() | NSWindowCollectionBehavior::FullScreenPrimary,
    );
    Ok(())
}

/// Lets the window leave full screen, unless it is already on its way out. While
/// it is still on its way in, this does nothing.
///
/// Tauri's `set_fullscreen(false)` would do more, but `is_fullscreen` is false
/// from then on, although the window has yet to leave. This way it stays true
/// until macOS says that the window is back.
pub(crate) fn leave_full_screen<R: Runtime>(window: &Window<R>) -> Result<(), String> {
    let window = native_window(window)?;
    // Right here, the app could stop for good. If there is something to draw,
    // AppKit draws the window before the animation. tao takes a lock for that,
    // and before tao 0.37.3 it is the one it holds while it tells of ⌘W.
    after_tao(window.mtm(), move || {
        // AppKit takes this mark away as soon as the window begins to leave.
        if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
            window.toggleFullScreen(None);
        }
    });
    Ok(())
}

/// Calls `settled` on the main thread each time the window has arrived in full
/// screen or is back from it.
pub(crate) fn when_full_screen_settles<R: Runtime>(
    window: &Window<R>,
    settled: impl Fn() + 'static,
) -> Result<(), String> {
    let window = native_window(window)?;
    let observed = window.clone();
    let settled = Rc::new(settled);
    let follow = RcBlock::new(move |_: NonNull<NSNotification>| {
        let keyboard = window.firstResponder();
        let window = window.clone();
        let settled = Rc::clone(&settled);
        // tao hears of it in the same way and has to be through first. Until
        // then, `is_fullscreen` can still be true. And after full screen, tao
        // gives the keyboard to the view behind the pages, where typing does
        // nothing.
        after_tao(window.mtm(), move || {
            let behind_the_pages = window.contentView();
            if window.firstResponder().as_deref()
                == behind_the_pages
                    .as_deref()
                    .map(AsRef::<NSResponder>::as_ref)
            {
                window.makeFirstResponder(keyboard.as_deref());
            }
            settled();
        });
    });

    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: Both names are constants of AppKit, which posts them on the main
    // thread. Without a queue the block runs right there, so nothing it holds
    // ever leaves the main thread. The center keeps it as long as the app runs.
    unsafe {
        for name in [
            NSWindowDidEnterFullScreenNotification,
            NSWindowDidExitFullScreenNotification,
        ] {
            center.addObserverForName_object_queue_usingBlock(
                Some(name),
                Some(&observed),
                None,
                &follow,
            );
        }
    }
    Ok(())
}

/// Does `work` on the main thread, once tao is through with what it does now.
fn after_tao(_main_thread: MainThreadMarker, work: impl Fn() + 'static) {
    let work = RcBlock::new(work);
    // SAFETY: The main queue runs the block on the main thread, where it was
    // made, so nothing it holds ever leaves that thread.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&work) };
}
