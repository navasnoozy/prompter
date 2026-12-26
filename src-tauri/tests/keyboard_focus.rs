//! Follows the keyboard between the web views of a real Tauri window.
//!
//! Placing a prompt gives the keyboard to the provider's pane. A capture then
//! puts its text into Prompter's own page, and a dialog or the other provider
//! hides the pane. After each of them the user goes on typing in Prompter's
//! page, and only AppKit can tell whether the keys get there.
//!
//! AppKit needs the main thread, which the standard test harness does not give
//! to a test, so this target has its own `main`.

#[path = "../src/platform/keyboard_focus.rs"]
mod keyboard_focus;
#[path = "../src/platform/provider_pane.rs"]
mod provider_pane;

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
/// AppKit can move the keyboard a moment after it was asked for something else.
const SETTLE_TIME: Duration = Duration::from_millis(300);

fn main() -> Outcome<()> {
    let (sender, outcome) = mpsc::channel();
    tauri::Builder::default()
        .setup(move |app| {
            // Like Prompter's window: the page fills it, and the panes cover a
            // part of the page.
            WebviewWindowBuilder::new(app, MAIN_WINDOW_LABEL, WebviewUrl::default())
                .inner_size(400.0, 300.0)
                .build()?;
            let window = app
                .get_window(MAIN_WINDOW_LABEL)
                .ok_or(tauri::Error::WindowNotFound)?;
            let add_pane = |label| {
                window.add_child(
                    WebviewBuilder::new(label, WebviewUrl::default()),
                    LogicalPosition::new(200.0, 0.0),
                    LogicalSize::new(200.0, 300.0),
                )
            };
            let other_pane = add_pane("other-pane")?;
            let pane = add_pane("pane")?;

            let app = app.handle().clone();
            thread::spawn(move || {
                sender
                    .send(the_page_gets_the_keyboard(&app, &pane, &other_pane))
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
    println!("keyboard focus: Prompter's page gets the keyboard when the user goes on there");
    Ok(())
}

fn the_page_gets_the_keyboard(
    app: &AppHandle,
    pane: &Webview,
    other_pane: &Webview,
) -> Outcome<()> {
    let window = app
        .get_window(MAIN_WINDOW_LABEL)
        .ok_or(tauri::Error::WindowNotFound)?;
    let page = app
        .get_webview(MAIN_WINDOW_LABEL)
        .ok_or(tauri::Error::WebviewNotFound)?;
    provider_pane::prepare_provider_pane(pane)?;
    focus_the_text_box(&page)?;

    place_a_prompt(app, pane)?;
    window.set_focus()?;
    focus_the_text_box(&page)?;
    keyboard_focus::focus_interface(app);
    expect_keyboard(app, MAIN_WINDOW_LABEL, "a capture arrived")?;

    place_a_prompt(app, pane)?;
    keyboard_focus::hide_provider_pane(other_pane)?;
    expect_keyboard(app, "pane", "the other pane was hidden")?;
    keyboard_focus::hide_provider_pane(pane)?;
    expect_keyboard(app, MAIN_WINDOW_LABEL, "the pane was hidden")?;

    for pane in [pane, other_pane] {
        if !is_hidden(pane)? {
            return Err(format!("{} still covers Prompter's page", pane.label()).into());
        }
    }
    Ok(())
}

/// Gives the pane the keyboard. The window may still be opening, which can take
/// the keyboard away again, so this tries until the pane keeps it.
fn place_a_prompt(app: &AppHandle, pane: &Webview) -> Outcome<()> {
    let deadline = Instant::now() + TIME_LIMIT;
    while Instant::now() < deadline {
        pane.set_focus()?;
        thread::sleep(SETTLE_TIME);
        if keyboard_owner(app)? == pane.label() {
            return Ok(());
        }
    }
    Err("the pane never kept the keyboard".into())
}

fn expect_keyboard(app: &AppHandle, wanted: &str, after: &str) -> Outcome<()> {
    thread::sleep(SETTLE_TIME);
    let owner = keyboard_owner(app)?;
    if owner != wanted {
        return Err(format!("after {after}, {owner} has the keyboard instead of {wanted}").into());
    }
    Ok(())
}

fn is_hidden(pane: &Webview) -> Outcome<bool> {
    let (sender, answer) = mpsc::channel();
    provider_pane::with_native_webview(pane, move |view| {
        let _ = sender.send(view.isHidden());
    })?;
    Ok(answer.recv_timeout(TIME_LIMIT)?)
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

/// The label of the web view that gets the keys. If none does, the class of the
/// object that gets them instead.
fn keyboard_owner(app: &AppHandle) -> Outcome<String> {
    let mut class = String::new();
    for (label, webview) in app.webviews() {
        let (sender, answer) = mpsc::channel();
        // Tauri runs this after everything that was asked of the views before.
        provider_pane::with_native_webview(&webview, move |view| {
            let responder = view.window().and_then(|window| window.firstResponder());
            let _ = sender.send(responder.map(|responder| {
                let is_inside = responder
                    .downcast_ref::<NSView>()
                    .is_some_and(|responder| responder.isDescendantOf(view));
                (
                    is_inside,
                    responder.class().name().to_string_lossy().into_owned(),
                )
            }));
        })?;
        match answer.recv_timeout(TIME_LIMIT)? {
            Some((true, _)) => return Ok(label),
            Some((false, other)) => class = other,
            None => {}
        }
    }
    Ok(class)
}
