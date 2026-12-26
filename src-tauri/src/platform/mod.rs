mod hidden_app;
mod keyboard_focus;
mod macos;
mod main_window;
mod provider_pane;
mod system_quit;
mod webview_navigation;

pub(crate) use hidden_app::rest_while_hidden;
pub(crate) use keyboard_focus::{focus_interface, hide_provider_pane};
pub(crate) use macos::{configure_main_window_active_space, open_in_default_browser};
pub(crate) use provider_pane::prepare_provider_pane;
pub(crate) use system_quit::hold_system_quit_while;
pub(crate) use webview_navigation::{
    control_provider_navigation, detach_provider_navigation_observer, observe_provider_navigation,
    NativeNavigationAction, NativeNavigationSnapshot,
};
