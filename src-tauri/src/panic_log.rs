//! Records a panic in the log file, so a crash of a released app can be traced.

use std::{any::Any, panic};

/// Installs the panic handler. Call it before Tauri's setup, so it also covers
/// panics while plugins start.
pub(crate) fn install() {
    panic::set_hook(Box::new(|info| {
        let location = info.location().map_or_else(
            || "unknown location".to_string(),
            |location| {
                format!(
                    "{}:{}:{}",
                    location.file(),
                    location.line(),
                    location.column()
                )
            },
        );
        // The terminal gets the whole message, also before the log exists.
        eprintln!("Prompter {info}");
        // `scripts/check-app.sh` looks for this event.
        log::error!(
            target: "prompter::panic",
            "event=unrecoverable_panic location={location} message={}",
            loggable_message(info.payload())
        );
    }));
}

/// A message that was put together at run time can contain the text the code
/// was working on, and prompts and clipboard text must never reach the log. A
/// fixed text comes from the source code.
fn loggable_message(payload: &(dyn Any + Send)) -> &'static str {
    payload
        .downcast_ref::<&'static str>()
        .copied()
        .unwrap_or("not logged, because it may contain user text")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload_of(code: fn()) -> Box<dyn Any + Send> {
        panic::catch_unwind(code).expect_err("the code should panic")
    }

    fn refuse(prompt: &str) -> Result<(), String> {
        Err(format!("cannot use {prompt}"))
    }

    #[test]
    fn only_messages_from_the_source_code_are_logged() {
        let fixed = payload_of(|| panic!("the pane has no window"));
        assert_eq!(loggable_message(&*fixed), "the pane has no window");

        let formatted = payload_of(|| {
            let prompt = String::from("private prompt");
            panic!("could not parse {prompt}");
        });
        assert!(!loggable_message(&*formatted).contains("private"));

        let from_result = payload_of(|| {
            refuse("private prompt").expect("the prompt should be valid");
        });
        assert!(!loggable_message(&*from_result).contains("private"));
    }
}
