//! Checks two things about a pane that only WebKit can tell, with a page in a
//! real Tauri application.
//!
//! - WebKit lets a page open windows at any time. Prompter changes that on a
//!   view that exists already. A click must still open a window.
//! - Prompter loads a page out of sight, beside what the window shows. WebKit
//!   must not treat it as hidden, or it would slow the page down.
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
                let outcome = new_windows_need_a_click(&pane, &requests)
                    .and_then(|()| a_page_beside_the_window_is_not_hidden(&pane, &requests));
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
    println!("provider pane: a page opens a new window only after a click");
    println!("provider pane: WebKit does not hide a page beside the window");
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

fn a_page_beside_the_window_is_not_hidden(pane: &Webview, requests: &Receiver<Url>) -> Outcome<()> {
    // WebKit also hides a page whose window is covered by others. This test
    // could then tell nothing about the place, so it ends here.
    wait_for_visibility(pane, requests, "in the window", "visible")?;

    // Hidden in between, so that WebKit has to look at the pane again in its
    // new place, and to see that the page does learn about it.
    pane.hide()?;
    wait_for_visibility(pane, requests, "in the window", "hidden")?;
    pane.set_position(LogicalPosition::new(-20_000.0, 0.0))?;
    pane.show()?;
    wait_for_visibility(pane, requests, "beside the window", "visible")
}

fn wait_for_visibility(
    pane: &Webview,
    requests: &Receiver<Url>,
    place: &str,
    expected: &str,
) -> Outcome<()> {
    let deadline = Instant::now() + TIME_LIMIT;
    while Instant::now() < deadline {
        pane.eval("ask(document.visibilityState)")?;
        let answer = requests
            .recv_timeout(TIME_LIMIT)
            .map_err(|_| "the page does not answer any more")?;
        if answer.path().trim_start_matches('/') == expected {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err(format!("the page {place} never became {expected}").into())
}

fn attempts(url: &Url) -> Outcome<u32> {
    Ok(url.query().ok_or("the address has no number")?.parse()?)
}
