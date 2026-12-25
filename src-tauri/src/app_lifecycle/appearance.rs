//! Light or dark, for the whole application.

use log::info;
use tauri::{AppHandle, Runtime, Theme};

use crate::settings;

/// Gives everything the application shows the appearance chosen in Settings:
/// its windows, its menus and the pages in it. It runs before the window is
/// shown, so nothing is drawn in the other one first. When the choice changes
/// later, the frontend reaches the same Tauri function through its own command.
pub(crate) fn apply_chosen<R: Runtime>(app: &AppHandle<R>) {
    let choice = settings::read_string(app, settings::THEME_KEY);
    let theme = choice.as_deref().and_then(chosen_theme);
    app.set_theme(theme);
    // `scripts/check-app-starts.sh` waits for this event.
    info!(
        target: "prompter::lifecycle",
        "event=appearance_applied theme={theme:?}"
    );
}

/// `None` follows macOS, which is also right for a choice that this version
/// does not know.
fn chosen_theme(choice: &str) -> Option<Theme> {
    match choice {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract;

    #[test]
    fn only_light_and_dark_replace_the_macos_setting() {
        let choices = contract::entry("values", "theme");
        let themes: Vec<_> = choices
            .as_array()
            .expect("the choices should be a list")
            .iter()
            .filter_map(|choice| choice.as_str())
            .map(|choice| (choice, chosen_theme(choice)))
            .collect();

        assert_eq!(
            themes,
            [
                ("system", None),
                ("light", Some(Theme::Light)),
                ("dark", Some(Theme::Dark)),
            ]
        );
        assert_eq!(chosen_theme("sepia"), None);
    }
}
