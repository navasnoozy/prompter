//! Follows the keyboard between the two web views of a real Tauri window.
//!
//! Placing a prompt gives the keyboard to the provider's pane. The next capture
//! puts its text into Prompter's own page, where the user goes on typing. The
//! page cannot take the keyboard back with a script, and only AppKit can tell
//! whether Prompter does.
//!
//! AppKit needs the main thread, which the standard test harness does not give
//! to a test, so this target has its own `main`.

#[path = "../src/platform/keyboard_focus.rs"]
mod keyboard_focus;

use std::{
    error::Error,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use objc2_app_kit::NSView;
use tauri::{
    test::{mock_context, noop_assets},
    AppHandle, LogicalPosition, LogicalSize, Manager, Webview, WebviewBuilder, WebviewUrl,
    WebviewWindowBuilder,
};

type Outcome<T> = Result<T, Box<dyn Error + Send + Sync>>;

const MAIN_WINDOW_LABEL: &str = "main";

/// What a capture does in the page. Answers whether the text box has the focus.
const FOCUS_THE_TEXT_BOX: &str = "
    globalThis.box ??= document.documentElement.appendChild(document.createElement('textarea'));
    box.focus();
    document.activeElement === box;
";

/// Generous, because a busy CI machine can take long to open the first page.
const TIME_LIMIT: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const SETTLE_TIME: Duration = Duration::from_millis(300);

fn main() -> Outcome<()> {
    let (sender, outcome) = mpsc::channel();
    tauri::Builder::default()
        .setup(move |app| {
            // Like Prompter's window: the page fills it, and the pane covers a
            // part of the page.
            WebviewWindowBuilder::new(app, MAIN_WINDOW_LABEL, WebviewUrl::default())
                .inner_size(400.0, 300.0)
                .build()?;
            let window = app
                .get_window(MAIN_WINDOW_LABEL)
                .ok_or(tauri::Error::WindowNotFound)?;
            let pane = window.add_child(
                WebviewBuilder::new("pane", WebviewUrl::default()),
                LogicalPosition::new(200.0, 0.0),
                LogicalSize::new(200.0, 300.0),
            )?;

            let app = app.handle().clone();
            thread::spawn(move || {
                sender
                    .send(the_page_takes_the_keyboard(&app, &pane))
                    .expect("`main` waits for the outcome");
                app.exit(0);
            });
            Ok(())
        })
        .build(mock_context(noop_assets()))?
        // `run` would end the process, and always as a success: Tauri drops the
        // status that is passed to `exit`.
        .run_return(|_, _| {});

    outcome.recv()??;
    Ok(())
}

fn the_page_takes_the_keyboard(app: &AppHandle, pane: &Webview) -> Outcome<()> {
    let window = app
        .get_window(MAIN_WINDOW_LABEL)
        .ok_or(tauri::Error::WindowNotFound)?;
    let page = app
        .get_webview(MAIN_WINDOW_LABEL)
        .ok_or(tauri::Error::WebviewNotFound)?;
    let after = |step| keyboard_after(step, &page, pane);

    focus_the_text_box(&page)?;
    after("the page has opened")?;
    window.set_focus()?;
    after("the window came to the front")?;
    pane.set_focus()?;
    let placed = after("the pane got it, as when a prompt is placed")?;
    focus_the_text_box(&page)?;
    after("the page focused its text box")?;
    window.set_focus()?;
    let captured = after("the window came to the front again, as after a capture")?;
    keyboard_focus::focus_interface(app);
    let given_back = after("Prompter gave it to the page")?;

    pane.set_focus()?;
    let placed_again = after("the pane got it again")?;
    pane.hide()?;
    after("the pane was hidden, as when a dialog opens")?;
    keyboard_focus::focus_interface(app);
    let given_back_again = after("Prompter gave it to the page again")?;

    for (seen, wanted) in [
        (placed, Keyboard::Pane),
        (captured, Keyboard::Pane),
        (given_back, Keyboard::Page),
        (placed_again, Keyboard::Pane),
        (given_back_again, Keyboard::Page),
    ] {
        if seen != wanted {
            return Err(format!("the keyboard belonged to {seen:?} instead of {wanted:?}").into());
        }
    }
    Ok(())
}

/// Who gets the keys.
#[derive(Debug, PartialEq)]
enum Keyboard {
    Page,
    Pane,
    /// The class of any other object.
    Other(String),
}

/// AppKit can change the first responder a moment later, so this looks twice.
fn keyboard_after(step: &str, page: &Webview, pane: &Webview) -> Outcome<Keyboard> {
    let at_once = keyboard(page, pane)?;
    thread::sleep(SETTLE_TIME);
    let later = keyboard(page, pane)?;
    println!("keyboard focus: after {step}: {at_once:?}, then {later:?}");
    Ok(later)
}

fn keyboard(page: &Webview, pane: &Webview) -> Outcome<Keyboard> {
    let (page_has_it, class) = first_responder(page)?;
    let (pane_has_it, _) = first_responder(pane)?;
    Ok(match (page_has_it, pane_has_it) {
        (true, false) => Keyboard::Page,
        (false, true) => Keyboard::Pane,
        _ => Keyboard::Other(class),
    })
}

/// Tries until the page has opened and answers.
fn focus_the_text_box(page: &Webview) -> Outcome<()> {
    let (sender, answers) = mpsc::channel();
    let deadline = Instant::now() + TIME_LIMIT;
    while Instant::now() < deadline {
        let sender = sender.clone();
        page.eval_with_callback(FOCUS_THE_TEXT_BOX, move |answer| {
            // The page may still answer when nobody listens any more.
            let _ = sender.send(answer);
        })?;
        thread::sleep(POLL_INTERVAL);
        if answers.try_iter().any(|answer| answer == "true") {
            return Ok(());
        }
    }
    Err("the page never focused its text box".into())
}

/// Whether the window's first responder is this web view or inside it, and the
/// class of that responder. Tauri runs this after everything that was asked of
/// the views before.
fn first_responder(webview: &Webview) -> Outcome<(bool, String)> {
    let (sender, answer) = mpsc::channel();
    webview.with_webview(move |platform_webview| {
        // SAFETY: On macOS, `inner` is a WKWebView, which is an NSView. Tauri
        // runs this closure on the main thread and keeps the view alive until
        // it returns. The reference cannot outlive it.
        let view = unsafe { &*platform_webview.inner().cast::<NSView>() };
        let responder = view.window().and_then(|window| window.firstResponder());
        let _ = sender.send(responder.map_or((false, "nothing".into()), |responder| {
            let is_inside = responder
                .downcast_ref::<NSView>()
                .is_some_and(|responder| responder.isDescendantOf(view));
            let class = responder.class().name().to_string_lossy().into_owned();
            (is_inside, class)
        }));
    })?;
    Ok(answer.recv_timeout(TIME_LIMIT)?)
}
