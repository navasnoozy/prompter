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
    ptr,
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
    println!("keyboard focus: Prompter's page takes it from a pane");
    Ok(())
}

fn the_page_takes_the_keyboard(app: &AppHandle, pane: &Webview) -> Outcome<()> {
    let window = app
        .get_window(MAIN_WINDOW_LABEL)
        .ok_or(tauri::Error::WindowNotFound)?;
    let page = app
        .get_webview(MAIN_WINDOW_LABEL)
        .ok_or(tauri::Error::WebviewNotFound)?;

    pane.set_focus()?;
    window.set_focus()?;
    focus_the_text_box(&page)?;
    if !has_keyboard(pane)? {
        return Err("the page can take the keyboard by itself, so Prompter need not help".into());
    }
    keyboard_focus::focus_interface(app);
    if !has_keyboard(&page)? {
        return Err("the page did not get the keyboard from a visible pane".into());
    }

    // As when a dialog opens.
    pane.set_focus()?;
    pane.hide()?;
    println!(
        "keyboard focus: without Prompter's help, a hidden pane keeps it: {}, the page gets it: {}",
        has_keyboard(pane)?,
        has_keyboard(&page)?
    );
    keyboard_focus::focus_interface(app);
    if !has_keyboard(&page)? {
        return Err("the page did not get the keyboard from a hidden pane".into());
    }
    Ok(())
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

/// Tauri runs this after everything that was asked of the views before.
fn has_keyboard(webview: &Webview) -> Outcome<bool> {
    let (sender, answer) = mpsc::channel();
    webview.with_webview(move |platform_webview| {
        // SAFETY: On macOS, `inner` is a WKWebView, which is an NSView. Tauri
        // runs this closure on the main thread and keeps the view alive until
        // it returns. The reference cannot outlive it.
        let view = unsafe { &*platform_webview.inner().cast::<NSView>() };
        let first_responder = view.window().and_then(|window| window.firstResponder());
        let _ = sender.send(
            first_responder.is_some_and(|responder| ptr::addr_eq(&raw const *responder, view)),
        );
    })?;
    Ok(answer.recv_timeout(TIME_LIMIT)?)
}
