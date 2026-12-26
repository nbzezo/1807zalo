//! Shape of the detail window of a task or a note: a column at the right, a floating window, a
//! small bar, the whole page, or a sheet over a narrow window. Lengths are in points.

/// Screen width from which a pinned detail window may dock as a right-hand column.
pub const DOCK_MIN_SCREEN: f32 = 1100.0;
/// Below this width the detail window becomes a sheet over a scrim.
pub const SHEET_BELOW: f32 = 800.0;
/// Width of the right-hand column.
pub const DOCK_WIDTH: f32 = 460.0;
/// Room between a sheet and the edges of the screen.
pub const SHEET_MARGIN: f32 = 12.0;
pub const PANE_PAD: f32 = 16.0;
pub const PANE_TITLE_HEIGHT: f32 = 40.0;
pub const PANE_ROUNDING: f32 = 12.0;
/// Smallest floating detail window.
pub const MIN_FLOATING: (f32, f32) = (380.0, 320.0);

/// A rectangle by its upper left corner and size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    fn is_usable(&self) -> bool {
        [self.x, self.y, self.width, self.height].iter().all(|v| v.is_finite()) && self.width > 0.0 && self.height > 0.0
    }

    /// The same rectangle without `by` at each side.
    pub fn shrink(&self, by: f32) -> Self {
        Self { x: self.x + by, y: self.y + by, width: self.width - 2.0 * by, height: self.height - 2.0 * by }
    }
}

/// Where a floating detail window sits inside `page` (the window minus the navigation), `pad`
/// away from its edges.
///
/// `saved` is the window's last place: it keeps its place and size, shrunk to `max_width` and
/// moved back inside the page, so a window dragged wide or across the navigation comes back in
/// bounds. Without a usable `saved` the window takes the `preferred` size, centered.
pub fn floating_area(page: Area, pad: f32, saved: Option<Area>, preferred: (f32, f32), max_width: f32) -> Area {
    let bounds = page.shrink(pad.max(0.0));
    if !(bounds.width > 0.0 && bounds.height > 0.0) {
        return page;
    }
    let max_width = if max_width.is_finite() { max_width.min(bounds.width) } else { bounds.width };
    let fit = |width: f32, height: f32| {
        let least = (MIN_FLOATING.0.min(max_width), MIN_FLOATING.1.min(bounds.height));
        (width.min(max_width).max(least.0), height.min(bounds.height).max(least.1))
    };
    match saved.filter(Area::is_usable) {
        Some(saved) => {
            let (width, height) = fit(saved.width, saved.height);
            let x = saved.x.min(bounds.x + bounds.width - width).max(bounds.x);
            let y = saved.y.min(bounds.y + bounds.height - height).max(bounds.y);
            Area { x, y, width, height }
        }
        None => {
            let known = preferred.0.is_finite() && preferred.1.is_finite();
            let preferred = if known { preferred } else { MIN_FLOATING };
            let (width, height) = fit(preferred.0, preferred.1);
            let x = bounds.x + (bounds.width - width) * 0.5;
            let y = bounds.y + (bounds.height - height) * 0.5;
            Area { x, y, width, height }
        }
    }
}

/// Side margin that keeps the contents of a detail window at most `max_content` wide, centered.
pub fn readable_margin(width: f32, pad: f32, max_content: f32) -> f32 {
    let pad = pad.max(0.0);
    if !(width.is_finite() && max_content.is_finite()) {
        return pad;
    }
    ((width - max_content) * 0.5).max(pad)
}
