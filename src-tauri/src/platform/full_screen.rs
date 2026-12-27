//! Follows the window into full screen and out of it.
//!
//! AppKit moves a window there and back in an animation, and says when it is
//! through. As seen on macOS 15 and 26, a request that comes on the way is
//! ignored if the window is going in. If it is coming out, the window goes back
//! in.
//!
//! During the animation, a window of AppKit's own covers the screen. As seen on
//! macOS 26, it can still be there when AppKit says that it is through. If the
//! app is hidden then, AppKit goes on taking the covered window for a visible
//! one, and does not put it back on the screen when it shows the app again.

use std::{cell::Cell, ptr::NonNull, rc::Rc};

use block2::RcBlock;
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
    NSApplicationDidBecomeActiveNotification, NSResponder, NSWindow,
    NSWindowDidChangeOcclusionStateNotification, NSWindowDidEnterFullScreenNotification,
    NSWindowDidExitFullScreenNotification, NSWindowOcclusionState, NSWindowStyleMask,
    NSWindowWillExitFullScreenNotification,
};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSNotificationName, NSOperationQueue,
};
use tauri::{Runtime, Window};

use super::main_window::native_window;

/// Lets the window leave full screen, unless it is already on its way out. While
/// it is still on its way in, this does nothing.
///
/// Tauri's `set_fullscreen(false)` would do more, but `is_fullscreen` is false
/// from then on, although the window has yet to leave. This way it stays true
/// until macOS says that the window is back.
pub(crate) fn leave_full_screen<R: Runtime>(window: &Window<R>) -> Result<(), String> {
    let window = native_window(window)?;
    // AppKit takes this mark away as soon as the window begins to leave.
    if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        window.toggleFullScreen(None);
    }
    Ok(())
}

/// A step of the window on its way into full screen or back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FullScreenStep {
    /// The window begins to leave full screen.
    Leaving,
    /// The window is back, but could not be seen until the user came back to the
    /// app from another one. ⌘Tab does that without a word to Tauri.
    Wanted,
    /// The window has arrived in full screen, or is back from it and can be seen.
    Settled,
}

/// Calls `step` on the main thread each time the window takes one.
pub(crate) fn follow_full_screen<R: Runtime>(
    window: &Window<R>,
    step: impl Fn(FullScreenStep) + 'static,
) -> Result<(), String> {
    let journey = Rc::new(Journey {
        window: native_window(window)?,
        covered: Cell::new(false),
        step,
    });
    let center = NSNotificationCenter::defaultCenter();
    let follow = |name: &NSNotificationName, of: Option<&AnyObject>, react: fn(&Rc<Journey<_>>)| {
        let traveller = Rc::clone(&journey);
        let block = RcBlock::new(move |_: NonNull<NSNotification>| react(&traveller));
        // SAFETY: AppKit posts these on the main thread. Without a queue the block
        // runs right there, so nothing it holds ever leaves the main thread. The
        // center keeps it as long as the app runs.
        unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), of, None, &block);
        }
    };
    let window = Some(journey.window.as_ref());
    // SAFETY: These are constants of AppKit.
    unsafe {
        follow(
            NSWindowDidEnterFullScreenNotification,
            window,
            Journey::arrive,
        );
        follow(
            NSWindowWillExitFullScreenNotification,
            window,
            Journey::leave,
        );
        follow(
            NSWindowDidExitFullScreenNotification,
            window,
            Journey::come_back,
        );
        follow(
            NSWindowDidChangeOcclusionStateNotification,
            window,
            Journey::look,
        );
        follow(
            NSApplicationDidBecomeActiveNotification,
            None,
            Journey::welcome,
        );
    }
    Ok(())
}

/// The window on its way into full screen and back.
struct Journey<F> {
    window: Retained<NSWindow>,
    /// The window is back, but nobody has seen it yet.
    covered: Cell<bool>,
    step: F,
}

impl<F: Fn(FullScreenStep) + 'static> Journey<F> {
    fn arrive(journey: &Rc<Self>) {
        journey.next(|journey| (journey.step)(FullScreenStep::Settled));
    }

    fn leave(journey: &Rc<Self>) {
        (journey.step)(FullScreenStep::Leaving);
    }

    fn come_back(journey: &Rc<Self>) {
        let keyboard = journey.window.firstResponder();
        journey.next(move |journey| {
            journey.give_the_keyboard_back(keyboard.as_deref());
            journey.covered.set(true);
            journey.settle_if_seen();
        });
    }

    fn look(journey: &Rc<Self>) {
        journey.next(Self::settle_if_seen);
    }

    fn welcome(journey: &Rc<Self>) {
        if journey.covered.get() {
            (journey.step)(FullScreenStep::Wanted);
        }
    }

    /// Leaves AppKit alone until it is through with what it has just announced.
    /// tao, which hears of it in the same way, is through by then as well. Until
    /// then, `is_fullscreen` can still be true.
    fn next(self: &Rc<Self>, act: impl Fn(&Self) + 'static) {
        let journey = Rc::clone(self);
        let block = RcBlock::new(move || act(&journey));
        // SAFETY: The main queue runs the block on the main thread, where it was
        // made, so nothing it holds ever leaves that thread.
        unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
    }

    /// `isVisible` would not do, because it is also true for a covered window.
    fn settle_if_seen(&self) {
        let seen = self
            .window
            .occlusionState()
            .contains(NSWindowOcclusionState::Visible);
        if seen && self.covered.take() {
            (self.step)(FullScreenStep::Settled);
        }
    }

    /// After full screen, tao gives the keyboard to the view behind the pages,
    /// where typing does nothing.
    fn give_the_keyboard_back(&self, keyboard: Option<&NSResponder>) {
        let behind_the_pages = self.window.contentView();
        if self.window.firstResponder().as_deref()
            == behind_the_pages
                .as_deref()
                .map(AsRef::<NSResponder>::as_ref)
        {
            self.window.makeFirstResponder(keyboard);
        }
    }
}
