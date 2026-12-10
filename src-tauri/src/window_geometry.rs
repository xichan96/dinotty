//! Pure geometry for placing a newly created preview window next to the main
//! window.
//!
//! The rules mirror `docs/mockups/file-browser-window-layout.html`:
//!
//! 1. If either side of the main window has at least the minimum width, place
//!    the preview beside it without overlapping (right side first).
//! 2. Otherwise place it over the main window at 95 % of its size, offset by
//!    48 px towards the roomier side, so the title bar stays visible.
//! 3. Without a usable main window (missing, hidden, fullscreen, or a read
//!    failure) centre the preview on 80 % of the work area.
//! 4. If even the work area is unavailable, fall back to 960 × 640.
//!
//! Everything here is pure: monitor reading and physical/logical conversion
//! live in [`main_window_geometry`], which is the only Tauri-aware entry
//! point. Sizes and positions are logical pixels.

use tauri::{AppHandle, Manager};

/// Default preview size, used both for web previews and as the last-resort
/// fallback when no monitor can be read.
pub const DEFAULT_WIDTH: f64 = 960.0;
pub const DEFAULT_HEIGHT: f64 = 640.0;

/// Minimum content size enforced by the preview window builder.
pub const MIN_WIDTH: f64 = 480.0;
pub const MIN_HEIGHT: f64 = 320.0;

/// Distance kept between the preview and the work-area edges.
const MARGIN: f64 = 36.0;
/// Gap between the main window and a side-by-side preview.
const GAP: f64 = 18.0;
/// Offset applied to an overlapping preview, on both axes.
const OFFSET: f64 = 48.0;
/// Overlapping previews shrink to this fraction of the main window.
const SHRINK: f64 = 0.95;
/// Fallback preview size as a fraction of the work area.
const CENTERED_RATIO: f64 = 0.8;

/// A rectangle in logical pixels. Coordinates are relative to the virtual
/// desktop origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    #[must_use]
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self { x, y, width, height }
    }

    #[must_use]
    pub fn right(self) -> f64 {
        self.x + self.width
    }

    #[must_use]
    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    fn is_valid(self) -> bool {
        self.width.is_finite()
            && self.height.is_finite()
            && self.x.is_finite()
            && self.y.is_finite()
            && self.width > 0.0
            && self.height > 0.0
    }
}

/// Logical content size for the new preview window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

impl Size {
    #[must_use]
    pub const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }
}

/// Logical outer-frame top-left corner for the new preview window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

impl Position {
    #[must_use]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// Which layout rule produced the geometry. Useful for logging and tests.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Placement {
    SideRight,
    SideLeft,
    OffsetRight,
    OffsetLeft,
    Centered,
    Default,
}

/// Result of the placement algorithm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowGeometry {
    pub size: Size,
    /// `None` only for [`Placement::Default`]: let the OS choose the position.
    pub position: Option<Position>,
    pub placement: Placement,
}

impl WindowGeometry {
    fn default_geometry() -> Self {
        Self {
            size: Size::new(DEFAULT_WIDTH, DEFAULT_HEIGHT),
            position: None,
            placement: Placement::Default,
        }
    }

    fn centered(work_area: Rect) -> Self {
        if !work_area.is_valid() {
            return Self::default_geometry();
        }
        let width = (work_area.width * CENTERED_RATIO).min(work_area.width);
        let height = (work_area.height * CENTERED_RATIO).min(work_area.height);
        Self {
            size: Size::new(width, height),
            position: Some(Position::new(
                work_area.x + (work_area.width - width) / 2.0,
                work_area.y + (work_area.height - height) / 2.0,
            )),
            placement: Placement::Centered,
        }
    }
}

/// Clamp `value` into `[min, max]`, tolerating an inverted range by returning
/// the lower bound.
fn clamp(value: f64, min: f64, max: f64) -> f64 {
    if max < min {
        min
    } else {
        value.max(min).min(max)
    }
}

/// Pick the preview geometry when a main window is available.
///
/// `main` is the main window rectangle (outer top-left, inner size) and
/// `work_area` is the monitor work area, both in logical pixels. `min_size`
/// is the smallest content size accepted by the window builder.
#[must_use]
pub fn place_preview(
    main: Option<Rect>,
    work_area: Option<Rect>,
    min_size: Size,
) -> WindowGeometry {
    let Some(work_area) = work_area.filter(|area| area.is_valid()) else {
        return WindowGeometry::default_geometry();
    };
    let Some(main) = main.filter(|rect| rect.is_valid()) else {
        return WindowGeometry::centered(work_area);
    };

    let usable_height = work_area.height - 2.0 * MARGIN;
    if usable_height <= 0.0 || work_area.width <= 2.0 * MARGIN {
        return WindowGeometry::centered(work_area);
    }

    let right_space = work_area.right() - MARGIN - (main.right() + GAP);
    let left_space = (main.x - GAP) - (work_area.x + MARGIN);

    if right_space >= min_size.width {
        let width = main.width.max(min_size.width).min(right_space);
        let height = main.height.clamp(min_size.height.min(usable_height), usable_height);
        return WindowGeometry {
            size: Size::new(width, height),
            position: Some(Position::new(
                main.right() + GAP,
                clamp(main.y, work_area.y + MARGIN, work_area.bottom() - MARGIN - height),
            )),
            placement: Placement::SideRight,
        };
    }

    if left_space >= min_size.width {
        let width = main.width.max(min_size.width).min(left_space);
        let height = main.height.clamp(min_size.height.min(usable_height), usable_height);
        return WindowGeometry {
            size: Size::new(width, height),
            position: Some(Position::new(
                main.x - GAP - width,
                clamp(main.y, work_area.y + MARGIN, work_area.bottom() - MARGIN - height),
            )),
            placement: Placement::SideLeft,
        };
    }

    // Neither side fits: overlap the main window, staying offset so its title
    // bar (top 30 px) and one vertical edge remain reachable.
    let max_width = work_area.width - 2.0 * MARGIN;
    let width = (main.width * SHRINK).min(max_width).max(min_size.width.min(max_width));
    let height = (main.height * SHRINK).min(usable_height).max(min_size.height.min(usable_height));
    let go_right = right_space >= left_space;
    let desired_x = if go_right { main.x + OFFSET } else { main.right() - OFFSET - width };
    let x = clamp(desired_x, work_area.x + MARGIN, work_area.right() - MARGIN - width);
    let y = clamp(main.y + OFFSET, work_area.y + MARGIN, work_area.bottom() - MARGIN - height);

    WindowGeometry {
        size: Size::new(width, height),
        position: Some(Position::new(x, y)),
        placement: if go_right { Placement::OffsetRight } else { Placement::OffsetLeft },
    }
}

/// Logical rectangles read from the live Tauri windows.
struct LiveGeometry {
    main: Option<Rect>,
    work_area: Option<Rect>,
}

fn physical_rect(position: (f64, f64), size: (f64, f64), scale: f64) -> Rect {
    Rect::new(position.0 / scale, position.1 / scale, size.0 / scale, size.1 / scale)
}

/// Read the main window and monitor geometry, converting physical pixels to
/// logical ones with the scale factor of the monitor the preview will land on.
///
/// Returns `None` for the main rectangle when the window is missing, hidden,
/// minimised, fullscreen, or any property cannot be read; the caller then
/// falls back to a centred preview.
fn read_live_geometry(app: &AppHandle) -> LiveGeometry {
    let main_window = app.get_webview_window("main");

    let (main, work_area) = match main_window {
        Some(window) => {
            let monitor = window.current_monitor().ok().flatten();
            let scale =
                monitor.as_ref().map_or(1.0, tauri::Monitor::scale_factor).max(f64::MIN_POSITIVE);
            let work_area = monitor.as_ref().map(|monitor| {
                let area = monitor.work_area();
                physical_rect(
                    (f64::from(area.position.x), f64::from(area.position.y)),
                    (f64::from(area.size.width), f64::from(area.size.height)),
                    scale,
                )
            });
            let usable = !window.is_minimized().unwrap_or(false)
                && window.is_visible().unwrap_or(false)
                && !window.is_fullscreen().unwrap_or(false);
            let main = if usable {
                match (window.outer_position(), window.inner_size()) {
                    (Ok(position), Ok(size)) => Some(physical_rect(
                        (f64::from(position.x), f64::from(position.y)),
                        (f64::from(size.width), f64::from(size.height)),
                        scale,
                    )),
                    _ => None,
                }
            } else {
                None
            };
            (main, work_area)
        }
        None => (None, None),
    };

    // Without a main window the preview still needs a monitor to centre on.
    let work_area = work_area.or_else(|| {
        app.primary_monitor().ok().flatten().map(|monitor| {
            let scale = monitor.scale_factor().max(f64::MIN_POSITIVE);
            let area = monitor.work_area();
            physical_rect(
                (f64::from(area.position.x), f64::from(area.position.y)),
                (f64::from(area.size.width), f64::from(area.size.height)),
                scale,
            )
        })
    });

    LiveGeometry { main, work_area }
}

/// Tauri-aware entry point used by the preview window builder.
///
/// Must be called on the main thread (the builder already runs there).
#[must_use]
pub fn main_window_geometry(app: &AppHandle) -> WindowGeometry {
    let live = read_live_geometry(app);
    place_preview(live.main, live.work_area, Size::new(MIN_WIDTH, MIN_HEIGHT))
}

#[cfg(test)]
#[path = "window_geometry_tests.rs"]
mod tests;
