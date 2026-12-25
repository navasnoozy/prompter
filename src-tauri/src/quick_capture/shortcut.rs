//! Parsing, validation, normalization, and macOS rendering for the
//! user-configurable Quick Capture shortcut.
//!
//! Accelerators cross two trust boundaries: they arrive from the webview and
//! they are persisted between runs. Both paths funnel through [`resolve`], so
//! a value that reaches the shortcut manager has already been parsed, checked
//! for a guarding modifier, and rewritten into one canonical spelling.

use std::str::FromStr;

use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut};

/// Used until the user chooses their own, and restored by "Use default".
pub(crate) const DEFAULT_ACCELERATOR: &str = "CommandOrControl+Shift+P";

/// Accelerators are attacker-influenced input from the webview, so length is
/// bounded before the parser sees them.
const MAX_ACCELERATOR_BYTES: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShortcutRejection {
    /// Not a key combination this platform can express.
    Unreadable,
    /// Parsed, but would swallow ordinary typing everywhere on the system.
    MissingModifier,
    /// ⌘C, which Quick Capture presses itself. It would only trigger itself, and
    /// no app could copy any more.
    UsedToCopy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedShortcut {
    pub(crate) shortcut: Shortcut,
    /// Canonical spelling. Stable across restarts and safe to persist.
    pub(crate) accelerator: String,
    /// Glyphs ordered the way macOS orders them.
    pub(crate) display: String,
}

/// Shift is deliberately excluded: on its own it still produces ordinary
/// characters, so a Shift-only global shortcut would intercept typing.
fn has_guarding_modifier(mods: Modifiers) -> bool {
    mods.intersects(Modifiers::SUPER | Modifiers::CONTROL | Modifiers::ALT)
}

pub(crate) fn resolve(accelerator: &str) -> Result<ResolvedShortcut, ShortcutRejection> {
    if accelerator.len() > MAX_ACCELERATOR_BYTES {
        return Err(ShortcutRejection::Unreadable);
    }

    let shortcut = Shortcut::from_str(accelerator).map_err(|_| ShortcutRejection::Unreadable)?;
    if !has_guarding_modifier(shortcut.mods) {
        return Err(ShortcutRejection::MissingModifier);
    }
    if shortcut.mods == Modifiers::SUPER && shortcut.key == Code::KeyC {
        return Err(ShortcutRejection::UsedToCopy);
    }

    Ok(ResolvedShortcut {
        // `Shortcut` round-trips through its own `Display`, so this collapses
        // every accepted spelling of a combination onto one stored form.
        accelerator: shortcut.to_string(),
        display: display_for(&shortcut),
        shortcut,
    })
}

pub(crate) fn default_resolved() -> ResolvedShortcut {
    resolve(DEFAULT_ACCELERATOR)
        .expect("the compiled-in default accelerator must always be resolvable")
}

/// Apple orders modifiers Control, Option, Shift, Command regardless of how
/// the user pressed them.
fn display_for(shortcut: &Shortcut) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(5);
    if shortcut.mods.contains(Modifiers::CONTROL) {
        parts.push("⌃".to_string());
    }
    if shortcut.mods.contains(Modifiers::ALT) {
        parts.push("⌥".to_string());
    }
    if shortcut.mods.contains(Modifiers::SHIFT) {
        parts.push("⇧".to_string());
    }
    if shortcut.mods.contains(Modifiers::SUPER) {
        parts.push("⌘".to_string());
    }
    parts.push(key_label(shortcut.key));
    parts.join(" ")
}

fn key_label(code: Code) -> String {
    // `Code` renders as its W3C name, which already reads correctly for
    // function keys and is a sound fallback for anything unlisted below.
    let name = code.to_string();
    if let Some(letter) = name.strip_prefix("Key") {
        return letter.to_string();
    }
    if let Some(digit) = name.strip_prefix("Digit") {
        return digit.to_string();
    }

    match code {
        Code::Space => "Space".to_string(),
        Code::Enter | Code::NumpadEnter => "↩".to_string(),
        Code::Tab => "⇥".to_string(),
        Code::Escape => "⎋".to_string(),
        Code::Backspace => "⌫".to_string(),
        Code::Delete => "⌦".to_string(),
        Code::ArrowUp => "↑".to_string(),
        Code::ArrowDown => "↓".to_string(),
        Code::ArrowLeft => "←".to_string(),
        Code::ArrowRight => "→".to_string(),
        Code::Home => "↖".to_string(),
        Code::End => "↘".to_string(),
        Code::PageUp => "⇞".to_string(),
        Code::PageDown => "⇟".to_string(),
        Code::Minus => "-".to_string(),
        Code::Equal => "=".to_string(),
        Code::BracketLeft => "[".to_string(),
        Code::BracketRight => "]".to_string(),
        Code::Backslash => "\\".to_string(),
        Code::Semicolon => ";".to_string(),
        Code::Quote => "'".to_string(),
        Code::Comma => ",".to_string(),
        Code::Period => ".".to_string(),
        Code::Slash => "/".to_string(),
        Code::Backquote => "`".to_string(),
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract;

    #[test]
    fn the_compiled_in_default_is_resolvable_and_guarded() {
        assert!(has_guarding_modifier(default_resolved().shortcut.mods));
    }

    /// While the user records a shortcut, the frontend renders it on its own.
    /// Both sides have to write and show it the same way, or the text would
    /// change as soon as it is saved.
    #[test]
    fn a_shortcut_reads_the_same_on_both_sides() {
        for (accelerator, display) in contract::section("shortcuts") {
            let resolved = resolve(&accelerator)
                .unwrap_or_else(|rejection| panic!("{accelerator} was refused: {rejection:?}"));

            assert_eq!(resolved.accelerator, accelerator);
            assert_eq!(resolved.display, display, "{accelerator}");
        }
    }

    #[test]
    fn both_sides_refuse_the_same_shortcuts() {
        for (accelerator, reason) in contract::section("refusedShortcuts") {
            let expected = match reason.as_str() {
                Some("needs_modifier") => ShortcutRejection::MissingModifier,
                Some("used_to_copy") => ShortcutRejection::UsedToCopy,
                _ => panic!("unknown reason {reason}"),
            };
            assert_eq!(resolve(&accelerator), Err(expected), "{accelerator}");
        }
    }

    #[test]
    fn every_spelling_of_one_combination_normalizes_to_the_same_stored_form() {
        let written_by_the_frontend = resolve("super+shift+KeyP").expect("should resolve");
        let written_by_a_human = resolve("CommandOrControl+Shift+P").expect("should resolve");

        assert_eq!(
            written_by_the_frontend.accelerator,
            written_by_a_human.accelerator
        );
        assert_eq!(
            written_by_the_frontend.shortcut,
            written_by_a_human.shortcut
        );
    }

    #[test]
    fn a_persisted_accelerator_reloads_as_the_identical_shortcut() {
        // Storage round-tripping is what keeps a chosen shortcut working
        // across restarts, so it is asserted rather than assumed.
        for spelling in [
            "CommandOrControl+Shift+P",
            "Control+Alt+Shift+Super+KeyQ",
            "Alt+Space",
            "Command+ArrowUp",
            "Control+F5",
            "Cmd+Slash",
        ] {
            let first = resolve(spelling).expect("should resolve");
            let reloaded = resolve(&first.accelerator).expect("stored form should resolve");
            assert_eq!(first, reloaded, "{spelling} did not survive a round trip");
        }
    }

    #[test]
    fn combinations_that_would_intercept_typing_are_refused() {
        for typing in ["P", "Shift+P", "Shift+Space", "shift+KeyA"] {
            assert_eq!(
                resolve(typing),
                Err(ShortcutRejection::MissingModifier),
                "{typing} should not be accepted"
            );
        }
    }

    #[test]
    fn unreadable_accelerators_are_refused_without_panicking() {
        for malformed in [
            "",
            "+",
            "Command+",
            "Command+NotAKey",
            "Command+A+B",
            "Command+Shift",
        ] {
            assert_eq!(
                resolve(malformed),
                Err(ShortcutRejection::Unreadable),
                "{malformed} should not be accepted"
            );
        }
        assert_eq!(
            resolve(&"Command+Shift+".repeat(64)),
            Err(ShortcutRejection::Unreadable)
        );
    }

    #[test]
    fn modifier_glyphs_follow_the_macos_order_not_the_typed_order() {
        let resolved = resolve("Super+Shift+Alt+Control+KeyK").expect("should resolve");
        assert_eq!(resolved.display, "⌃ ⌥ ⇧ ⌘ K");
    }
}
