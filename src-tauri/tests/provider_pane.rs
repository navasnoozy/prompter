//! Lets a page in a real Tauri application ask for new windows, before and
//! after Prompter prepares its pane.
//!
//! On macOS, WebKit lets a page open windows at any time. Prompter changes that
//! on a view that exists already, so only WebKit can tell whether it works, and
//! whether a click still opens a window.
//!
//! AppKit needs the main thread, which the standard test harness does not give
//! to a test, so this target has its own `main`.

#[path = "../src/platform/provider_pane.rs"]
mod provider_pane;

use std::{
    error::Error,
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

use tauri::{
    test::{mock_context, noop_assets},
    webview::NewWindowResponse,
    LogicalPosition, LogicalSize, Url, Webview, WebviewBuilder, WebviewUrl, WindowBuilder,
};

type Outcome<T> = Result<T, Box<dyn Error + Send + Sync>>;

/// Asks for a window all the time, although nobody clicks. Each address says
/// how often the page has asked by then.
const RESTLESS_PAGE: &str = "
    let attempts = 0;
    globalThis.ask = (how) => window.open(`https://example.com/${how}?${++attempts}`);
    setInterval(() => ask('unasked'), 100);
";

/// Generous, because a busy CI machine can take long to open the first page.
const TIME_LIMIT: Duration = Duration::from_secs(60);
/// Long enough for several attempts, also when WebKit slows a page down.
const SILENCE: Duration = Duration::from_secs(4);

fn main() -> Outcome<()> {
    let (sender, outcome) = mpsc::channel();
    tauri::Builder::default()
        .setup(move |app| {
            let window = WindowBuilder::new(app, "main")
                .inner_size(400.0, 300.0)
                .build()?;
            let (request, requests) = mpsc::channel();
            let page = WebviewBuilder::new("pane", WebviewUrl::default())
                .initialization_script(RESTLESS_PAGE)
                .on_new_window(move |url, _| {
                    // The page still asks when nobody listens any more.
                    let _ = request.send(url);
                    NewWindowResponse::Deny
                });
            let pane = window.add_child(
                page,
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(400.0, 300.0),
            )?;

            let app = app.handle().clone();
            thread::spawn(move || {
                sender
                    .send(new_windows_need_a_click(&pane, &requests))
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
    println!("provider pane: a page opens a new window only after a click");
    Ok(())
}

fn new_windows_need_a_click(pane: &Webview, requests: &Receiver<Url>) -> Outcome<()> {
    let mut latest = requests
        .recv_timeout(TIME_LIMIT)
        .map_err(|_| "the page never got to ask for a window")?;

    provider_pane::prepare_provider_pane(pane)?;
    let deadline = Instant::now() + TIME_LIMIT;
    loop {
        match requests.recv_timeout(SILENCE) {
            Ok(_) if Instant::now() > deadline => {
                return Err("the page still opens windows without a click".into())
            }
            Ok(url) => latest = url,
            Err(RecvTimeoutError::Timeout) => break,
            Err(error) => return Err(error.into()),
        }
    }

    // For WebKit, a script that the application runs is as good as a click.
    pane.eval("ask('asked')")?;
    let asked = requests
        .recv_timeout(TIME_LIMIT)
        .map_err(|_| "a click does not open a window any more")?;
    if asked.path() != "/asked" {
        return Err(format!("{asked} was opened without a click").into());
    }
    // Without attempts in between, the silence would prove nothing.
    if attempts(&asked)? <= attempts(&latest)? + 1 {
        return Err(format!("the page stopped asking between {latest} and {asked}").into());
    }
    Ok(())
}

fn attempts(url: &Url) -> Outcome<u32> {
    Ok(url.query().ok_or("the address has no number")?.parse()?)
}
