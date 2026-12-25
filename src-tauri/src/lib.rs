//! Prompter is a macOS-only application: Quick Capture, window lifecycle, and
//! the embedded provider panes all depend on AppKit behavior, so the crate
//! makes no attempt to compile for other platforms.

mod app_lifecycle;
mod app_shortcuts;
mod platform;
mod prompt;
mod provider;
mod quick_capture;
mod settings;

pub(crate) const MAIN_WINDOW_LABEL: &str = "main";

use app_lifecycle::{
    get_app_lifecycle_status, set_launch_at_login, ActivationSource, AppLifecycleCoordinator,
};
use provider::{
    control_provider_navigation, get_provider_navigation_state, open_provider_new_chat,
    place_prompt, resize_provider_webview, set_provider_visibility, show_provider_webview,
    ProviderLifecycle, ProviderNavigationCoordinator, ProviderPlacement,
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
    // Install a structured panic handler before any Tauri setup. This ensures
    // panics during plugin initialization or objc2 FFI are captured in the
    // rotating log file, making post-mortem debugging possible for shipped builds.
    std::panic::set_hook(Box::new(|info| {
        let location = info.location().map_or_else(
            || "unknown location".to_string(),
            |loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()),
        );
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(|s| s.as_str()))
            .unwrap_or("unknown cause");
        // eprintln ensures the message reaches stderr even if the log plugin
        // hasn't initialized yet.
        eprintln!("Prompter fatal panic at {location}: {message}");
        log::error!(
            target: "prompter::panic",
            "event=unrecoverable_panic location={location} message={message}"
        );
    }));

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
        .manage(ProviderLifecycle::default())
        .manage(ProviderPlacement::default())
        .manage(ProviderNavigationCoordinator::default())
        .manage(AppLifecycleCoordinator::default())
        .manage(QuickCaptureCoordinator::default())
        .manage(SettingsCoordinator::default())
        .invoke_handler(app_command_handler!())
        .on_window_event(app_lifecycle::handle_window_event)
        .setup(|app| {
            let autostart_available = app_lifecycle::install_autostart_plugin(app.handle());
            app_lifecycle::initialize(app.handle(), autostart_available);
            app_lifecycle::install_tray(app.handle());
            app_lifecycle::install_quit_guard(app.handle());
            quick_capture::initialize(app.handle());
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
        tauri::RunEvent::Exit => app_lifecycle::persist_window_geometry(app),
        _ => {}
    });
}

#[cfg(test)]
mod command_manifest_tests {
    use std::collections::BTreeSet;

    use super::APP_COMMAND_NAMES;

    #[test]
    fn capability_command_permissions_match_the_native_manifest() {
        let capability: serde_json::Value =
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

        assert_eq!(actual, expected);
        assert_eq!(permissions.len(), expected.len(), "duplicate permission");
        assert_eq!(capability["webviews"], serde_json::json!(["main"]));
        assert_eq!(capability["platforms"], serde_json::json!(["macOS"]));
    }

    /// The build writes one file per command and never removes one, so a
    /// deleted command would leave its permission behind.
    #[test]
    fn generated_permissions_match_the_native_manifest() {
        let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/permissions/autogenerated");
        let actual: BTreeSet<String> = std::fs::read_dir(directory)
            .expect("the build generates the permissions")
            .map(|entry| entry.expect("the folder should be readable").file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        let expected: BTreeSet<String> = APP_COMMAND_NAMES
            .iter()
            .map(|command| format!("{command}.toml"))
            .collect();

        assert_eq!(actual, expected);
    }
}
