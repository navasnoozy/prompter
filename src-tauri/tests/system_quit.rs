//! Quits a real Tauri application the way the Dock and a logout do, and checks
//! that it can finish its work first.
//!
//! AppKit needs the main thread, which the standard test harness does not give
//! to a test, so this target has its own `main`. Quitting ends the process, so
//! `main` runs this same file again as the application under test.

#[path = "../src/platform/system_quit.rs"]
mod system_quit;

use std::{
    env,
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use objc2_app_kit::NSRunningApplication;
use tauri::{
    test::{mock_context, noop_assets},
    RunEvent,
};

const SCENARIO_VARIABLE: &str = "PROMPTER_SYSTEM_QUIT_SCENARIO";
const IDLE: &str = "idle";
const WORKING: &str = "working";

/// How long the application under test keeps working after it was asked to quit.
const REMAINING_WORK: Duration = Duration::from_millis(500);
/// Generous, because a busy CI machine can take long to launch an application.
const TIME_LIMIT: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

fn main() {
    if let Ok(scenario) = env::var(SCENARIO_VARIABLE) {
        run_application(scenario == WORKING);
        return;
    }

    assert_eq!(events_when_quitting(IDLE), ["ready", "exit"]);
    assert_eq!(
        events_when_quitting(WORKING),
        ["ready", "quit held", "work finished", "exit"]
    );
    println!("system quit: an idle application quits at once, a working one finishes first");
}

/// The application under test. It reports what happens on standard output.
fn run_application(starts_working: bool) {
    tauri::Builder::default()
        .setup(move |app| {
            let app = app.handle().clone();
            let working = Arc::new(AtomicBool::new(starts_working));
            system_quit::hold_system_quit_while(move || {
                if !working.load(Ordering::Acquire) {
                    return false;
                }
                println!("quit held");
                let (app, working) = (app.clone(), Arc::clone(&working));
                thread::spawn(move || {
                    thread::sleep(REMAINING_WORK);
                    working.store(false, Ordering::Release);
                    println!("work finished");
                    app.exit(0);
                });
                true
            })?;
            println!("ready");
            Ok(())
        })
        .build(mock_context(noop_assets()))
        .expect("the application under test should build")
        .run(|_, event| {
            if matches!(event, RunEvent::Exit) {
                println!("exit");
            }
        });
}

fn events_when_quitting(scenario: &str) -> Vec<String> {
    let deadline = Instant::now() + TIME_LIMIT;
    let mut application = RunningApplication::launch(scenario);

    let mut events = vec![application
        .next_event(deadline)
        .expect("the application should start")];
    application.ask_to_quit(deadline);
    while let Some(event) = application.next_event(deadline) {
        events.push(event);
    }

    let status = application
        .process
        .wait()
        .expect("the application's exit status should be readable");
    assert!(status.success(), "{scenario}: {status} after {events:?}");
    events
}

struct RunningApplication {
    process: Child,
    events: Receiver<String>,
}

impl RunningApplication {
    fn launch(scenario: &str) -> Self {
        let executable = env::current_exe().expect("the test should know its own path");
        let mut process = Command::new(executable)
            .env(SCENARIO_VARIABLE, scenario)
            .stdout(Stdio::piped())
            .spawn()
            .expect("the application under test should launch");
        let output = process.stdout.take().expect("standard output is piped");

        let (sender, events) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self { process, events }
    }

    /// The next reported event, or `None` once the application has ended.
    fn next_event(&self, deadline: Instant) -> Option<String> {
        let time_left = deadline.saturating_duration_since(Instant::now());
        match self.events.recv_timeout(time_left) {
            Ok(event) => Some(event),
            Err(RecvTimeoutError::Disconnected) => None,
            Err(RecvTimeoutError::Timeout) => panic!("the application did not quit in time"),
        }
    }

    /// Sends the same quit request as the Dock.
    fn ask_to_quit(&self, deadline: Instant) {
        let process_id = i32::try_from(self.process.id()).expect("a process ID fits in pid_t");
        while !NSRunningApplication::runningApplicationWithProcessIdentifier(process_id)
            .is_some_and(|application| application.terminate())
        {
            assert!(
                Instant::now() < deadline,
                "macOS did not accept the quit request"
            );
            thread::sleep(POLL_INTERVAL);
        }
    }
}

impl Drop for RunningApplication {
    fn drop(&mut self) {
        // Both fail harmlessly when the application has already ended.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
