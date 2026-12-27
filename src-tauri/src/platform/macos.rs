use objc2_app_kit::{NSWindowCollectionBehavior, NSWorkspace};
use objc2_foundation::{NSString, NSURL};
use tauri::{Runtime, Window};

use super::main_window::native_window;

/// Makes the permanent main window follow the user to their active macOS Space.
///
/// This is a one-time AppKit policy. It preserves one real window (and its child
/// provider WebViews) instead of cloning the window or showing it on every Space.
pub(crate) fn configure_main_window_active_space<R: Runtime>(
    window: &Window<R>,
) -> Result<(), String> {
    let native_window = native_window(window)?;
    let behavior = behavior_for_active_space(native_window.collectionBehavior());
    native_window.setCollectionBehavior(behavior);
    Ok(())
}

fn behavior_for_active_space(
    mut behavior: NSWindowCollectionBehavior,
) -> NSWindowCollectionBehavior {
    behavior.remove(NSWindowCollectionBehavior::CanJoinAllSpaces);
    behavior.insert(NSWindowCollectionBehavior::MoveToActiveSpace);
    behavior
}

/// Opens `url` with the app that macOS has for it.
pub(crate) fn open_url(url: &str) -> Result<(), String> {
    let value = NSString::from_str(url);
    let native_url =
        NSURL::URLWithString(&value).ok_or_else(|| "the URL could not be parsed".to_string())?;

    if NSWorkspace::sharedWorkspace().openURL(&native_url) {
        Ok(())
    } else {
        Err("macOS declined to open the URL".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_space_policy_replaces_all_spaces_and_preserves_other_behaviors() {
        let original = NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Managed
            | NSWindowCollectionBehavior::FullScreenPrimary;

        let configured = behavior_for_active_space(original);

        assert!(configured.contains(NSWindowCollectionBehavior::MoveToActiveSpace));
        assert!(!configured.contains(NSWindowCollectionBehavior::CanJoinAllSpaces));
        assert!(configured.contains(NSWindowCollectionBehavior::Managed));
        assert!(configured.contains(NSWindowCollectionBehavior::FullScreenPrimary));
    }

    #[test]
    fn active_space_policy_is_idempotent() {
        let original = NSWindowCollectionBehavior::MoveToActiveSpace
            | NSWindowCollectionBehavior::ParticipatesInCycle;

        assert_eq!(
            behavior_for_active_space(behavior_for_active_space(original)),
            original
        );
    }
}
