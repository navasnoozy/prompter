//! Keeps every provider pane where the layout says it belongs.
//!
//! Placement is owned by the backend, not by the frontend that measures it.
//! The frontend can only observe DOM layout; it cannot see a window resize that
//! AppKit has already applied to the native view tree, and its
//! `requestAnimationFrame` callbacks are throttled — or suspended outright —
//! while the window is occluded or hidden to the tray. A pane whose position
//! depends on those callbacks is a pane that drifts.
//!
//! So the frontend reports what the layout wants, once, whenever it changes;
//! the backend remembers it as edge insets and re-derives the native rect from
//! the live surface whenever the window's own geometry moves. A rect is never
//! kept, because the window may have another size by the time it is used.
//!
//! A new layout is taken over on the main thread, where nothing can come between
//! measuring the window and placing a pane in it. A pane that is created or
//! shown is placed from a worker thread, and there the two are separate requests
//! to the main thread. The window can change between them: a restored-maximized
//! launch dispatches its zoom asynchronously, so this is not a rare case. The
//! pane then ends short of its room or beyond it. So a refresh on the main
//! thread follows every such placement, and every change of the window.

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};

use log::{debug, info, warn};
use tauri::{AppHandle, Manager, Rect, Runtime, Webview};

use super::{
    config::Provider,
    error::{ProviderCommandError, ProviderErrorCode},
    geometry::{self, HostSurface, PaneInsets},
};
use crate::MAIN_WINDOW_LABEL;

/// A live window drag emits a resize event per frame. One correction pass for
/// all events of this time is enough, because the pane's autoresizing mask
/// tracks the window natively for every frame.
const REFRESH_COALESCE: Duration = Duration::from_millis(32);

/// The layout each provider pane was last asked for, in a form that outlives
/// the window size it was measured at.
///
/// Insets are deliberately not forgotten when a pane closes: they describe the
/// shell's layout, not the pane's lifetime, and a pane that is recreated lands
/// in the same place it left. A refresh with no live WebView is simply skipped.
#[derive(Default)]
pub(crate) struct ProviderPlacement {
    insets: Mutex<HashMap<Provider, PaneInsets>>,
    refresh_pending: AtomicBool,
    /// The last surface origin that was reported. Held so the log records the
    /// measurement once and on every change, rather than on every placement.
    reported_origin: Mutex<Option<(f64, f64)>>,
}

impl ProviderPlacement {
    fn remember(&self, provider: Provider, insets: PaneInsets) {
        self.lock().insert(provider, insets);
    }

    /// Where a pane belongs on a surface: in the room that the interface leaves
    /// for it, or out of sight until the interface has reported that room.
    fn rect(&self, provider: Provider, surface: HostSurface) -> Result<Rect, ProviderCommandError> {
        match self.lock().get(&provider) {
            Some(insets) => insets.resolve(surface),
            None => surface.out_of_sight(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Provider, PaneInsets>> {
        self.insets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Records the offset between the window's client area and the space panes
    /// are placed in, the first time it is measured and whenever it changes.
    ///
    /// This is the value that used to be inferred from window metrics, so it is
    /// worth having in the log of a shipped build: a title-bar style change or
    /// an AppKit revision shows up here as a number, not as a misplaced pane.
    /// It changes almost never, which is why reporting it is affordable.
    fn note_origin(&self, surface: HostSurface) {
        let origin = surface.origin();
        let mut reported = self
            .reported_origin
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *reported == Some(origin) {
            return;
        }
        *reported = Some(origin);
        info!(
            target: "prompter::provider",
            "event=pane_surface_measured origin_x={:.1} origin_y={:.1}",
            origin.0, origin.1
        );
    }
}

/// Takes over the room that the interface leaves for a pane. A pane that is
/// still being created goes there when it is ready. Runs on the main thread.
pub(crate) fn adopt<R: Runtime>(
    app: &AppHandle<R>,
    provider: Provider,
    insets: PaneInsets,
) -> Result<(), ProviderCommandError> {
    let insets = insets.checked()?;
    app.state::<ProviderPlacement>().remember(provider, insets);
    refresh(app);
    Ok(())
}

/// Where a pane belongs in the window as it is now.
pub(super) fn current<R: Runtime>(
    app: &AppHandle<R>,
    provider: Provider,
) -> Result<Rect, ProviderCommandError> {
    let surface = host_surface(app)?;
    app.state::<ProviderPlacement>().rect(provider, surface)
}

/// Places a pane where it belongs, from any thread. The refresh that follows
/// catches up with whatever changes meanwhile.
pub(crate) fn apply<R: Runtime>(
    app: &AppHandle<R>,
    provider: Provider,
    webview: &Webview<R>,
) -> Result<(), ProviderCommandError> {
    place(app, provider, webview)?;
    schedule_refresh(app);
    Ok(())
}

/// Places every live pane where it belongs by now, and says so if the platform
/// put it somewhere else. Runs on the main thread.
fn refresh<R: Runtime>(app: &AppHandle<R>) {
    for provider in Provider::ALL {
        let Some(webview) = app.get_webview(provider.config().webview_label) else {
            continue;
        };
        match place(app, provider, &webview) {
            Ok(wanted) => warn_if_misplaced(provider, &webview, wanted),
            // Mid-transition the window has no measurable surface. The event
            // that ends the transition brings another refresh.
            Err(error) => debug!(
                target: "prompter::provider",
                "event=pane_refresh_skipped reason={}", error.message
            ),
        }
    }
}

/// Schedules a refresh off the main thread so a burst of geometry events
/// collapses into a single pass.
///
/// Dispatching from a worker matters beyond coalescing: the window event that
/// triggers this is delivered from inside the event loop, and placement calls
/// made from there would re-enter it. Hopping threads turns the refresh into an
/// ordinary queued main-thread task instead.
pub(crate) fn schedule_refresh<R: Runtime>(app: &AppHandle<R>) {
    if app
        .state::<ProviderPlacement>()
        .refresh_pending
        .swap(true, Ordering::AcqRel)
    {
        return;
    }

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(REFRESH_COALESCE).await;
        // Cleared before the pass runs, so an event that arrives while it is
        // in flight schedules the follow-up it needs.
        app.state::<ProviderPlacement>()
            .refresh_pending
            .store(false, Ordering::Release);

        let handle = app.clone();
        if let Err(error) = app.run_on_main_thread(move || refresh(&handle)) {
            debug!(
                target: "prompter::provider",
                "event=pane_refresh_dispatch_failed reason={error}"
            );
        }
    });
}

fn place<R: Runtime>(
    app: &AppHandle<R>,
    provider: Provider,
    webview: &Webview<R>,
) -> Result<Rect, ProviderCommandError> {
    let wanted = current(app, provider)?;
    webview.set_bounds(wanted).map_err(|error| {
        ProviderCommandError::new(
            ProviderErrorCode::WebviewOperationFailed,
            format!("Could not resize the embedded browser: {error}"),
        )
    })?;
    Ok(wanted)
}

/// Warns about a pane that is somewhere else right after it was placed. The
/// tolerance absorbs pixel snapping, so this is never routine.
fn warn_if_misplaced<R: Runtime>(provider: Provider, webview: &Webview<R>, wanted: Rect) {
    let (Some(scale), Ok(actual)) = (geometry::scale_factor(webview), webview.bounds()) else {
        return;
    };
    if !geometry::placement_matches(wanted, actual, scale) {
        warn!(
            target: "prompter::provider",
            "event=pane_placement_unconfirmed provider={} actual={} wanted={}",
            provider.config().webview_label,
            geometry::describe(actual, scale),
            geometry::describe(wanted, scale)
        );
    }
}

/// Measures the surface the panes are placed into, from the main WebView.
fn host_surface<R: Runtime>(app: &AppHandle<R>) -> Result<HostSurface, ProviderCommandError> {
    let main = app.get_webview(MAIN_WINDOW_LABEL).ok_or_else(|| {
        ProviderCommandError::new(
            ProviderErrorCode::WindowMissing,
            "The Prompter window was not found.",
        )
    })?;
    let surface = geometry::measure_host_surface(&main)?;
    app.state::<ProviderPlacement>().note_origin(surface);
    Ok(surface)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::provider::geometry::tests::SURFACE;

    fn insets(top: f64) -> PaneInsets {
        serde_json::from_value(json!({ "left": 283, "top": top, "right": 13, "bottom": 164 }))
            .expect("the insets should be readable")
    }

    #[test]
    fn a_pane_goes_to_the_room_that_was_reported_last() {
        let placement = ProviderPlacement::default();
        let place = |provider| {
            let rect = placement.rect(provider, SURFACE);
            geometry::describe(rect.expect("a pane should fit"), 1.0)
        };
        let out_of_sight = "-20000.0,0.0 1084.0x641.0";
        assert_eq!(place(Provider::Chatgpt), out_of_sight);

        placement.remember(Provider::Chatgpt, insets(75.0));
        placement.remember(Provider::Chatgpt, insets(13.0));
        assert_eq!(place(Provider::Chatgpt), "283.0,13.0 1084.0x641.0");
        // The interface has not reported any room for this one yet.
        assert_eq!(place(Provider::Gemini), out_of_sight);
    }
}
