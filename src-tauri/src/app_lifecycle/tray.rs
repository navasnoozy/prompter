use log::{info, warn};
use tauri::{
    menu::{MenuBuilder, MenuItem, MenuItemBuilder},
    tray::TrayIconBuilder,
    AppHandle, Manager, Runtime,
};

use super::{request_activation, ActivationSource};
use crate::quick_capture;

const TRAY_ID: &str = "prompter-tray";
const MENU_OPEN: &str = "open";
const MENU_QUIT: &str = "quit";

/// The menu item that says how to start Quick Capture.
struct ShortcutItem<R: Runtime>(MenuItem<R>);

/// Installs the menu-bar status item that keeps the background app
/// discoverable after the window is closed. Failure is non-fatal: the app
/// still works through the Dock and the global shortcut.
pub(crate) fn install_tray<R: Runtime>(app: &AppHandle<R>) {
    match build_tray(app) {
        Ok(()) => info!(
            target: "prompter::lifecycle",
            "event=tray_install outcome=success"
        ),
        Err(error) => warn!(
            target: "prompter::lifecycle",
            "event=tray_install outcome=failure reason={error}"
        ),
    }
}

fn build_tray<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let open = MenuItemBuilder::with_id(MENU_OPEN, "Open Prompter").build(app)?;
    // Quick Capture fills in the shortcut once it has tried to register it.
    let shortcut = MenuItemBuilder::with_id("shortcut-hint", "Quick Capture")
        .enabled(false)
        .build(app)?;
    let quit = MenuItemBuilder::with_id(MENU_QUIT, "Quit Prompter").build(app)?;
    let menu = MenuBuilder::new(app)
        .item(&open)
        .separator()
        .item(&shortcut)
        .separator()
        .item(&quit)
        .build()?;

    TrayIconBuilder::with_id(TRAY_ID)
        .title("✦")
        .tooltip("Prompter")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_OPEN => {
                if let Err(error) = request_activation(app, ActivationSource::TrayOpen) {
                    warn!(
                        target: "prompter::lifecycle",
                        "event=tray_open_failed reason={error}"
                    );
                }
            }
            // Quitting during an active Quick Capture defers until its guarded
            // clipboard transaction and restore attempt finish; the waiter
            // exits on its own.
            MENU_QUIT if !quick_capture::defer_exit_if_capturing(app) => app.exit(0),
            _ => {}
        })
        .build(app)?;

    app.manage(ShortcutItem(shortcut));
    Ok(())
}

/// Changes what the menu-bar menu says about Quick Capture. Waits for the main
/// thread, so the caller must not hold a lock that the main thread may need.
pub(crate) fn set_tray_shortcut_text<R: Runtime>(app: &AppHandle<R>, text: &str) {
    // Without a menu-bar item there is nothing to change.
    let Some(item) = app.try_state::<ShortcutItem<R>>() else {
        return;
    };
    if let Err(error) = item.0.set_text(text) {
        warn!(
            target: "prompter::lifecycle",
            "event=tray_shortcut_update outcome=failure reason={error}"
        );
    }
}
