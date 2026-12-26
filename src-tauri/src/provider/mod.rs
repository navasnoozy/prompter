//! Embedded provider panes: configuration, geometry, the state of each pane,
//! the `prompter://` response bridge, and the Tauri commands that manage the
//! WebViews.

mod bridge;
mod commands;
mod config;
mod error;
mod geometry;
mod navigation;
mod new_chat;
mod panes;
pub(crate) mod placement;
mod preload;
mod webview;

pub(crate) use commands::{
    open_provider_new_chat, place_prompt, resize_provider_webview, set_provider_visibility,
    show_provider_webview,
};
pub(crate) use navigation::{control_provider_navigation, get_provider_navigation_state};
pub(crate) use panes::ProviderPanes;
pub(crate) use placement::{schedule_refresh as schedule_placement_refresh, ProviderPlacement};
pub(crate) use preload::preload;
