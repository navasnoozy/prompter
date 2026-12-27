use objc2_foundation::{NSOperatingSystemVersion, NSProcessInfo};

use super::open_url;

/// macOS 26 calls itself 16 in an app that was built with an older SDK, and no
/// version lies between 15 and 26. So 16 is right for every build.
const FIRST_VERSION_WITH_MOTION: NSOperatingSystemVersion = NSOperatingSystemVersion {
    majorVersion: 16,
    minorVersion: 0,
    patchVersion: 0,
};

/// Opens the page of System Settings that has "Prefer non-blinking cursor".
pub(crate) fn open_text_cursor_settings() -> Result<(), String> {
    let has_motion =
        NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(FIRST_VERSION_WITH_MOTION);
    open_url(text_cursor_settings_url(has_motion))
}

/// The switch moved from Display to Motion in macOS 26. Apple does not document
/// these addresses. An unknown page name opens the Accessibility overview.
fn text_cursor_settings_url(has_motion: bool) -> &'static str {
    if has_motion {
        "x-apple.systempreferences:com.apple.Accessibility-Settings.extension?AX_FEATURE_MOTION"
    } else {
        "x-apple.systempreferences:com.apple.Accessibility-Settings.extension?Seeing_Display"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_the_page_that_has_the_switch() {
        assert!(text_cursor_settings_url(true).ends_with("?AX_FEATURE_MOTION"));
        assert!(text_cursor_settings_url(false).ends_with("?Seeing_Display"));
    }
}
