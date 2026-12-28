//! Closes a real window in full screen.
//!
//! macOS can leave the window of a hidden application in full screen, and can
//! lose one that is hidden on its way out. So the window has to be back before
//! the application is hidden. Afterwards, the user goes on where they were, in a
//! window of the same size. ⌘H cannot do that, so it is off in full screen.
//!
//! AppKit needs the main thread, which the standard test harness does not give
//! to a test, so this target has its own `main`.

#[path = "../src/platform/app_menu.rs"]
mod app_menu;
#[path = "../src/app_lifecycle/closing.rs"]
mod closing;
#[path = "../src/platform/full_screen.rs"]
mod full_screen;
#[path = "../src/platform/hidden_app.rs"]
mod hidden_app;
#[path = "../src/platform/main_window.rs"]
mod main_window;

/// What `closing` takes from the rest of Prompter.
mod platform {
    pub(crate) use crate::full_screen::{leave_full_screen, when_full_screen_settles};
}

/// Stands in for the settings, where Prompter saves the frame at this moment.
mod window_geometry {
    use tauri::{AppHandle, Manager, Runtime};

    pub(crate) fn persist<R: Runtime>(app: &AppHandle<R>) {
        let window = app.get_window("main").expect("the window never closes");
        let frame = crate::frame_of(&window).expect("the window has a frame");
        app.state::<crate::Events>().add(format!("saved {frame}"));
    }
}

use std::{
    collections::HashSet,
    error::Error,
    process,
    ptr::NonNull,
    sync::{mpsc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use block2::RcBlock;
use objc2::{sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDidHideNotification,
    NSApplicationDidUnhideNotification, NSWindow, NSWindowCollectionBehavior,
    NSWindowDidEnterFullScreenNotification, NSWindowDidExitFullScreenNotification,
    NSWindowWillEnterFullScreenNotification, NSWindowWillExitFullScreenNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};
use tauri::{
    test::{mock_context, noop_assets},
    AppHandle, LogicalPosition, LogicalSize, Manager, Runtime, Webview, WebviewBuilder, WebviewUrl,
    Window, WindowBuilder, WindowEvent,
};

type Outcome<T> = Result<T, Box<dyn Error + Send + Sync>>;

/// Puts the text cursor into the middle of a text box, like Prompter's own.
const WRITE: &str = "
    globalThis.box ??= document.documentElement.appendChild(document.createElement('textarea'));
    box.value = 'one two three';
    box.focus();
    box.setSelectionRange(5, 5);
";

/// Whether the page has the keyboard, whether it can be seen, and where its
/// text cursor is.
const STATE: &str = "
    [
        document.hasFocus() ? 'keyboard' : 'no keyboard',
        document.hidden ? 'hidden' : 'visible',
        document.activeElement === globalThis.box ? box.selectionStart : 'elsewhere',
    ].join(', ')
";
const IN_USE: &str = "keyboard, visible, 5";
/// All a page says that is on the screen, whoever has the keyboard.
const SEEN: &str = "document.hidden ? 'hidden' : 'visible'";

const GOING_IN: &str = "going into full screen";
const ARRIVED: &str = "in full screen";
const COMING_OUT: &str = "coming out of full screen";
const BACK: &str = "back from full screen";
const HIDDEN: &str = "hidden";
const SHOWN: &str = "shown";

/// Generous, because a busy CI machine can take long to open the first page.
const TIME_LIMIT: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// Longer than any animation, so that whatever still follows is noticed.
const SETTLE_TIME: Duration = Duration::from_secs(1);

/// What has happened to the window since the last look, in this order.
#[derive(Default)]
struct Events(Mutex<Vec<String>>);

impl Events {
    fn add(&self, event: impl Into<String>) {
        self.list().push(event.into());
    }

    fn has(&self, event: &str) -> bool {
        self.list().iter().any(|known| known == event)
    }

    /// Each one only once, because nobody can tell how often ⌘W was pressed
    /// before the application was hidden.
    fn take(&self) -> Vec<String> {
        let mut known = HashSet::new();
        let mut events = std::mem::take(&mut *self.list());
        events.retain(|event| known.insert(event.clone()));
        events
    }

    fn list(&self) -> MutexGuard<'_, Vec<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn main() -> Outcome<()> {
    tauri::Builder::default()
        .manage(Events::default())
        .manage(closing::PendingClose::default())
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                leave_something_to_draw(window);
                closing::close(window);
            }
        })
        .setup(|app| {
            let window = WindowBuilder::new(app, "main")
                .position(120.0, 130.0)
                .inner_size(400.0, 300.0)
                .build()?;
            let page = window.add_child(
                WebviewBuilder::new("page", WebviewUrl::default()),
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(400.0, 300.0),
            )?;
            follow_the_user(&window)?;
            full_screen::allow_full_screen(&window)?;
            hidden_app::rest_while_hidden(&window)?;
            closing::wait_for_full_screen(&window)?;
            app_menu::let_appkit_check_the_app_menu()?;
            note_events(app.handle());

            let app = app.handle().clone();
            thread::spawn(move || {
                if let Err(error) = the_window_comes_back(&app, &window, &page) {
                    // `app.exit` needs the main thread, which may stand still,
                    // and Tauri drops the status.
                    eprintln!("Error: {error}");
                    process::exit(1);
                }
                println!("full screen: a closed window leaves it first and comes back as it was");
                app.exit(0);
            });
            Ok(())
        })
        .build(mock_context(noop_assets()))?
        .run(|_, _| {});
    Ok(())
}

/// As when a page has just changed. AppKit then draws the window before it does
/// anything else, which must not stop the app.
fn leave_something_to_draw(window: &Window) {
    main_window::native_window(window)
        .expect("the window is open")
        .contentView()
        .expect("the window shows its pages")
        .setNeedsDisplay(true);
}

/// Prompter's window moves to the Space the user is in, and full screen is one.
fn follow_the_user(window: &Window) -> Result<(), String> {
    let window = main_window::native_window(window)?;
    window.setCollectionBehavior(
        window.collectionBehavior() | NSWindowCollectionBehavior::MoveToActiveSpace,
    );
    Ok(())
}

fn the_window_comes_back(app: &AppHandle, window: &Window, page: &Webview) -> Outcome<()> {
    // The window is still opening, so this asks until the page has it all.
    wait_for_page(page, || {
        window.set_focus()?;
        page.set_focus()?;
        page.eval(WRITE)
    })?;
    let normal = frame_of(window)?;
    let saved = format!("saved {normal}");
    expect_hide_to_be(true)?;

    // Twice, because the second time has to find everything as it was.
    for _ in 0..2 {
        send(window, |window| window.toggleFullScreen(None))?;
        wait_for(app, ARRIVED)?;
        expect(app, &[GOING_IN, ARRIVED])?;
        expect_hide_to_be(false)?;
        press_close_until_hidden(app, window)?;
        expect(app, &[COMING_OUT, BACK, &saved, HIDDEN])?;
        come_back(app, window, page, &normal)?;
    }

    // Closed once on its way into full screen, which AppKit finishes first.
    send(window, |window| window.toggleFullScreen(None))?;
    wait_for(app, GOING_IN)?;
    send(window, |window| window.performClose(None))?;
    wait_for(app, HIDDEN)?;
    expect(app, &[GOING_IN, ARRIVED, COMING_OUT, BACK, &saved, HIDDEN])?;
    come_back(app, window, page, &normal)?;

    // Wanted back on its way out.
    send(window, |window| window.toggleFullScreen(None))?;
    wait_for(app, ARRIVED)?;
    send(window, |window| window.performClose(None))?;
    wait_for(app, COMING_OUT)?;
    closing::cancel(app);
    window.set_focus()?;
    wait_for(app, BACK)?;
    expect(app, &[GOING_IN, ARRIVED, COMING_OUT, BACK])?;
    expect_page_and_frame(window, page, &normal)?;

    // Last, because macOS also hides and shows the application for this.
    go_into_full_screen_as_background_app(window)?;
    wait_for(app, ARRIVED)
}

/// The window has to be one for full screen even while AppKit takes the
/// application for one that has no windows, as it does for a moment after macOS
/// has hidden this test. If AppKit had to work it out, it would say no here, and
/// an answer that changes while AppKit draws the title bar makes the application
/// crash.
fn go_into_full_screen_as_background_app(window: &Window) -> Outcome<()> {
    send(window, |window| {
        let app = NSApplication::sharedApplication(window.mtm());
        app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        window.toggleFullScreen(None);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    })
}

/// Presses ⌘W again and again, as impatient people do.
fn press_close_until_hidden(app: &AppHandle, window: &Window) -> Outcome<()> {
    wait_until(HIDDEN, || {
        send(window, |window| window.performClose(None))?;
        Ok(app.state::<Events>().has(HIDDEN))
    })
    .map_err(|error| but(app, &*error))
}

fn come_back(app: &AppHandle, window: &Window, page: &Webview, normal: &str) -> Outcome<()> {
    if window.is_visible()? {
        return Err("the window of the hidden application is still there".into());
    }
    app.show()?;
    wait_for(app, SHOWN)?;
    // Before anybody asks for the window, because asking also puts back one that
    // macOS has lost.
    wait_until("the window is on the screen by itself", || {
        Ok(ask(page, SEEN)? == "\"visible\"")
    })?;
    expect(app, &[SHOWN])?;
    expect_page_and_frame(window, page, normal)
}

fn expect_page_and_frame(window: &Window, page: &Webview, normal: &str) -> Outcome<()> {
    // macOS need not make an application active that shows itself, so this asks
    // for it like Prompter.
    wait_for_page(page, || window.set_focus())?;
    let frame = frame_of(window)?;
    if frame != normal {
        return Err(format!("the window came back as {frame} instead of {normal}").into());
    }
    Ok(())
}

/// Whether ⌘H works. In full screen, macOS offers it in no app.
fn expect_hide_to_be(wanted: bool) -> Outcome<()> {
    let enabled = on_main_thread(hide_is_enabled)?;
    if enabled != Some(wanted) {
        return Err(format!("⌘H is enabled: {enabled:?}, instead of {wanted}").into());
    }
    Ok(())
}

/// Asks the menu like AppKit does when it opens or gets a key.
fn hide_is_enabled() -> Option<bool> {
    let main_thread = MainThreadMarker::new()?;
    let menu = NSApplication::sharedApplication(main_thread)
        .mainMenu()?
        .itemAtIndex(0)?
        .submenu()?;
    menu.update();
    let mut commands = menu.itemArray().into_iter();
    Some(
        commands
            .find(|command| command.action() == Some(sel!(hide:)))?
            .isEnabled(),
    )
}

/// Compares what has happened, once nothing more follows.
fn expect(app: &AppHandle, wanted: &[&str]) -> Outcome<()> {
    thread::sleep(SETTLE_TIME);
    let events = app.state::<Events>().take();
    if events != wanted {
        return Err(format!("this has happened: {events:?}, instead of {wanted:?}").into());
    }
    Ok(())
}

fn wait_for(app: &AppHandle, event: &str) -> Outcome<()> {
    wait_until(event, || Ok(app.state::<Events>().has(event))).map_err(|error| but(app, &*error))
}

/// Adds what has happened instead, which tells where it went wrong.
fn but(app: &AppHandle, error: &dyn Error) -> Box<dyn Error + Send + Sync> {
    format!("{error}, only {:?}", app.state::<Events>().take()).into()
}

/// Waits until the page is in use, as before.
fn wait_for_page(
    page: &Webview,
    mut before_each_try: impl FnMut() -> tauri::Result<()>,
) -> Outcome<()> {
    wait_until("the page is in use", || {
        before_each_try()?;
        Ok(ask(page, STATE)? == format!("\"{IN_USE}\""))
    })
}

/// A page that is still loading says nothing.
fn ask(page: &Webview, question: &str) -> tauri::Result<String> {
    let (sender, answer) = mpsc::channel();
    page.eval_with_callback(question, move |state| {
        let _ = sender.send(state);
    })?;
    Ok(answer.recv_timeout(SETTLE_TIME).unwrap_or_default())
}

fn wait_until(what: &str, mut reached: impl FnMut() -> Outcome<bool>) -> Outcome<()> {
    let deadline = Instant::now() + TIME_LIMIT;
    while Instant::now() < deadline {
        if reached()? {
            return Ok(());
        }
        thread::sleep(POLL_INTERVAL);
    }
    Err(format!("this never came: {what}").into())
}

fn send(window: &Window, order: impl Fn(&NSWindow) + Send + 'static) -> Outcome<()> {
    let window = window.clone();
    on_main_thread(move || {
        order(&main_window::native_window(&window).expect("the window is open"));
    })
}

/// Waits until the order is carried out, as macOS does with one key after the
/// other. If they came faster than they are carried out, the main thread would
/// do nothing else, and macOS could never hide the application.
///
/// Tauri's `run_on_main_thread` would be wrong here. It carries out orders inside
/// tao, where no key of a user is ever handled.
fn on_main_thread<T: Send + 'static>(order: impl Fn() -> T + Send + 'static) -> Outcome<T> {
    let (sender, answer) = mpsc::channel();
    let order = RcBlock::new(move || {
        let _ = sender.send(order());
    });
    // SAFETY: The main queue may run the block on the main thread, because
    // everything it holds is `Send`.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&order) };
    answer
        .recv_timeout(TIME_LIMIT)
        .map_err(|_| "the main thread stands still".into())
}

fn frame_of<R: Runtime>(window: &Window<R>) -> tauri::Result<String> {
    let (size, position) = (window.inner_size()?, window.outer_position()?);
    Ok(format!(
        "{}x{} at {},{}",
        size.width, size.height, position.x, position.y
    ))
}

fn note_events(app: &AppHandle) {
    // SAFETY: These are constants of AppKit. The block may run on any thread,
    // because it holds nothing but the app's handle and a fixed text.
    unsafe {
        for (announcement, event) in [
            (NSWindowWillEnterFullScreenNotification, GOING_IN),
            (NSWindowDidEnterFullScreenNotification, ARRIVED),
            (NSWindowWillExitFullScreenNotification, COMING_OUT),
            (NSWindowDidExitFullScreenNotification, BACK),
            (NSApplicationDidHideNotification, HIDDEN),
            (NSApplicationDidUnhideNotification, SHOWN),
        ] {
            let app = app.clone();
            let note = RcBlock::new(move |_: NonNull<NSNotification>| {
                app.state::<Events>().add(event);
            });
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(announcement),
                None,
                None,
                &note,
            );
        }
    }
}
