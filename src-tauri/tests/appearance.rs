//! Changes the appearance of a real Tauri application and asks the pages in it
//! what they see.
//!
//! Prompter never tells its own page or a provider's page about the
//! appearance. It sets one for the application and relies on macOS and WebKit
//! to pass it on, also to a pane that is hidden behind Settings meanwhile.
//!
//! AppKit needs the main thread, which the standard test harness does not give
//! to a test, so this target has its own `main`.

use std::{
    error::Error,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use tauri::{
    test::{mock_context, noop_assets},
    AppHandle, LogicalPosition, LogicalSize, Theme, Webview, WebviewBuilder, WebviewUrl,
    WindowBuilder,
};

type Outcome<T> = Result<T, Box<dyn Error + Send + Sync>>;

const QUESTION: &str = "matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'";

/// Generous, because a busy CI machine can take long to open the first page.
const TIME_LIMIT: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

fn main() -> Outcome<()> {
    let (sender, outcome) = mpsc::channel();
    tauri::Builder::default()
        .setup(move |app| {
            let window = WindowBuilder::new(app, "main")
                .inner_size(400.0, 300.0)
                .build()?;
            let page = |label| WebviewBuilder::new(label, WebviewUrl::default());
            let half = LogicalSize::new(200.0, 300.0);
            let interface =
                window.add_child(page("interface"), LogicalPosition::new(0.0, 0.0), half)?;
            let pane = window.add_child(page("pane"), LogicalPosition::new(200.0, 0.0), half)?;

            let app = app.handle().clone();
            thread::spawn(move || {
                let outcome = pages_follow_the_application(&app, &interface, &pane);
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
    println!("appearance: the pages follow the application");
    Ok(())
}

fn pages_follow_the_application(
    app: &AppHandle,
    interface: &Webview,
    pane: &Webview,
) -> Outcome<()> {
    let macos = answer(interface, &["light", "dark"])?;
    let (own, other) = if macos == "dark" {
        (Theme::Dark, Theme::Light)
    } else {
        (Theme::Light, Theme::Dark)
    };

    // Each step changes what the pages see, so none can pass without effect.
    for (theme, expected) in [
        (Some(other), other),
        (None, own),
        (Some(other), other),
        (Some(own), own),
    ] {
        pane.hide()?;
        app.set_theme(theme);
        answer(interface, &[&expected.to_string()])?;
        pane.show()?;
        answer(pane, &[&expected.to_string()])?;
    }
    Ok(())
}

/// Asks the page until it gives one of these answers, because it hears of a
/// change a little after the application.
fn answer(page: &Webview, accepted: &[&str]) -> Outcome<String> {
    let deadline = Instant::now() + TIME_LIMIT;
    let (sender, answers) = mpsc::channel();
    let mut seen = String::from("nothing");
    while Instant::now() < deadline {
        let sender = sender.clone();
        page.eval_with_callback(QUESTION, move |answer| {
            // The page may still answer when nobody listens any more.
            let _ = sender.send(answer);
        })?;
        thread::sleep(POLL_INTERVAL);
        for answer in answers.try_iter() {
            seen = answer.trim_matches('"').to_owned();
            if accepted.contains(&seen.as_str()) {
                return Ok(seen);
            }
        }
    }
    Err(format!("{:?} saw {seen} instead of {accepted:?}", page.label()).into())
}
