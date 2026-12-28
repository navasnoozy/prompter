mod app_menu;
mod full_screen;
mod hidden_app;
mod keyboard_focus;
mod macos;
mod main_window;
mod provider_pane;
mod system_quit;
mod system_settings;
mod webview_navigation;

pub(crate) use app_menu::let_appkit_check_the_app_menu;
pub(crate) use full_screen::{allow_full_screen, leave_full_screen, when_full_screen_settles};
pub(crate) use hidden_app::rest_while_hidden;
pub(crate) use keyboard_focus::{focus_interface, hide_provider_pane};
pub(crate) use macos::{configure_main_window_active_space, open_url};
pub(crate) use provider_pane::prepare_provider_pane;
pub(crate) use system_quit::hold_system_quit_while;
pub(crate) use system_settings::open_text_cursor_settings;
pub(crate) use webview_navigation::{
    control_provider_navigation, detach_provider_navigation_observer, observe_provider_navigation,
    NativeNavigationAction, NativeNavigationSnapshot,
};
