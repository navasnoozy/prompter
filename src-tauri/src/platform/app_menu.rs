//! Lets AppKit check the commands in the app's own menu.

use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;

/// Lets AppKit turn off the commands that cannot work at the moment, as it does
/// in other apps.
///
/// Tauri's menu library keeps AppKit from it. "Hide Prompter" could then be
/// chosen in full screen too. If no other app has a window at that moment, macOS
/// leaves the window on the screen and gives the keyboard to another app.
pub(crate) fn let_appkit_check_the_app_menu() -> Result<(), String> {
    let main_thread =
        MainThreadMarker::new().ok_or_else(|| "the menu belongs to the main thread".to_string())?;
    NSApplication::sharedApplication(main_thread)
        .mainMenu()
        .and_then(|menu| menu.itemAtIndex(0))
        .and_then(|item| item.submenu())
        .ok_or_else(|| "the app has no menu of its own".to_string())?
        .setAutoenablesItems(true);
    Ok(())
}
