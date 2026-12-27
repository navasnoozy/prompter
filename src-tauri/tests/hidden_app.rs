//! Hides a real Tauri application and shows it again.
//!
//! WebKit blinks the text cursor of a page as long as the page's window is the
//! key window, also when nobody can see it. So a hidden application must have no
//! key window. When it is shown again, the user goes on where they were.
//!
//! AppKit needs the main thread, which the standard test harness does not give
//! to a test, so this target has its own `main`.

#[path = "../src/platform/hidden_app.rs"]
mod hidden_app;
#[path = "../src/platform/main_window.rs"]
mod main_window;

use std::{
    error::Error,
    ptr::NonNull,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSApplicationDidHideNotification, NSApplicationDidUnhideNotification,
    NSApplicationWillResignActiveNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNotificationName};
use tauri::{
    test::{mock_context, noop_assets},
    AppHandle, LogicalPosition, LogicalSize, Webview, WebviewBuilder, WebviewUrl, Window,
    WindowBuilder,
};

type Outcome<T> = Result<T, Box<dyn Error + Send + Sync>>;

/// Puts the text cursor into the middle of a rich editor, like the providers'
/// own.
const WRITE: &str = "
    globalThis.editor ??= document.documentElement.appendChild(document.createElement('div'));
    editor.contentEditable = 'true';
    editor.textContent = 'one two three';
    editor.focus();
    getSelection().collapse(editor.firstChild, 5);
";

/// Whether the page has the keyboard, whether it can be seen, and where its
/// text cursor is.
const STATE: &str = "
    [
        document.hasFocus() ? 'keyboard' : 'no keyboard',
        document.hidden ? 'hidden' : 'visible',
        document.activeElement === globalThis.editor ? getSelection().anchorOffset : 'elsewhere',
    ].join(', ')
";
const IN_USE: &str = "keyboard, visible, 5";
const AT_REST: &str = "no keyboard, hidden, 5";

/// Generous, because a busy CI machine can take long to open the first page.
const TIME_LIMIT: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// macOS moves the keyboard a moment after it hid or showed the application.
const SETTLE_TIME: Duration = Duration::from_secs(1);

/// Asks for `forget_the_window_when_asked` at the next hide.
static FORGET: AtomicBool = AtomicBool::new(false);

fn main() -> Outcome<()> {
    let (sender, outcome) = mpsc::channel();
    tauri::Builder::default()
        .setup(move |app| {
            // Out of sight at first, as after a quiet start at login.
            let window = WindowBuilder::new(app, "main")
                .inner_size(400.0, 300.0)
                .visible(false)
                .build()?;
            let page = window.add_child(
                WebviewBuilder::new("page", WebviewUrl::default()),
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(400.0, 300.0),
            )?;
            // Before Prompter looks at the window, so that it finds it like this.
            forget_the_window_when_asked(&window)?;
            hidden_app::rest_while_hidden(&window)?;
            // SAFETY: These are constants of AppKit.
            let announcements = unsafe {
                Announcements {
                    hidden: watch(NSApplicationDidHideNotification),
                    shown: watch(NSApplicationDidUnhideNotification),
                    leaving: watch(NSApplicationWillResignActiveNotification),
                }
            };

            let app = app.handle().clone();
            thread::spawn(move || {
                let outcome = the_page_rests(&app, &window, &page, &announcements)
                    .and_then(|()| a_forgotten_window_returns(&app, &window, &page, &announcements))
                    .and_then(|()| a_window_on_the_screen_stays(&app, &window, &announcements));
                sender.send(outcome).expect("`main` waits for the outcome");
                app.exit(0);
            });
            Ok(())
        })
        .build(mock_context(noop_assets()))?
        // `run` would end the process, and always as a success: Tauri drops the
        // status that is passed to `exit`.
        .run_return(|_, _| {});

    outcome.recv()??;
    println!("hidden app: the page rests and goes on where the user was");
    Ok(())
}

fn the_page_rests(
    app: &AppHandle,
    window: &Window,
    page: &Webview,
    announcements: &Announcements,
) -> Outcome<()> {
    app.hide()?;
    next(&announcements.hidden, "it has hidden the application")?;
    app.show()?;
    next(&announcements.shown, "it shows the application again")?;
    thread::sleep(SETTLE_TIME);
    if window.is_visible()? {
        return Err("a window that nobody has opened came with the application".into());
    }

    // The window is still opening, so this asks until the page has it all.
    window.show()?;
    wait_for(page, IN_USE, "the window opened", || {
        window.set_focus()?;
        page.set_focus()?;
        page.eval(WRITE)
    })?;

    // Twice, because the second time has to find everything as it was.
    for _ in 0..2 {
        announcements.leaving.try_iter().for_each(drop);
        app.hide()?;
        if next(&announcements.leaving, "the application will be inactive")? {
            return Err("the hidden application still has a key window".into());
        }
        wait_for(page, AT_REST, "macOS hid the application", || Ok(()))?;
        app.show()?;
        // macOS need not make an application active that shows itself, so this
        // asks for it like Prompter. Tauri does that only for a window that is
        // on the screen, so the window has to come back by itself.
        wait_for(page, IN_USE, "macOS showed it again", || window.set_focus())?;
    }
    Ok(())
}

/// After full screen, macOS 26 can lose the window, and AppKit goes on taking it
/// for visible. So AppKit neither hides it with the application nor puts it back.
/// This window is not lost, but AppKit leaves it alone in the same way.
fn a_forgotten_window_returns(
    app: &AppHandle,
    window: &Window,
    page: &Webview,
    announcements: &Announcements,
) -> Outcome<()> {
    set_can_hide(window, false)?;
    FORGET.store(true, Ordering::Release);
    announcements.hidden.try_iter().for_each(drop);
    app.hide()?;
    next(&announcements.hidden, "it has hidden the application")?;
    if window.is_visible()? {
        return Err("nobody noticed that AppKit has forgotten the window".into());
    }
    app.show()?;
    wait_for(page, IN_USE, "AppKit forgot the window", || {
        window.set_focus()
    })
}

/// If macOS hides the application while its window goes into full screen, the
/// window stays on the screen, and the user goes on there. A window that cannot
/// be hidden stays in the same way.
fn a_window_on_the_screen_stays(
    app: &AppHandle,
    window: &Window,
    announcements: &Announcements,
) -> Outcome<()> {
    set_can_hide(window, false)?;
    announcements.hidden.try_iter().for_each(drop);
    app.hide()?;
    next(&announcements.hidden, "it has hidden the application")?;
    if !window.is_visible()? {
        return Err("a window that macOS left on the screen has gone".into());
    }
    Ok(())
}

fn set_can_hide(window: &Window, can_hide: bool) -> tauri::Result<()> {
    let changed = window.clone();
    window.run_on_main_thread(move || {
        main_window::native_window(&changed)
            .expect("the window is open")
            .setCanHide(can_hide);
    })
}

/// Lets a window that AppKit has just left on the screen look like one that AppKit
/// should have hidden.
fn forget_the_window_when_asked(window: &Window) -> Result<(), String> {
    let window = main_window::native_window(window)?;
    let forget = RcBlock::new(move |_: NonNull<NSNotification>| {
        if FORGET.swap(false, Ordering::AcqRel) {
            window.setCanHide(true);
        }
    });
    // SAFETY: This is a constant of AppKit, which posts it on the main thread.
    // Without a queue the block runs right there, so the window never leaves it.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSApplicationDidHideNotification),
            None,
            None,
            &forget,
        );
    }
    Ok(())
}

/// What AppKit announces, and whether it names a key window of the hidden
/// application at that time.
struct Announcements {
    hidden: Receiver<bool>,
    shown: Receiver<bool>,
    /// The application is about to be inactive. If it was hidden, that comes
    /// right after `hidden`. Until then AppKit can name a hidden window, and
    /// WebKit can ask.
    leaving: Receiver<bool>,
}

fn watch(announcement: &NSNotificationName) -> Receiver<bool> {
    let (sender, receiver) = mpsc::channel();
    let look = RcBlock::new(move |_: NonNull<NSNotification>| {
        let main_thread = MainThreadMarker::new().expect("AppKit posts this on the main thread");
        let app = NSApplication::sharedApplication(main_thread);
        let _ = sender.send(app.isHidden() && app.keyWindow().is_some());
    });
    // SAFETY: The block may run on any thread, because it holds nothing but the
    // sender.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(announcement),
            None,
            None,
            &look,
        );
    }
    receiver
}

/// Waits for an announcement. `what` tells which one is missing if none comes.
fn next(announcement: &Receiver<bool>, what: &str) -> Outcome<bool> {
    announcement
        .recv_timeout(TIME_LIMIT)
        .map_err(|_| format!("macOS did not announce that {what}").into())
}

/// Waits until the page is in a state and stays in it.
fn wait_for(
    page: &Webview,
    wanted: &str,
    after: &str,
    mut before_each_try: impl FnMut() -> tauri::Result<()>,
) -> Outcome<()> {
    let deadline = Instant::now() + TIME_LIMIT;
    let mut current = String::new();
    while Instant::now() < deadline {
        before_each_try()?;
        thread::sleep(POLL_INTERVAL);
        current = state(page)?;
        if current == wanted {
            thread::sleep(SETTLE_TIME);
            current = state(page)?;
            if current == wanted {
                return Ok(());
            }
        }
    }
    Err(format!("after {after}, the page has \"{current}\" instead of \"{wanted}\"").into())
}

/// What the page says about itself. While it is still loading, that is nothing.
fn state(page: &Webview) -> Outcome<String> {
    let (sender, answer) = mpsc::channel();
    page.eval_with_callback(STATE, move |state| {
        let _ = sender.send(state);
    })?;
    match answer.recv_timeout(TIME_LIMIT) {
        Ok(state) => Ok(serde_json::from_str(&state)?),
        Err(_) => Ok(String::new()),
    }
}
