//! Where the detail window of a note or a task goes: over the page, in a column at the right, in a
//! small bar, or as a sheet over a narrow window.

use super::hover_bar::Area;

/// Narrowest window in which the detail window may stand as a column at the right.
pub const DOCK_MIN_SCREEN: f32 = 1100.0;
/// In a window narrower than this it is a sheet over a scrim.
pub const SHEET_BELOW: f32 = 800.0;
/// Room around the contents, and between the window and the edges of the page.
pub const PAD: f32 = 16.0;
pub const TITLE_HEIGHT: f32 = 40.0;
pub const ROUNDING: f32 = 12.0;
/// Width of the column.
pub const DOCK_WIDTH: f32 = 460.0;
/// Room around the sheet.
pub const SHEET_MARGIN: f32 = 12.0;
/// Smallest floating window: width and height.
pub const MIN_FLOATING: (f32, f32) = (380.0, 320.0);
const TALLEST: f32 = 860.0;
/// Largest size a window opens with beside a conversation, and the room it leaves above it for the
/// buttons there.
const BESIDE: (f32, f32) = (420.0, 560.0);
const BESIDE_TOP: f32 = 68.0;
/// Least of a conversation that such a window leaves in view, or else it opens over the list.
const CHAT_IN_VIEW: f32 = 320.0;

/// What the user chose for one kind of detail window, kept while the app runs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PaneState {
    pub pinned: bool,
    pub minimized: bool,
    pub maximized: bool,
    /// Place of the floating window, for when it comes back.
    pub normal: Option<Area>,
}

/// Where the detail window is drawn now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanePlace {
    /// Over a scrim, in a narrow window.
    Sheet(Area),
    Column,
    /// Only its title, in the lower right corner.
    Bar,
    Floating(Area),
    Maximized(Area),
}

/// The measures of one kind of detail window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaneSize {
    /// Width it opens with.
    pub width: f32,
    /// Widest its contents may read.
    pub max_content: f32,
}

impl PaneState {
    /// Leave the column and the full page: the window floats where it was.
    pub fn float(&mut self) {
        self.maximized = false;
        self.pinned = false;
    }

    /// Fill the page, also from the column.
    pub fn expand(&mut self) {
        *self = Self { maximized: true, normal: self.normal, ..Self::default() };
    }

    /// Go along to another page of a window this wide, where it must leave that page to work in.
    pub fn carry(&mut self, screen_width: f32) {
        self.maximized = false;
        self.minimized |= is_sheet(screen_width);
    }

    /// The same choices, opening at the right of `page` instead of in its middle while the user has
    /// not moved the window. Beside a narrow conversation it opens over the list, which is `list`
    /// wide, at the left. `step` keeps it off another one there.
    pub fn beside(mut self, page: Area, list: f32, size: PaneSize, step: f32) -> Self {
        self.normal = self.normal.or_else(|| {
            let (width, height) = (size.width.min(BESIDE.0), (page.height() * 0.65).min(BESIDE.1));
            let top = page.top + BESIDE_TOP + step;
            if list > 0.0 && page.width() - list - width - PAD < CHAT_IN_VIEW {
                return Some(Area::sized(page.left + PAD + step, top, MIN_FLOATING.0, height));
            }
            Some(Area::sized(page.right - PAD - step - width, top, width, height))
        });
        self
    }

    pub fn fills_page(&self) -> bool {
        self.maximized && !self.minimized && !self.pinned
    }

    pub fn toggle_pin(&mut self) {
        self.pinned = !self.pinned;
        self.maximized = false;
    }

    /// Where the window goes on `page`, the part of a `screen` of this size beside the navigation.
    pub fn place(&self, screen: (f32, f32), page: Area, size: PaneSize) -> PanePlace {
        if is_sheet(screen.0) {
            if self.minimized {
                return PanePlace::Bar;
            }
            let fit = |length: f32| (length - 2.0 * SHEET_MARGIN).max(200.0);
            return PanePlace::Sheet(Area::sized(SHEET_MARGIN, SHEET_MARGIN, fit(screen.0), fit(screen.1)));
        }
        if self.pinned && can_dock(screen.0) {
            return PanePlace::Column;
        }
        if self.minimized {
            return PanePlace::Bar;
        }
        if self.maximized {
            return PanePlace::Maximized(page.grown(-PAD));
        }
        let preferred = (size.width, (page.height() * 0.85).min(TALLEST));
        PanePlace::Floating(floating_area(page, PAD, self.normal, preferred, size.max_content + 2.0 * PAD))
    }
}

pub fn can_dock(screen_width: f32) -> bool {
    screen_width >= DOCK_MIN_SCREEN
}

/// Whether the detail window covers its page, which then takes no input.
pub fn is_sheet(screen_width: f32) -> bool {
    screen_width < SHEET_BELOW
}

/// Place of a floating window on `page`, at least `pad` away from its edges.
///
/// `saved` is its last place: it keeps it and its size, shrunk to `max_width` and moved back onto
/// the page. Without a usable one it takes the `preferred` size in the middle.
pub fn floating_area(
    page: Area,
    pad: f32,
    saved: Option<Area>,
    preferred: (f32, f32),
    max_width: f32,
) -> Area {
    let bounds = page.grown(-pad.max(0.0));
    if !(bounds.width() > 0.0 && bounds.height() > 0.0) {
        return page;
    }
    let widest = if max_width.is_finite() { max_width.min(bounds.width()) } else { bounds.width() };
    let max = (widest, bounds.height());
    let fit = |(width, height): (f32, f32)| {
        let least = (MIN_FLOATING.0.min(max.0), MIN_FLOATING.1.min(max.1));
        (width.min(max.0).max(least.0), height.min(max.1).max(least.1))
    };
    let is_finite = |area: &Area| [area.left, area.top, area.right, area.bottom].iter().all(|edge| edge.is_finite());
    match saved.filter(|area| is_finite(area) && area.width() > 0.0 && area.height() > 0.0) {
        Some(area) => {
            let (width, height) = fit((area.width(), area.height()));
            let left = area.left.min(bounds.right - width).max(bounds.left);
            let top = area.top.min(bounds.bottom - height).max(bounds.top);
            Area::sized(left, top, width, height)
        }
        None => {
            let usable = preferred.0.is_finite() && preferred.1.is_finite();
            let (width, height) = fit(if usable { preferred } else { MIN_FLOATING });
            let (middle_x, middle_y) = (0.5 * (bounds.left + bounds.right), 0.5 * (bounds.top + bounds.bottom));
            Area::sized(middle_x - 0.5 * width, middle_y - 0.5 * height, width, height)
        }
    }
}

/// Room at each side that keeps contents at most `max_content` wide in the middle.
pub fn readable_margin(width: f32, pad: f32, max_content: f32) -> f32 {
    let pad = pad.max(0.0);
    if !(width.is_finite() && max_content.is_finite()) {
        return pad;
    }
    ((width - max_content) * 0.5).max(pad)
}

/// What of a floating window the pointer holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// All of it.
    Move,
    /// The edges that follow the pointer: -1 for left or top, 1 for right or bottom, 0 for neither.
    Resize { x: i8, y: i8 },
}

/// `area` after the pointer moved by `moved` since it took `grip`, still on `page` and within the
/// sizes allowed.
pub fn dragged(area: Area, grip: Grip, moved: (f32, f32), page: Area, size: PaneSize) -> Area {
    let within = |value: f32, least: f32, most: f32| value.min(most).max(least);
    let (x, y) = match grip {
        Grip::Move => {
            let left = within(area.left + moved.0, page.left, page.right - area.width());
            let top = within(area.top + moved.1, page.top, page.bottom - area.height());
            return Area::sized(left, top, area.width(), area.height());
        }
        Grip::Resize { x, y } => (x, y),
    };
    let widest = (size.max_content + 2.0 * PAD).min(page.width());
    let tallest = page.height() - 2.0 * PAD;
    let least = (MIN_FLOATING.0.min(widest), MIN_FLOATING.1.min(tallest));
    let mut to = area;
    match x {
        -1 => {
            let left = within(area.left + moved.0, area.right - widest, area.right - least.0);
            to.left = left.max(page.left);
        }
        1 => {
            let right = within(area.right + moved.0, area.left + least.0, area.left + widest);
            to.right = right.min(page.right);
        }
        _ => {}
    }
    match y {
        -1 => {
            let top = within(area.top + moved.1, area.bottom - tallest, area.bottom - least.1);
            to.top = top.max(page.top);
        }
        1 => {
            let bottom = within(area.bottom + moved.1, area.top + least.1, area.top + tallest);
            to.bottom = bottom.min(page.bottom);
        }
        _ => {}
    }
    to
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinHint {
    Unpin,
    Pin,
    /// The window is too narrow for a column.
    TooNarrow,
}

impl PinHint {
    pub fn of(state: &PaneState, screen_width: f32) -> Self {
        if state.pinned {
            Self::Unpin
        } else if can_dock(screen_width) {
            Self::Pin
        } else {
            Self::TooNarrow
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Self::Unpin => "Bỏ ghim, trả về cửa sổ nổi",
            Self::Pin => "Ghim thành cột bên phải",
            Self::TooNarrow => "Cửa sổ hẹp, chưa ghim được",
        }
    }
}
