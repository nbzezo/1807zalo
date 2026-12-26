//! Detail window of a task or a note. It is a column at the right of the page while pinned, else a
//! window over the page that can be moved, resized, minimized and maximized. A narrow window gets
//! a sheet over a scrim.

use std::cell::Cell;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    div, AnyElement, App, AppContext, Context, CursorStyle, Div, DragMoveEvent, Empty, Hsla, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Pixels, Point, Render, SharedString, StatefulInteractiveElement, Styled,
    Window,
};

use super::button::IconButton;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, pt_px};
use crate::ui_core::control_metrics::ICON_SIZE;
use crate::ui_core::detail_pane::{
    floating_area, readable_margin, Area, DOCK_MIN_SCREEN, DOCK_WIDTH, MIN_FLOATING, PANE_PAD, PANE_ROUNDING,
    PANE_TITLE_HEIGHT, SHEET_BELOW, SHEET_MARGIN,
};
use crate::ui_core::lucide;
use crate::ui_core::title_bar;
use crate::ui_core::type_scale::TextRole;

/// Room at the edge of a floating window that resizes it.
const GRIP: f32 = 6.0;
/// Widest title of a minimized window.
const SMALL_TITLE: f32 = 240.0;

/// What a detail window shows in its title bar and how wide it may get.
pub struct PaneSpec {
    pub glyph: &'static str,
    pub title: SharedString,
    /// Width of the floating window at first.
    pub width: f32,
    /// Widest the contents may read: caps the floating window and centers them when maximized.
    pub max_content: f32,
    /// Note color washed over the window.
    pub tint: Option<Hsla>,
    /// Extra button before the pin: icon and name.
    pub action: Option<(&'static str, &'static str)>,
}

/// How the user wants a kind of detail window, kept while the app runs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PaneState {
    pub pinned: bool,
    pub minimized: bool,
    pub maximized: bool,
    /// Last place of the floating window.
    pub normal: Option<Area>,
}

/// What the user did with the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaneStep {
    /// The cross, or a click beside a sheet.
    Close,
    /// The button of [`PaneSpec::action`].
    Action,
    TogglePin,
    ToggleMaximized,
    Minimize,
    Restore,
    Place(Area),
}

/// How the window is drawn. Areas are relative to the part of the window below its title bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaneShape {
    Sheet,
    Docked,
    Minimized,
    Floating(Area),
    Maximized(Area),
}

impl PaneState {
    /// `screen`: size of the whole window; `page`: what the navigation leaves of it.
    pub fn shape(&self, screen: (f32, f32), page: Area, spec: &PaneSpec) -> PaneShape {
        if screen.0 < SHEET_BELOW {
            PaneShape::Sheet
        } else if self.pinned && can_dock(screen.0) {
            PaneShape::Docked
        } else if self.minimized {
            PaneShape::Minimized
        } else if self.maximized {
            PaneShape::Maximized(page.shrink(PANE_PAD))
        } else {
            let preferred = (spec.width, (page.height * 0.85).min(860.0));
            let widest = spec.max_content + 2.0 * PANE_PAD;
            PaneShape::Floating(floating_area(page, PANE_PAD, self.normal, preferred, widest))
        }
    }

    /// Follow what the user did, besides [`PaneStep::Close`] and [`PaneStep::Action`].
    pub fn step(&mut self, step: PaneStep) {
        match step {
            PaneStep::Close | PaneStep::Action => {}
            PaneStep::TogglePin => {
                self.pinned = !self.pinned;
                self.maximized = false;
            }
            PaneStep::ToggleMaximized => self.maximized = !self.maximized,
            PaneStep::Minimize => self.minimized = true,
            PaneStep::Restore => self.minimized = false,
            PaneStep::Place(area) => self.normal = Some(area),
        }
    }

    /// Leave the column for a window over the whole page.
    pub fn expand(&mut self) {
        *self = Self { pinned: false, minimized: false, maximized: true, ..*self };
    }
}

/// Whether a window this wide has room for the column.
pub fn can_dock(screen_width: f32) -> bool {
    screen_width >= DOCK_MIN_SCREEN
}

/// Whether the detail window covers the list, which then takes no input.
pub fn is_sheet(screen_width: f32) -> bool {
    screen_width < SHEET_BELOW
}

impl PaneShape {
    /// Whether the contents are drawn.
    pub fn shows_contents(self) -> bool {
        self != Self::Minimized
    }

    /// Width of the window and room at each side of its contents.
    fn widths(self, screen: (f32, f32), max_content: f32) -> (f32, f32) {
        let width = match self {
            Self::Sheet => (screen.0 - 2.0 * SHEET_MARGIN).max(200.0),
            Self::Docked => DOCK_WIDTH,
            Self::Minimized => 0.0,
            Self::Floating(area) | Self::Maximized(area) => area.width,
        };
        (width, readable_margin(width, PANE_PAD, max_content))
    }

    /// Room for the contents, from left to right.
    pub fn content_width(self, screen: (f32, f32), max_content: f32) -> f32 {
        let (width, side) = self.widths(screen, max_content);
        width - 2.0 * side
    }
}

pub type StepHandler = Rc<dyn Fn(PaneStep, &mut Window, &mut App)>;

/// The edge or title bar by which a floating window is dragged.
struct PaneGrip {
    /// Which edges follow the pointer: -1 the left or upper one, 1 the right or lower one. None of
    /// them moves the window.
    edges: (i8, i8),
    area: Area,
    from: Rc<Cell<Point<Pixels>>>,
}

impl Render for PaneGrip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// `area` with an edge moved by `by`, no smaller than `least`.
fn stretched(start: f32, length: f32, edge: i8, by: f32, least: f32) -> (f32, f32) {
    match edge {
        0 => (start, length),
        1 => (start, (length + by).max(least)),
        _ => {
            let by = by.min(length - least);
            (start + by, length - by)
        }
    }
}

impl PaneGrip {
    fn moved(&self, to: Point<Pixels>, window: &Window) -> Area {
        let unit = pt_px(1.0, window);
        let (dx, dy) = ((to.x - self.from.get().x) / unit, (to.y - self.from.get().y) / unit);
        let area = self.area;
        if self.edges == (0, 0) {
            return Area { x: area.x + dx, y: area.y + dy, ..area };
        }
        let (x, width) = stretched(area.x, area.width, self.edges.0, dx, MIN_FLOATING.0.min(area.width));
        let (y, height) = stretched(area.y, area.height, self.edges.1, dy, MIN_FLOATING.1.min(area.height));
        Area { x, y, width, height }
    }
}

/// Takes hold of a floating window.
fn grip(id: &'static str, edges: (i8, i8), area: Area) -> gpui::Stateful<Div> {
    let hold = PaneGrip { edges, area, from: Rc::default() };
    div().id(id).on_drag(hold, |hold, _, window, cx| {
        hold.from.set(window.mouse_position());
        let (edges, area, from) = (hold.edges, hold.area, hold.from.clone());
        cx.new(|_| PaneGrip { edges, area, from })
    })
}

fn edge_grips(area: Area) -> Vec<AnyElement> {
    let edge = |id, edges: (i8, i8), cursor| {
        let grip = grip(id, edges, area).absolute().occlude().cursor(cursor);
        let grip = match edges.0 {
            -1 => grip.left(pt(-GRIP * 0.5)).w(pt(GRIP)),
            1 => grip.right(pt(-GRIP * 0.5)).w(pt(GRIP)),
            _ => grip.left(pt(GRIP)).right(pt(GRIP)),
        };
        match edges.1 {
            -1 => grip.top(pt(-GRIP * 0.5)).h(pt(GRIP)),
            1 => grip.bottom(pt(-GRIP * 0.5)).h(pt(GRIP)),
            _ => grip.top(pt(GRIP)).bottom(pt(GRIP)),
        }
        .into_any_element()
    };
    use CursorStyle::{ResizeLeftRight, ResizeUpDown, ResizeUpLeftDownRight, ResizeUpRightDownLeft};
    vec![
        edge("pane-left", (-1, 0), ResizeLeftRight),
        edge("pane-right", (1, 0), ResizeLeftRight),
        edge("pane-top", (0, -1), ResizeUpDown),
        edge("pane-bottom", (0, 1), ResizeUpDown),
        edge("pane-top-left", (-1, -1), ResizeUpLeftDownRight),
        edge("pane-bottom-right", (1, 1), ResizeUpLeftDownRight),
        edge("pane-top-right", (1, -1), ResizeUpRightDownLeft),
        edge("pane-bottom-left", (-1, 1), ResizeUpRightDownLeft),
    ]
}

/// Icon, title, then the buttons: the extra one, pin, minimize, maximize, close.
fn title_row(
    spec: &PaneSpec,
    state: &PaneState,
    shape: PaneShape,
    dock_ok: bool,
    on_step: &StepHandler,
    cx: &App,
) -> Div {
    let pal = palette(cx);
    let button = |id: &'static str, glyph, name: &'static str, step: PaneStep| {
        let on_step = on_step.clone();
        IconButton::new(id, glyph, name).on_click(move |_, window, cx| on_step(step, window, cx))
    };
    let mut buttons = div().flex().flex_none().items_center().gap(pt(2.0)).pr(pt(8.0));
    buttons = buttons.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    if let Some((glyph, name)) = spec.action {
        buttons = buttons.child(button("pane-action", glyph, name, PaneStep::Action));
    }
    if shape != PaneShape::Sheet {
        let hint = match (state.pinned, dock_ok) {
            (true, _) => "Bỏ ghim, trả về cửa sổ nổi",
            (false, true) => "Ghim thành cột bên phải",
            (false, false) => "Cửa sổ hẹp, chưa ghim được",
        };
        let (glyph, name) =
            if state.maximized { (lucide::MINIMIZE_2, "Thu về cỡ cũ") } else { (lucide::MAXIMIZE_2, "Phóng to") };
        buttons = buttons
            .child(
                button("pane-pin", lucide::PIN, hint, PaneStep::TogglePin)
                    .active(state.pinned)
                    .enabled(state.pinned || dock_ok),
            )
            .child(button("pane-minimize", lucide::MINUS, "Thu nhỏ", PaneStep::Minimize))
            .child(button("pane-maximize", glyph, name, PaneStep::ToggleMaximized).enabled(!state.pinned));
    }
    let title = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .role_text(TextRole::Label)
        .strong()
        .text_color(pal.text_primary)
        .child(spec.title.clone());
    let glyph = div().flex().flex_none().items_center().justify_center().size(pt(ICON_SIZE + 4.0)).ml(pt(12.0));
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(pt(PANE_TITLE_HEIGHT))
        .child(glyph.mr(pt(8.0)).text_color(pal.text_secondary).child(icon(spec.glyph, ICON_SIZE)))
        .child(title)
        .child(buttons.child(button("pane-close", lucide::X, "Đóng (Esc)", PaneStep::Close)))
}

/// The bar a minimized window leaves in the corner.
fn small_bar(spec: &PaneSpec, on_step: &StepHandler, window: &Window, cx: &App) -> AnyElement {
    let pal = palette(cx);
    let (open, close) = (on_step.clone(), on_step.clone());
    let glyph = div().flex().items_center().justify_center().size(pt(ICON_SIZE + 4.0));
    let title = div().max_w(pt(SMALL_TITLE)).truncate().role_text(TextRole::Label).strong();
    div()
        .absolute()
        .right(pt(PANE_PAD))
        .bottom(pt(PANE_PAD))
        .flex()
        .items_center()
        .gap(pt(4.0))
        .px(pt(10.0))
        .py(pt(2.0))
        .bg(spec.tint.map_or(pal.bg_elevated, |tint| pal.bg_elevated.blend(tint)))
        .border(pt(1.0))
        .border_color(pal.border)
        .rounded(pt(PANE_ROUNDING))
        .shadow(popup_shadow(&pal, window))
        .occlude()
        .child(glyph.text_color(pal.text_secondary).child(icon(spec.glyph, ICON_SIZE)))
        .child(title.text_color(pal.text_primary).child(spec.title.clone()))
        .child(
            IconButton::new("pane-restore", lucide::CHEVRON_UP, "Mở lại cửa sổ")
                .on_click(move |_, window, cx| open(PaneStep::Restore, window, cx)),
        )
        .child(
            IconButton::new("pane-close", lucide::X, "Đóng")
                .on_click(move |_, window, cx| close(PaneStep::Close, window, cx)),
        )
        .into_any_element()
}

/// The window around `contents`, which fill it below the title bar. A docked one belongs at the end
/// of the row of columns, any other over all of them. The size is that of the whole window.
pub fn detail_pane(
    spec: &PaneSpec,
    state: &PaneState,
    (shape, screen): (PaneShape, (f32, f32)),
    contents: impl IntoElement,
    on_step: StepHandler,
    window: &Window,
    cx: &App,
) -> AnyElement {
    if shape == PaneShape::Minimized {
        return small_bar(spec, &on_step, window, cx);
    }
    let pal = palette(cx);
    let (width, side) = shape.widths(screen, spec.max_content);
    let title = title_row(spec, state, shape, can_dock(screen.0), &on_step, cx);
    let line = div().flex_none().h(pt(1.0)).bg(pal.border);
    let body = div().flex().flex_col().flex_1().min_h_0().px(pt(side - 1.0)).pt(pt(PANE_PAD)).pb(pt(PANE_PAD - 1.0));
    let body = body.child(contents);
    let card = div()
        .id("detail-pane")
        .role(Role::Dialog)
        .aria_label(spec.title.clone())
        .relative()
        .flex()
        .flex_col()
        .w(pt(width))
        .bg(spec.tint.map_or(pal.bg_elevated, |tint| pal.bg_elevated.blend(tint)))
        .border(pt(1.0))
        .border_color(pal.border)
        .occlude();
    let floats = |card: gpui::Stateful<Div>| card.rounded(pt(PANE_ROUNDING)).shadow(popup_shadow(&pal, window));
    match shape {
        PaneShape::Docked | PaneShape::Minimized => {
            card.flex_none().h_full().child(title).child(line).child(body).into_any_element()
        }
        PaneShape::Sheet => {
            let close = on_step.clone();
            let height = (screen.1 - 2.0 * SHEET_MARGIN).max(200.0);
            let scrim = div()
                .id("detail-pane-scrim")
                .absolute()
                .inset_0()
                .bg(pal.scrim)
                .occlude()
                .on_click(move |_, window, cx| close(PaneStep::Close, window, cx));
            let card = floats(card).absolute().left(pt(SHEET_MARGIN)).top(pt(SHEET_MARGIN)).h(pt(height));
            div()
                .absolute()
                .left_0()
                .top(pt(-title_bar::HEIGHT))
                .w(pt(screen.0))
                .h(pt(screen.1))
                .child(scrim)
                .child(card.child(title).child(line).child(body))
                .into_any_element()
        }
        PaneShape::Maximized(area) => floats(card)
            .absolute()
            .left(pt(area.x))
            .top(pt(area.y))
            .h(pt(area.height))
            .child(title)
            .child(line)
            .child(body)
            .into_any_element(),
        PaneShape::Floating(area) => {
            let follow = move |event: &DragMoveEvent<PaneGrip>, window: &mut Window, cx: &mut App| {
                let area = event.drag(cx).moved(event.event.position, window);
                on_step(PaneStep::Place(area), window, cx);
            };
            let title = grip("pane-title", (0, 0), area).child(title);
            floats(card)
                .absolute()
                .left(pt(area.x))
                .top(pt(area.y))
                .h(pt(area.height))
                .on_drag_move(follow)
                .child(title)
                .child(line)
                .child(body)
                .children(edge_grips(area))
                .into_any_element()
        }
    }
}
