//! Prompter is a macOS-only application: Quick Capture, window lifecycle, and
//! the embedded provider panes all depend on AppKit behavior, so the crate
//! makes no attempt to compile for other platforms.

mod app_lifecycle;
mod app_shortcuts;
#[cfg(test)]
mod contract;
mod panic_log;
mod platform;
mod prompt;
mod provider;
mod quick_capture;
mod settings;

pub(crate) const MAIN_WINDOW_LABEL: &str = "main";

use app_lifecycle::{
    get_app_lifecycle_status, open_text_cursor_settings, set_launch_at_login, ActivationSource,
    AppLifecycleCoordinator, PendingClose,
};
use provider::{
    control_provider_navigation, get_provider_navigation_state, open_provider_new_chat,
    place_prompt, resize_provider_webview, set_provider_visibility, show_provider_webview,
    ProviderPanes, ProviderPlacement,
};
use quick_capture::{
    acknowledge_quick_capture_outcomes, get_quick_capture_status, list_quick_capture_outcomes,
    open_quick_capture_settings, read_clipboard_text, request_quick_capture_permission,
    reset_quick_capture_shortcut, retry_quick_capture_registration, set_quick_capture_shortcut,
    QuickCaptureCoordinator,
};
use settings::{load_settings, save_settings, SettingsCoordinator};

include!("command_manifest.rs");

pub fn run() {
    panic_log::install();

    let app = tauri::Builder::default()
        .menu(app_shortcuts::build_menu)
        .on_menu_event(app_shortcuts::handle_menu_event)
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            app_lifecycle::handle_second_instance(app, &args);
        }))
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                // Prompter's own targets log at Info+; framework targets are
                // kept only at Warn+ so plugin/webview failures stay visible.
                .filter(|metadata| {
                    metadata.target().starts_with("prompter")
                        || metadata.level() <= log::Level::Warn
                })
                .max_file_size(2_000_000)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepOne)
                .build(),
        )
        .plugin(quick_capture::shortcut_plugin())
        // `tauri-plugin-window-state` is deliberately absent. It persists the
        // window's frame in physical pixels without recording the scale factor
        // it measured them at, and validates them against monitor rectangles
        // scaled by a *different* factor, so on a mixed-DPI desktop it both
        // corrupts the frame and fails to notice. `app_lifecycle` owns the
        // frame instead, in logical points; see `window_geometry`.
        .manage(ProviderPanes::default())
        .manage(ProviderPlacement::default())
        .manage(AppLifecycleCoordinator::default())
        .manage(PendingClose::default())
        .manage(QuickCaptureCoordinator::default())
        .manage(SettingsCoordinator::default())
        .invoke_handler(app_command_handler!())
        .on_window_event(app_lifecycle::handle_window_event)
        .setup(|app| {
            app_lifecycle::apply_chosen_appearance(app.handle());
            let autostart_available = app_lifecycle::install_autostart_plugin(app.handle());
            app_lifecycle::initialize(app.handle(), autostart_available);
            app_lifecycle::install_tray(app.handle());
            app_lifecycle::install_quit_guard(app.handle());
            quick_capture::initialize(app.handle());
            // After a quiet start at login, nobody may want the page for hours.
            if app_lifecycle::is_main_window_shown(app.handle()) {
                provider::preload(app.handle());
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Prompter");

    app.run(|app, event| match event {
        tauri::RunEvent::Reopen { .. } => {
            if let Err(error) = app_lifecycle::request_activation(app, ActivationSource::DockReopen)
            {
                log::warn!(
                    target: "prompter::lifecycle",
                    "event=dock_reopen_failed reason={error}"
                );
            }
        }
        tauri::RunEvent::ExitRequested {
            code: None, api, ..
        } => {
            quick_capture::handle_exit_requested(app, &api);
        }
        // `Exit` rather than `ExitRequested`: quitting from the tray calls
        // `AppHandle::exit(0)`, which raises `ExitRequested { code: Some(0) }`
        // and so never reached the arm above, and a quit that macOS starts does
        // not raise it at all. Every termination path that runs the event
        // loop's teardown reaches this one.
        tauri::RunEvent::Exit => {
            app_lifecycle::persist_window_geometry(app);
            settings::finish_saves(app);
        }
        _ => {}
    });
}

#[cfg(test)]
mod command_manifest_tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{contract, APP_COMMAND_NAMES};

    /// The Finder can leave a `.DS_Store` in any folder.
    fn file_names(directory: &str) -> BTreeSet<String> {
        std::fs::read_dir(directory)
            .expect("the folder should be readable")
            .map(|entry| entry.expect("the folder should be readable").file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| name != ".DS_Store")
            .collect()
    }

    /// The names of the arguments each command takes from the frontend. Only
    /// the source tells them: Tauri keeps them inside the code it generates.
    fn arguments_of_every_command() -> BTreeMap<String, BTreeSet<String>> {
        let sources = [
            include_str!("app_lifecycle/mod.rs"),
            include_str!("provider/commands.rs"),
            include_str!("provider/navigation.rs"),
            include_str!("quick_capture/mod.rs"),
            include_str!("settings/mod.rs"),
        ];
        let commands = sources
            .iter()
            .flat_map(|source| source.split("#[tauri::command]").skip(1));
        commands
            .map(|code| {
                let (_, code) = code.split_once("fn ").unwrap();
                let (name, code) = code.split_once('(').unwrap();
                let (parameters, _) = code.split_once(')').unwrap();
                // "app: AppHandle, request_id: String" becomes "app",
                // "AppHandle, request_id" and "String".
                let pieces: Vec<&str> = parameters.split(": ").collect();
                let arguments = pieces
                    .windows(2)
                    .filter(|pair| !pair[1].starts_with("AppHandle"))
                    .filter(|pair| !pair[1].starts_with("State<"))
                    .map(|pair| camel_case(pair[0].split_whitespace().last().unwrap()))
                    .collect();
                (name.replace("<R: Runtime>", ""), arguments)
            })
            .collect()
    }

    fn camel_case(name: &str) -> String {
        let mut words = name.split('_');
        let first = words.next().unwrap().to_string();
        words.fold(first, |name, word| {
            name + &word[..1].to_uppercase() + &word[1..]
        })
    }

    /// Tauri ignores an argument that a command does not have and takes a
    /// missing optional one as `None`, so a renamed one would go unnoticed.
    #[test]
    fn the_frontend_knows_every_command_and_its_arguments() {
        let agreed: BTreeMap<String, BTreeSet<String>> = contract::section("commands")
            .into_iter()
            .map(|(command, example)| {
                let arguments = example.as_object().unwrap().keys().cloned().collect();
                (command, arguments)
            })
            .collect();
        assert_eq!(arguments_of_every_command(), agreed);

        let names: BTreeSet<&str> = APP_COMMAND_NAMES.iter().copied().collect();
        assert!(agreed.keys().eq(names.iter()), "{names:?}");
    }

    #[test]
    fn capability_command_permissions_match_the_native_manifest() {
        let mut capability: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        let permissions = capability["permissions"].as_array().unwrap();
        let actual: BTreeSet<String> = permissions
            .iter()
            .map(|permission| permission.as_str().unwrap().to_string())
            .collect();
        let mut expected: BTreeSet<String> = APP_COMMAND_NAMES
            .iter()
            .map(|command| format!("allow-{}", command.replace('_', "-")))
            .collect();
        expected.insert("core:event:allow-listen".into());
        expected.insert("core:event:allow-unlisten".into());
        // The sidebar's title strip drives the window drag itself rather than
        // through `data-tauri-drag-region`, whose handler skips any press that
        // lands inside the system double-click interval and so strands a window
        // half-way through a nudge.
        expected.insert("core:window:allow-start-dragging".into());
        // Lets Settings change the appearance of the whole application.
        expected.insert("core:app:allow-set-app-theme".into());

        assert_eq!(actual, expected);
        assert_eq!(permissions.len(), expected.len(), "duplicate permission");

        // Who gets them. `windows` would match the provider panes as well, which
        // live in the same window, and `remote` would let a website in.
        for described in ["$schema", "identifier", "description", "permissions"] {
            capability.remove(described);
        }
        assert_eq!(
            serde_json::Value::from(capability),
            serde_json::json!({ "webviews": ["main"], "platforms": ["macOS"] })
        );
    }

    /// Tauri adds up every capability it finds, so the test above says nothing
    /// about a second one.
    #[test]
    fn there_is_only_one_capability() {
        let files = file_names(concat!(env!("CARGO_MANIFEST_DIR"), "/capabilities"));
        assert_eq!(files, BTreeSet::from(["default.json".into()]));

        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(
            config["app"]["security"]["capabilities"],
            serde_json::json!(null)
        );
    }

    /// The build writes one file per command and never removes one, so a
    /// deleted command would leave its permission behind.
    #[test]
    fn generated_permissions_match_the_native_manifest() {
        let actual = file_names(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/permissions/autogenerated"
        ));
        let expected: BTreeSet<String> = APP_COMMAND_NAMES
            .iter()
            .map(|command| format!("{command}.toml"))
            .collect();

        assert_eq!(actual, expected);
    }
}
