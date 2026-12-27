//! Detail window of a note or a task: it floats over its page, stands beside it as a column, fills
//! it, or waits as a small bar. Where it goes is decided in [`crate::ui_core::detail_pane`].

use std::cell::Cell;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, point, AnyElement, App, AppContext, Bounds, ClickEvent, Context, CursorStyle, Div, DragMoveEvent,
    Empty, Entity, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point, Render,
    RenderOnce, SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};

use super::button::IconButton;
use super::paint::line;
use super::press::ClickHandler;
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, pt_px, view_size};
use crate::ui_core::control_metrics::ICON_SIZE;
use crate::ui_core::detail_pane::{
    dragged, readable_margin, Grip, PanePlace, PaneSize, PaneState, PinHint, DOCK_WIDTH, PAD, ROUNDING, TITLE_HEIGHT,
};
use crate::ui_core::hover_bar::Area;
use crate::ui_core::lucide;
use crate::ui_core::title_bar;
use crate::ui_core::type_scale::TextRole;
use crate::ui_core::workspace_layout::SHEET_RADIUS;

/// How far in from an edge of the window the pointer takes hold of it.
const EDGE: f32 = 6.0;
/// The same along both edges of a corner.
const CORNER: f32 = 14.0;
/// Longest title in the small bar.
const BAR_TITLE: f32 = 240.0;

/// The choices of the user for one kind of detail window. The page keeps it and observes it.
#[derive(Default)]
pub struct PaneMemory {
    pub state: PaneState,
    /// Where the window and the pointer were when the drag under way began.
    held: Option<(Area, Point<Pixels>)>,
}

impl PaneMemory {
    /// Opens as `state` says until the user changes it.
    pub fn new(state: PaneState) -> Self {
        Self { state, held: None }
    }

    fn change(&mut self, change: impl FnOnce(&mut PaneState), cx: &mut Context<Self>) {
        change(&mut self.state);
        cx.notify();
    }
}

/// Part of the window that the pointer drags.
struct Held {
    id: &'static str,
    grip: Grip,
}

impl Render for Held {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// Button of the title bar besides the usual ones.
pub struct PaneAction {
    pub glyph: &'static str,
    pub name: &'static str,
    pub run: ClickHandler,
}

/// Covers the page area of its parent, which starts below the title bar, without blocking what is
/// around the window. As [`PanePlace::Column`] it takes its place in the row of its parent instead.
#[derive(IntoElement)]
pub struct DetailPane {
    /// Tells the windows of notes and tasks apart.
    id: &'static str,
    memory: Entity<PaneMemory>,
    glyph: &'static str,
    title: SharedString,
    place: PanePlace,
    page: Area,
    size: PaneSize,
    tint: Option<Hsla>,
    action: Option<PaneAction>,
    body: AnyElement,
    /// How far the small bar stands off the right and lower edges of the page.
    bar_off: (f32, f32),
    floor: Option<Floor>,
    on_press: Option<PressHandler>,
    on_close: ClickHandler,
}

/// What a press anywhere in the window does, before what is under the pointer takes it.
type PressHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Width that contents get in a window at `place`.
pub fn content_width(place: PanePlace, size: PaneSize) -> f32 {
    let width = match place {
        PanePlace::Sheet(area) | PanePlace::Floating(area) | PanePlace::Maximized(area) => area.width(),
        PanePlace::Column => DOCK_WIDTH,
        PanePlace::Bar => 0.0,
    };
    (width - 2.0 * readable_margin(width, PAD, size.max_content)).max(0.0)
}

/// What stands at the lower edge of the window in the frame being drawn, for a card that floats above.
#[derive(Clone, Default)]
pub struct Floor {
    top: Rc<Cell<Option<Pixels>>>,
    gap: Rc<Cell<f32>>,
}

impl Floor {
    /// Forget the last frame.
    pub fn clear(&self) {
        self.top.set(None);
    }

    /// Room in points that the page leaves right of and below its contents.
    pub fn set_gap(&self, gap: f32) {
        self.gap.set(gap);
    }

    pub fn gap(&self) -> f32 {
        self.gap.get()
    }

    /// Top of what was drawn at the lower edge so far.
    pub fn top(&self) -> Option<Pixels> {
        self.top.get()
    }

    /// Goes into an element with a position, which then counts.
    pub fn mark(&self) -> impl IntoElement {
        let floor = self.top.clone();
        let place = move |bounds: Bounds<Pixels>, _: &mut Window, _: &mut App| {
            floor.set(Some(floor.get().map_or(bounds.top(), |top| top.min(bounds.top()))));
        };
        canvas(place, |_, (), _, _| {}).absolute().inset_0()
    }
}

impl DetailPane {
    /// `place` and `page` are in points from the corner below the title bar of the app window.
    pub fn new(
        id: &'static str,
        memory: &Entity<PaneMemory>,
        (glyph, title): (&'static str, impl Into<SharedString>),
        (place, page, size): (PanePlace, Area, PaneSize),
        body: impl IntoElement,
        on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id,
            memory: memory.clone(),
            glyph,
            title: title.into(),
            place,
            page,
            size,
            tint: None,
            action: None,
            body: body.into_any_element(),
            bar_off: (0.0, 0.0),
            floor: None,
            on_press: None,
            on_close: Rc::new(on_close),
        }
    }

    /// Color washed over the window.
    pub fn tint(mut self, tint: Option<Hsla>) -> Self {
        self.tint = tint;
        self
    }

    pub fn action(mut self, action: Option<PaneAction>) -> Self {
        self.action = action;
        self
    }

    /// Keep the small bar this much further from the right and lower edges.
    pub fn bar_off(mut self, right: f32, bottom: f32) -> Self {
        self.bar_off = (right, bottom);
        self
    }

    /// Tell `floor` where the small bar stands.
    pub fn floor(mut self, floor: &Floor) -> Self {
        self.floor = Some(floor.clone());
        self
    }

    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(press));
        self
    }

    fn part(&self, name: &str) -> SharedString {
        format!("{}-{name}", self.id).into()
    }

    /// Icon and title at the left of the title bar.
    fn heading(&self, cx: &App) -> [Div; 2] {
        let pal = palette(cx);
        let mark = div().flex().flex_none().items_center().justify_center().size(pt(ICON_SIZE + 4.0));
        let mark = mark.text_color(pal.text_secondary).child(icon(self.glyph, ICON_SIZE));
        let title = div().min_w_0().truncate().role_text(TextRole::Label).strong().text_color(pal.text_primary);
        [mark, title.child(written(self.title.clone()))]
    }

    fn on_state(&self, change: impl Fn(&mut PaneState) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) {
        let memory = self.memory.clone();
        move |_, _, cx| memory.update(cx, |memory, cx| memory.change(&change, cx))
    }

    /// Title, then Toàn trang · Ghim · Thu nhỏ · Phóng to · Đóng; a sheet can only be made small.
    fn title_bar(&mut self, window: &Window, cx: &App) -> Div {
        let state = self.memory.read(cx).state;
        let hint = PinHint::of(&state, view_size(window).0);
        let action = self.action.take().map(|PaneAction { glyph, name, run }| {
            IconButton::new(self.part("action"), glyph, name).on_click(move |event, window, cx| run(event, window, cx))
        });
        let close = self.on_close.clone();
        let close = IconButton::new(self.part("close"), lucide::X, "Đóng (Esc)")
            .on_click(move |event, window, cx| close(event, window, cx));
        let buttons = div().flex().flex_none().items_center().gap(pt(2.0)).pr(pt(5.0));
        let shrink = IconButton::new(self.part("minimize"), lucide::MINUS, "Thu nhỏ")
            .on_click(self.on_state(|state| state.minimized = true));
        let buttons = if matches!(self.place, PanePlace::Sheet(_)) {
            buttons.children(action).child(shrink).child(close)
        } else {
            let pin = IconButton::new(self.part("pin"), lucide::PIN, hint.text())
                .active(state.pinned)
                .enabled(hint != PinHint::TooNarrow)
                .on_click(self.on_state(PaneState::toggle_pin));
            let (glyph, name) = if state.maximized {
                (lucide::MINIMIZE_2, "Thu về cỡ cũ")
            } else {
                (lucide::MAXIMIZE_2, "Phóng to")
            };
            let grow = IconButton::new(self.part("maximize"), glyph, name)
                .enabled(!state.pinned)
                .on_click(self.on_state(|state| state.maximized = !state.maximized));
            buttons.children(action).child(pin).child(shrink).child(grow).child(close)
        };
        let [mark, title] = self.heading(cx);
        let title = div().flex().flex_1().min_w_0().pl(pt(8.0)).pr(pt(10.0)).child(title);
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(pt(TITLE_HEIGHT))
            .pl(pt(9.0))
            .child(self.movable(div().id(self.part("title"))).h_full().child(mark).child(title))
            .child(buttons)
    }

    /// The part of the title bar that moves a floating window.
    fn movable(&self, bar: Stateful<Div>) -> Stateful<Div> {
        let bar = bar.flex().flex_1().min_w_0().items_center();
        match self.place {
            PanePlace::Floating(area) => self.draggable(bar, area, Grip::Move),
            _ => bar,
        }
    }

    /// Dragging `part` moves or resizes the window, which is at `area`.
    fn draggable(&self, part: Stateful<Div>, area: Area, grip: Grip) -> Stateful<Div> {
        let (memory, id) = (self.memory.clone(), self.id);
        part.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default()).on_drag(
            Held { id, grip },
            move |held, _, window, cx| {
                let at = window.mouse_position();
                memory.update(cx, |memory, _| memory.held = Some((area, at)));
                let (id, grip) = (held.id, held.grip);
                cx.new(|_| Held { id, grip })
            },
        )
    }

    /// Strips along the edges of the window, which is at `area`, that resize it.
    fn edges(&self, area: Area) -> Vec<Stateful<Div>> {
        let mut strips = Vec::new();
        for (x, y) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (1, -1), (-1, 1)] {
            let corner = x != 0 && y != 0;
            let cursor = match (x, y) {
                (0, _) => CursorStyle::ResizeUpDown,
                (_, 0) => CursorStyle::ResizeLeftRight,
                _ if x == y => CursorStyle::ResizeUpLeftDownRight,
                _ => CursorStyle::ResizeUpRightDownLeft,
            };
            let out = pt(-0.5 * EDGE);
            let side = pt(if corner { CORNER } else { EDGE });
            let strip = div().id(self.part(&format!("edge{x}{y}"))).absolute().cursor(cursor);
            let strip = match x {
                -1 => strip.left(out).w(side),
                1 => strip.right(out).w(side),
                _ => strip.left_0().right_0(),
            };
            let strip = match y {
                -1 => strip.top(out).h(side),
                1 => strip.bottom(out).h(side),
                _ => strip.top_0().bottom_0(),
            };
            strips.push(self.draggable(strip.occlude(), area, Grip::Resize { x, y }));
        }
        strips
    }

    /// What the window is filled with: the surface, and the color of a note over it.
    fn fill(&self, cx: &App) -> Hsla {
        let surface = palette(cx).bg_elevated;
        self.tint.map_or(surface, |tint| surface.blend(tint))
    }

    fn card(&self, window: &Window, cx: &App) -> Div {
        let pal = palette(cx);
        let card = div().flex().flex_col().bg(self.fill(cx)).border(pt(1.0)).border_color(pal.border);
        card.rounded(pt(ROUNDING)).shadow(popup_shadow(&pal, window)).text_color(pal.text_primary)
    }

    /// Title bar, line and contents, for a window this wide.
    fn contents(&mut self, width: f32, window: &Window, cx: &App) -> [Div; 2] {
        let bar = self.title_bar(window, cx).border_b(pt(1.0)).border_color(palette(cx).border);
        let side = readable_margin(width, PAD, self.size.max_content) - 1.0;
        let body = std::mem::replace(&mut self.body, Empty.into_any_element());
        let body = div().flex().flex_col().flex_1().min_h_0().px(pt(side)).py(pt(PAD - 1.0)).child(body);
        [bar, body]
    }

    /// The small bar that stands for a minimized window.
    fn bar(&self, window: &Window, cx: &App) -> Div {
        let close = self.on_close.clone();
        let close = IconButton::new(self.part("bar-close"), lucide::X, "Đóng")
            .on_click(move |event, window, cx| close(event, window, cx));
        let restore = IconButton::new(self.part("restore"), lucide::CHEVRON_UP, "Mở lại cửa sổ")
            .on_click(self.on_state(|state| state.minimized = false));
        let [mark, title] = self.heading(cx);
        let bar = self.card(window, cx).flex_row().items_center().gap(pt(4.0)).px(pt(9.0)).py(pt(1.0));
        let bar = bar.child(mark).child(title.max_w(pt(BAR_TITLE))).child(restore).child(close);
        let bar = bar.children(self.floor.as_ref().map(Floor::mark));
        bar.absolute().right(pt(PAD + self.bar_off.0)).bottom(pt(PAD + self.bar_off.1)).occlude()
    }
}

impl RenderOnce for DetailPane {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let layer = || div().absolute().inset_0();
        let at = |card: Div, area: Area| {
            let card = card.absolute().left(pt(area.left)).top(pt(area.top));
            card.w(pt(area.width())).h(pt(area.height())).occlude()
        };
        let press = self.on_press.take();
        let named = |card: Div, id: SharedString, title: SharedString| {
            let card = card.id(id).role(Role::Dialog).aria_label(title);
            card.when_some(press, |card, press| card.capture_any_mouse_down(move |_, window, cx| press(window, cx)))
        };
        let (window_id, title) = (self.part("window"), self.title.clone());
        match self.place {
            PanePlace::Column => {
                let column = div().flex().flex_col().flex_none().h_full().w(pt(DOCK_WIDTH));
                let column = column.bg(self.fill(cx)).border(pt(1.0)).border_color(pal.border);
                let column = if pal.is_deep { column.rounded_r(pt(SHEET_RADIUS)) } else { column };
                let column = column.text_color(pal.text_primary).children(self.contents(DOCK_WIDTH, window, cx));
                named(column, window_id, title).into_any_element()
            }
            PanePlace::Bar => layer().child(self.bar(window, cx)).into_any_element(),
            PanePlace::Maximized(area) => {
                let card = at(self.card(window, cx), area).children(self.contents(area.width(), window, cx));
                layer().child(named(card, window_id, title)).into_any_element()
            }
            PanePlace::Sheet(area) => {
                let close = self.on_close.clone();
                let veil = div().id(self.part("veil")).absolute().inset_0().bg(pal.scrim).occlude();
                let veil = veil.on_click(move |event, window, cx| close(event, window, cx));
                let card = at(self.card(window, cx), area).children(self.contents(area.width(), window, cx));
                let sheet = div().absolute().left_0().right_0().bottom_0().top(pt(-title_bar::HEIGHT));
                sheet.child(veil).child(named(card, window_id, title)).into_any_element()
            }
            PanePlace::Floating(area) => {
                let (memory, id, page, size) = (self.memory.clone(), self.id, self.page, self.size);
                let follow = move |event: &DragMoveEvent<Held>, window: &mut Window, cx: &mut App| {
                    let (held, grip) = (event.drag(cx).id, event.drag(cx).grip);
                    if held != id {
                        return;
                    }
                    let (at, unit) = (event.event.position, pt_px(1.0, window));
                    memory.update(cx, |memory, cx| {
                        let Some((from, start)) = memory.held else { return };
                        let moved = ((at.x - start.x) / unit, (at.y - start.y) / unit);
                        memory.change(|state| state.normal = Some(dragged(from, grip, moved, page, size)), cx);
                    });
                };
                let edges = self.edges(area);
                let card = at(self.card(window, cx), area).children(self.contents(area.width(), window, cx));
                let card = named(card, window_id, title).child(corner_mark(pal.border)).children(edges);
                layer().on_drag_move(follow).child(card).into_any_element()
            }
        }
    }
}

/// The lines in the lower right corner of a window that can be resized.
fn corner_mark(ink: Hsla) -> impl IntoElement {
    let draw = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let (corner, unit) = (bounds.bottom_right(), pt_px(1.0, window));
        for reach in [2.0, 6.0, 10.0].map(|reach| unit * reach) {
            let ends = [point(corner.x - reach, corner.y), point(corner.x, corner.y - reach)];
            line(&ends, unit, ink, window);
        }
    };
    canvas(|_, _, _| (), draw).absolute().right(pt(3.0)).bottom(pt(3.0)).size(pt(12.0))
}

/// Size of the app window that [`PaneState::place`] asks for.
pub fn screen(window: &Window) -> (f32, f32) {
    view_size(window)
}
