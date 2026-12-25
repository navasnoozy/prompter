mod macos;
mod system_quit;
mod webview_navigation;

pub(crate) use macos::{
    apply_provider_corner_radius, configure_main_window_active_space, open_in_default_browser,
    pin_provider_webview_edges,
};
pub(crate) use system_quit::hold_system_quit_while;
pub(crate) use webview_navigation::{
    control_provider_navigation, detach_provider_navigation_observer, observe_provider_navigation,
    NativeNavigationAction, NativeNavigationSnapshot,
};
