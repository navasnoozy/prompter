//! Where a provider pane sits, and how that is decided.
//!
//! The frontend leaves room for the pane in its page and reports it as
//! **insets**: the distances from the edges of that page. All four come from one
//! layout, so they fit together even if the window has changed its size since
//! and the page has not followed yet. A rect would not be enough, because the
//! room to its right and below it would have to be worked out from a window of
//! another size.
//!
//! The CSS shell fixes those distances (a padded workspace column beside a
//! fixed-width sidebar, above a fixed-height dock), so insets are also the part
//! of the layout that survives a window resize. Holding them lets the backend
//! derive an exact rect for any surface size without asking the frontend to
//! measure again.
//!
//! Child WebViews are placed relative to the native view that hosts them, with
//! the origin at that view's top-left. Nothing in this module infers from window
//! metrics where the page is in that space. A title-bar height derived from
//! `outer_position` minus `inner_position` is a guess about a platform detail
//! that the platform is free to change, and a wrong guess is invisible until it
//! puts the pane over the title bar. Instead the relationship is *measured*: the
//! main WebView is asked for its own frame in the very space the panes are
//! placed into, and that answer is the origin. It stays correct across title-bar
//! styles, display scales, and future AppKit releases, because it is not a
//! prediction.

use serde::Deserialize;
use tauri::{LogicalPosition, LogicalSize, Rect, Runtime, Webview};

use super::error::{ProviderCommandError, ProviderErrorCode};

const MIN_PROVIDER_SIZE: f64 = 240.0;
const MAX_PROVIDER_SIZE: f64 = 20_000.0;
const MAX_PROVIDER_COORDINATE: f64 = 20_000.0;

/// A placement counts as honored when the platform reports it back within this
/// many logical points. Sub-point differences are the platform snapping a frame
/// to backing pixels, not drift.
const PLACEMENT_TOLERANCE: f64 = 1.0;

/// What the interface leaves around a pane, as measured with its style sheets.
/// The interface reports the real place on every start. If this is no longer
/// it, the page that waits for the interface is laid out twice, no more.
const LIKELY_INSETS: PaneInsets = PaneInsets {
    left: 283.0,
    top: 13.0,
    right: 13.0,
    bottom: 164.0,
};

/// Every rejection here means the same thing to the caller: there is no room for
/// the pane yet. It is never fatal — the next layout change or window event
/// produces another measurement.
fn not_ready() -> ProviderCommandError {
    ProviderCommandError::new(
        ProviderErrorCode::InvalidBounds,
        "The embedded browser area is not ready yet.",
    )
}

/// Where the main WebView sits inside the native view that hosts the panes, and
/// how large its client area is. Measured from the platform, never inferred.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct HostSurface {
    origin_x: f64,
    origin_y: f64,
    width: f64,
    height: f64,
}

/// The pane's distance from each edge of the main WebView's client area, as the
/// frontend measured it.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub(crate) struct PaneInsets {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl PaneInsets {
    /// Checks what came from the frontend. The interface has minimum sizes, so
    /// in a very small window its room for the pane can reach over the edge of
    /// the page. The pane then ends at that edge.
    pub(crate) fn checked(self) -> Result<Self, ProviderCommandError> {
        let plausible = -MAX_PROVIDER_COORDINATE..=MAX_PROVIDER_COORDINATE;
        if ![self.left, self.top, self.right, self.bottom]
            .iter()
            .all(|distance| plausible.contains(distance))
        {
            return Err(not_ready());
        }

        Ok(Self {
            left: self.left.max(0.0),
            top: self.top.max(0.0),
            right: self.right.max(0.0),
            bottom: self.bottom.max(0.0),
        })
    }

    /// Derives the native rect for a surface of the current size.
    pub(crate) fn resolve(self, surface: HostSurface) -> Result<Rect, ProviderCommandError> {
        let width = surface.width - self.left - self.right;
        let height = surface.height - self.top - self.bottom;
        if width < MIN_PROVIDER_SIZE || height < MIN_PROVIDER_SIZE {
            return Err(not_ready());
        }

        Ok(Rect {
            position: LogicalPosition::new(
                surface.origin_x + self.left,
                surface.origin_y + self.top,
            )
            .into(),
            size: LogicalSize::new(width, height).into(),
        })
    }
}

/// Asks the main WebView where it is and how big it is, in the same space child
/// panes are placed into.
///
/// The platform reports positions and sizes in whichever unit it stores them,
/// so both are converted through the window's scale factor rather than assumed
/// to be logical.
pub(crate) fn measure_host_surface<R: Runtime>(
    main: &Webview<R>,
) -> Result<HostSurface, ProviderCommandError> {
    let scale = scale_factor(main).ok_or_else(not_ready)?;
    let bounds = main.bounds().map_err(|error| {
        ProviderCommandError::new(
            ProviderErrorCode::WebviewOperationFailed,
            format!("Could not measure the Prompter window: {error}"),
        )
    })?;
    let position = bounds.position.to_logical::<f64>(scale);
    let size = bounds.size.to_logical::<f64>(scale);

    let surface = HostSurface {
        origin_x: position.x,
        origin_y: position.y,
        width: size.width,
        height: size.height,
    };
    surface.validate()?;
    Ok(surface)
}

impl HostSurface {
    /// The measured offset between the client area and the space panes are
    /// placed in — the number this module exists to stop guessing.
    pub(crate) fn origin(self) -> (f64, f64) {
        (self.origin_x, self.origin_y)
    }

    /// Where a pane waits until the interface has a place for it: in the size
    /// it will most likely get, but far left of what the window shows.
    ///
    /// WebKit slows down a view that is hidden or whose window is covered, and
    /// does not ask where in the window the view is. So a page loads and draws
    /// here at full speed, and covers nothing.
    pub(crate) fn out_of_sight(self) -> Result<Rect, ProviderCommandError> {
        let likely = LIKELY_INSETS.resolve(self)?;
        Ok(Rect {
            position: LogicalPosition::new(-MAX_PROVIDER_COORDINATE, 0.0).into(),
            size: likely.size,
        })
    }

    fn validate(self) -> Result<(), ProviderCommandError> {
        if !self.origin_x.is_finite()
            || !self.origin_y.is_finite()
            || self.origin_x.abs() > MAX_PROVIDER_COORDINATE
            || self.origin_y.abs() > MAX_PROVIDER_COORDINATE
            || self.width < MIN_PROVIDER_SIZE
            || self.height < MIN_PROVIDER_SIZE
            || self.width > MAX_PROVIDER_SIZE
            || self.height > MAX_PROVIDER_SIZE
        {
            return Err(not_ready());
        }
        Ok(())
    }
}

/// The scale factor of the window a WebView belongs to, or `None` when the
/// platform reports one that cannot be divided by.
pub(crate) fn scale_factor<R: Runtime>(webview: &Webview<R>) -> Option<f64> {
    webview
        .window()
        .scale_factor()
        .ok()
        .filter(|scale| scale.is_finite() && *scale > 0.0)
}

/// Whether the platform placed a pane where it was asked to.
pub(crate) fn placement_matches(requested: Rect, actual: Rect, scale: f64) -> bool {
    let requested_position = requested.position.to_logical::<f64>(scale);
    let requested_size = requested.size.to_logical::<f64>(scale);
    let actual_position = actual.position.to_logical::<f64>(scale);
    let actual_size = actual.size.to_logical::<f64>(scale);

    within_tolerance(requested_position.x, actual_position.x)
        && within_tolerance(requested_position.y, actual_position.y)
        && within_tolerance(requested_size.width, actual_size.width)
        && within_tolerance(requested_size.height, actual_size.height)
}

fn within_tolerance(requested: f64, actual: f64) -> bool {
    (requested - actual).abs() <= PLACEMENT_TOLERANCE
}

/// Renders a rect for diagnostics. Placement bugs are only debuggable when the
/// log says which numbers disagreed.
pub(crate) fn describe(rect: Rect, scale: f64) -> String {
    let position = rect.position.to_logical::<f64>(scale);
    let size = rect.size.to_logical::<f64>(scale);
    format!(
        "{:.1},{:.1} {:.1}x{:.1}",
        position.x, position.y, size.width, size.height
    )
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::contract;

    pub(crate) const SURFACE: HostSurface = HostSurface {
        origin_x: 0.0,
        origin_y: 0.0,
        width: 1380.0,
        height: 818.0,
    };

    const INSETS: PaneInsets = PaneInsets {
        left: 282.0,
        top: 10.0,
        right: 10.0,
        bottom: 118.0,
    };

    #[test]
    fn the_frontend_reports_the_room_as_agreed() {
        let call = contract::entry("commands", "resize_provider_webview");
        let insets: PaneInsets = serde_json::from_value(call["insets"].clone())
            .expect("the frontend's measurement should be readable");

        assert_eq!(
            insets,
            PaneInsets {
                left: 270.0,
                top: 48.5,
                right: 13.0,
                bottom: 164.0,
            }
        );
        assert_eq!(
            contract::entry("limits", "providerPaneSize").as_f64(),
            Some(MIN_PROVIDER_SIZE)
        );
    }

    fn logical(rect: Rect) -> (f64, f64, f64, f64) {
        let position = rect.position.to_logical::<f64>(1.0);
        let size = rect.size.to_logical::<f64>(1.0);
        (position.x, position.y, size.width, size.height)
    }

    #[test]
    fn insets_that_make_no_sense_are_refused() {
        assert_eq!(INSETS.checked().ok(), Some(INSETS));

        for distance in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -MAX_PROVIDER_COORDINATE - 1.0,
            MAX_PROVIDER_COORDINATE + 1.0,
        ] {
            for insets in [
                PaneInsets {
                    left: distance,
                    ..INSETS
                },
                PaneInsets {
                    top: distance,
                    ..INSETS
                },
                PaneInsets {
                    right: distance,
                    ..INSETS
                },
                PaneInsets {
                    bottom: distance,
                    ..INSETS
                },
            ] {
                assert!(insets.checked().is_err(), "{insets:?}");
            }
        }
    }

    #[test]
    fn a_pane_ends_at_the_edge_of_the_page() {
        let reaching_over = PaneInsets {
            right: -0.4,
            bottom: -30.0,
            ..INSETS
        };
        assert_eq!(
            reaching_over.checked().ok(),
            Some(PaneInsets {
                right: 0.0,
                bottom: 0.0,
                ..INSETS
            })
        );
    }

    #[test]
    fn a_pane_keeps_its_distance_from_each_edge() {
        let rect = INSETS.resolve(SURFACE).expect("insets should resolve");
        assert_eq!(logical(rect), (282.0, 10.0, 1088.0, 690.0));

        // The page reports its layout before it knows that the window has
        // another size: one that was maximized, or one that macOS made smaller
        // to fit the screen when it was first shown.
        let maximized = HostSurface {
            width: 2684.0,
            height: 1714.0,
            ..SURFACE
        };
        let rect = INSETS.resolve(maximized).expect("insets should resolve");
        assert_eq!(logical(rect), (282.0, 10.0, 2392.0, 1586.0));

        let fitted = HostSurface {
            width: 1024.0,
            height: 673.0,
            ..SURFACE
        };
        let rect = INSETS.resolve(fitted).expect("insets should resolve");
        assert_eq!(logical(rect), (282.0, 10.0, 732.0, 545.0));
    }

    #[test]
    fn the_measured_surface_origin_offsets_the_pane() {
        let inset_surface = HostSurface {
            origin_x: 0.0,
            origin_y: 28.0,
            ..SURFACE
        };
        let rect = INSETS
            .resolve(inset_surface)
            .expect("insets should resolve");

        assert_eq!(logical(rect), (282.0, 38.0, 1088.0, 690.0));
    }

    #[test]
    fn a_surface_too_small_for_the_insets_is_refused() {
        let collapsed = HostSurface {
            width: 400.0,
            height: 400.0,
            ..SURFACE
        };
        assert!(INSETS.resolve(collapsed).is_err());
    }

    #[test]
    fn a_waiting_pane_has_its_likely_size_and_stays_out_of_sight() {
        let rect = SURFACE.out_of_sight().expect("a pane should fit");

        assert_eq!(logical(rect), (-20_000.0, 0.0, 1084.0, 641.0));

        // AppKit stretches the pane by as much as the window grows meanwhile.
        let (left, _, width, _) = logical(rect);
        let largest_growth = MAX_PROVIDER_SIZE - SURFACE.width;
        assert!(left + width + largest_growth <= 0.0);
    }

    #[test]
    fn placement_tolerates_pixel_snapping_but_not_drift() {
        let rect = Rect {
            position: LogicalPosition::new(282.0, 10.0).into(),
            size: LogicalSize::new(1088.0, 690.0).into(),
        };
        let snapped = Rect {
            position: LogicalPosition::new(282.5, 9.5).into(),
            size: LogicalSize::new(1087.5, 690.5).into(),
        };
        let drifted = Rect {
            position: LogicalPosition::new(282.0, -18.0).into(),
            size: LogicalSize::new(1088.0, 690.0).into(),
        };

        assert!(placement_matches(rect, snapped, 1.0));
        assert!(!placement_matches(rect, drifted, 1.0));
    }

    #[test]
    fn placement_comparison_normalizes_mixed_units() {
        let logical_rect = Rect {
            position: LogicalPosition::new(282.0, 10.0).into(),
            size: LogicalSize::new(1088.0, 690.0).into(),
        };
        let physical_rect = Rect {
            position: tauri::PhysicalPosition::new(564.0, 20.0).into(),
            size: tauri::PhysicalSize::new(2176.0, 1380.0).into(),
        };

        assert!(placement_matches(logical_rect, physical_rect, 2.0));
    }
}
