//! Right-click menus, with rows that open a second menu beside the first.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    anchored, canvas, deferred, div, point, px, AnyElement, App, Bounds, ClickEvent, Context, Div, ElementId, Entity, FocusHandle,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, Window,
};
use gpui_component::FocusTrapElement;

use super::popup::{arrow_keys, surface, BORDER, MENU_PAD, MENU_PRIORITY, SCREEN_MARGIN};
pub(in crate::gpui_ui) use super::popup::Close;
use super::menu::message_row;
use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, sign, TextRoleExt};
use crate::gpui_ui::theme::{message_menu_shadow, palette, pt, pt_px, view_edges};
use crate::ui_core::control_metrics::CONTEXT_MENU_ROW;
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

/// How long the pointer rests on another row before the open second menu gives way. On its way
/// into that menu it may cross rows.
const TURN: Duration = Duration::from_millis(150);

/// The menus of messages look a little different from the other ones.
#[derive(Clone, Copy)]
pub enum MenuLook {
    Page,
    /// Rows like those of a popover, with more room between them.
    Popover,
    /// The height of its rows, and how far it still is from its place while it opens.
    Message { height: f32, slide: f32 },
}

impl MenuLook {
    /// Room around the rows, inside the border.
    fn pad(self) -> f32 {
        match self {
            Self::Page | Self::Popover => MENU_PAD,
            Self::Message { .. } => 9.0,
        }
    }

    /// The same in the second menu.
    fn nested_pad(self) -> f32 {
        match self {
            Self::Page | Self::Popover => MENU_PAD,
            Self::Message { .. } => 5.0,
        }
    }

    /// Room between a menu and the one opened from it.
    fn gap(self) -> f32 {
        match self {
            Self::Page | Self::Popover => 3.0,
            Self::Message { .. } => 4.0,
        }
    }

    /// Room between two rows.
    fn row_gap(self) -> f32 {
        match self {
            Self::Popover => 6.0,
            Self::Page | Self::Message { .. } => 1.0,
        }
    }

    fn screen_margin(self) -> f32 {
        match self {
            Self::Page | Self::Popover => SCREEN_MARGIN,
            Self::Message { .. } => 8.0,
        }
    }

    /// Width of a card around rows of `width`.
    fn card_width(self, width: f32) -> f32 {
        width + 2.0 * (self.pad() + BORDER)
    }

    fn nested_width(self, width: f32) -> f32 {
        width + 2.0 * (self.nested_pad() + BORDER)
    }

    fn card(self, pad: f32, window: &Window, cx: &App) -> Div {
        let card = surface(pad, window, cx);
        match self {
            Self::Page | Self::Popover => card,
            Self::Message { .. } => {
                let pal = palette(cx);
                card.rounded(pt(8.0)).bg(pal.bg_popover).shadow(message_menu_shadow(&pal, window))
            }
        }
    }

    /// Left edge of a card of `width` opened at `at`, on a screen from `start` to `end`.
    fn left(self, at: f32, width: f32, (start, end): (f32, f32)) -> f32 {
        match self {
            // Without room at the right, the menu opens to the left of the pointer.
            Self::Page | Self::Popover if at + width > end => at - width,
            Self::Page | Self::Popover => at,
            Self::Message { .. } => at.min(end - width - self.screen_margin()).max(start + self.screen_margin()),
        }
    }
}

/// Row of a right-click menu.
pub enum MenuRow {
    Plain(AnyElement),
    Nested(SubMenu),
}

impl<E: IntoElement> From<E> for MenuRow {
    fn from(row: E) -> Self {
        Self::Plain(row.into_any_element())
    }
}

/// Row that opens a second menu.
pub struct SubMenu {
    pub glyph: &'static str,
    pub text: SharedString,
    pub width: f32,
    pub rows: Vec<AnyElement>,
    /// What a click on the row itself does, besides opening the menu.
    pub on_click: Option<ClickHandler>,
}

type Rows = Rc<dyn Fn(&Close, &mut Window, &mut App) -> Vec<MenuRow>>;

/// An element with a menu that opens at the pointer on a right click.
#[derive(IntoElement)]
pub struct ContextMenu {
    id: ElementId,
    width: f32,
    target: AnyElement,
    rows: Rows,
}

/// Whether and where a menu is open.
pub struct MenuState {
    at: Option<Point<Pixels>>,
    focus: FocusHandle,
    /// What had the focus before the menu took it.
    focused_before: Option<FocusHandle>,
    /// Row whose second menu is open.
    nested: Option<usize>,
    nested_focus: FocusHandle,
    /// What had the focus in the first menu before the second one took it.
    opener: Option<FocusHandle>,
    /// Where the second menu is on screen.
    nested_area: Rc<Cell<Option<Bounds<Pixels>>>>,
    turn: Option<Task<()>>,
    _focus_out: Subscription,
}

impl MenuState {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let focus_out = cx.on_focus_out(&focus, window, |menu: &mut Self, _, window, cx| menu.left(window, cx));
        Self {
            at: None,
            focus,
            focused_before: None,
            nested: None,
            nested_focus: cx.focus_handle(),
            opener: None,
            nested_area: Rc::default(),
            turn: None,
            _focus_out: focus_out,
        }
    }

    pub fn is_open(&self) -> bool {
        self.at.is_some()
    }

    pub fn open(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.at.replace(at).is_none() {
            self.focused_before = window.focused(cx);
        }
        self.nested = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.at = None;
        self.nested = None;
        self.turn = None;
        if let Some(focus) = self.focused_before.take() {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    /// The pointer rests on a row that opens `nested`.
    fn point_at(&mut self, nested: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.turn = None;
        if self.nested.is_none() {
            return self.show(nested, window, cx);
        }
        if self.nested != nested {
            self.turn = Some(cx.spawn_in(window, async move |menu, cx| {
                cx.background_executor().timer(TURN).await;
                let _ = menu.update_in(cx, |menu, window, cx| menu.show(nested, window, cx));
            }));
        }
    }

    fn show(&mut self, nested: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if self.nested == nested {
            return;
        }
        if self.nested_focus.contains_focused(window, cx) {
            self.opener.as_ref().unwrap_or(&self.focus).focus(window, cx);
        }
        self.nested = nested;
        self.nested_area.set(None);
        cx.notify();
    }

    /// The focus went elsewhere, where it stays.
    fn left(&mut self, window: &Window, cx: &mut Context<Self>) {
        if window.is_window_active() {
            self.forget(cx);
        }
    }

    /// The part of the window with the menu is no longer drawn.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        if self.at.take().is_some() {
            self.nested = None;
            self.turn = None;
            self.focused_before = None;
            cx.notify();
        }
    }
}

pub fn context_menu(
    id: impl Into<ElementId>,
    width: f32,
    target: impl IntoElement,
    rows: impl Fn(&Close, &mut Window, &mut App) -> Vec<MenuRow> + 'static,
) -> ContextMenu {
    ContextMenu { id: id.into(), width, target: target.into_any_element(), rows: Rc::new(rows) }
}

impl RenderOnce for ContextMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = (self.id.clone(), "menu");
        let state = window.use_keyed_state(key, cx, MenuState::new);
        let opened = state.clone();
        let rows = self.rows;
        let menu = menu_popup(&state, MenuLook::Page, self.width, |close, window, cx| rows(close, window, cx), window, cx);
        div()
            .id(self.id)
            .min_w_0()
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                opened.update(cx, |menu, cx| menu.open(event.position, window, cx));
                cx.stop_propagation();
            })
            .child(self.target)
            .children(menu)
    }
}

type Button = Box<dyn FnOnce(ClickHandler, bool, &mut Window, &mut App) -> AnyElement>;

/// A button with a menu that opens below it, from its right edge where the window ends too soon.
#[derive(IntoElement)]
pub struct MenuButton {
    id: ElementId,
    width: f32,
    button: Button,
    rows: Rows,
}

/// `button` draws the button from what a click does and whether the menu is open.
pub fn menu_button(
    id: impl Into<ElementId>,
    width: f32,
    button: impl FnOnce(ClickHandler, bool, &mut Window, &mut App) -> AnyElement + 'static,
    rows: impl Fn(&Close, &mut Window, &mut App) -> Vec<MenuRow> + 'static,
) -> MenuButton {
    MenuButton { id: id.into(), width, button: Box::new(button), rows: Rc::new(rows) }
}

/// Where a button with a menu is, and whether the menu was open as the pointer went down.
#[derive(Default)]
struct ButtonPlace {
    area: Cell<Bounds<Pixels>>,
    was_open: Cell<bool>,
}

impl RenderOnce for MenuButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state((self.id.clone(), "menu"), cx, MenuState::new);
        let place = window.use_keyed_state((self.id.clone(), "place"), cx, |_, _| Rc::<ButtonPlace>::default());
        let place = place.read(cx).clone();
        let (opened, at, width) = (state.clone(), place.clone(), MenuLook::Page.card_width(self.width));
        let click: ClickHandler = Rc::new(move |event, window, cx| {
            // The press that closed the menu does not open it again.
            if !matches!(event, ClickEvent::Mouse(_)) || !at.was_open.get() {
                let area = at.area.get();
                let end = view_edges(window).2;
                let fits = area.left() / pt_px(1.0, window) + width <= end;
                let corner = if fits { area.bottom_left() } else { area.bottom_right() };
                opened.update(cx, |menu, cx| menu.open(corner, window, cx));
            }
        });
        let button = (self.button)(click, state.read(cx).is_open(), window, cx);
        let rows = self.rows;
        let menu = menu_popup(&state, MenuLook::Page, self.width, |close, window, cx| rows(close, window, cx), window, cx);
        let (measured, pressed) = (place.clone(), place);
        let measure = canvas(move |bounds, _, _| measured.area.set(bounds), |_, (), _, _| ()).absolute().inset_0();
        div()
            .id(self.id)
            .relative()
            .flex_none()
            .block_mouse_except_scroll()
            .capture_any_mouse_down(move |_, _, cx| pressed.was_open.set(state.read(cx).is_open()))
            .child(measure)
            .child(button)
            .children(menu)
    }
}

/// The menu of `state` with its rows, while it is open.
pub fn menu_popup(
    state: &Entity<MenuState>,
    look: MenuLook,
    width: f32,
    rows: impl FnOnce(&Close, &mut Window, &mut App) -> Vec<MenuRow>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Div> {
    let at = state.read(cx).at?;
    let closed = state.clone();
    let close: Close = Rc::new(move |window, cx| closed.update(cx, |menu, cx| menu.close(window, cx)));
    let rows = rows(&close, window, cx);
    let (start, above, end, below) = view_edges(window);
    let unit = pt_px(1.0, window);
    let left = look.left(at.x / unit, look.card_width(width), (start, end)) * unit;
    let popup = match look {
        MenuLook::Page | MenuLook::Popover => anchored().position(point(left, at.y)),
        MenuLook::Message { height, slide } => {
            let margin = look.screen_margin();
            let top = (at.y / unit).min(below - height - margin).max(above + margin);
            anchored().position(point(left, (top + slide) * unit)).snap_to_window()
        }
    };
    let popup = popup.child(menu_card(state, (look, at, width), rows, close, window, cx));
    // A menu that opened upwards ends just before the pointer. The target must not react to it.
    let corner = point(at.x - px(1.0), at.y - px(1.0));
    let shield = anchored().position(corner).child(div().size(px(3.0)).occlude());
    let menu = div().child(deferred(shield).with_priority(MENU_PRIORITY));
    Some(menu.child(deferred(popup).with_priority(MENU_PRIORITY)))
}

fn menu_card(
    state: &Entity<MenuState>,
    (look, at, width): (MenuLook, Point<Pixels>, f32),
    rows: Vec<MenuRow>,
    close: Close,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let MenuState { focus, nested_area, .. } = state.read(cx);
    let (focus, nested_area) = (focus.clone(), nested_area.clone());
    let (start, _, end, _) = view_edges(window);
    let left = look.left(at.x / pt_px(1.0, window), look.card_width(width), (start, end));
    let rows: Vec<AnyElement> = rows
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let aims_at = matches!(row, MenuRow::Nested(_)).then_some(index);
            let hovered = state.clone();
            let row = match row {
                MenuRow::Plain(row) => row,
                MenuRow::Nested(sub) => {
                    let right = left + look.card_width(width) + look.gap();
                    let nested_width = look.nested_width(sub.width);
                    let fits_right = right + nested_width + look.screen_margin() <= end;
                    let before = left - look.gap() - nested_width;
                    let offset = if fits_right || before < start + look.screen_margin() { right } else { before } - left;
                    let offset = offset - look.pad() - BORDER;
                    nested_row(state, look, index, offset, sub, window, cx).into_any_element()
                }
            };
            div()
                .id(("menu-row", index))
                .on_hover(move |over, window, cx| {
                    if *over {
                        hovered.update(cx, |menu, cx| menu.point_at(aims_at, window, cx));
                    }
                })
                .child(row)
                .into_any_element()
        })
        .collect();
    let (outside, escape, menu) = (close.clone(), close, focus.clone());
    look.card(look.pad(), window, cx)
        .occlude()
        .w(pt(look.card_width(width)))
        .gap(pt(look.row_gap()))
        .track_focus(&focus)
        .on_mouse_down_out(move |event, window, cx| {
            if !nested_area.get().is_some_and(|area| area.contains(&event.position)) {
                outside(window, cx);
            }
        })
        .on_key_down(move |event, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                return escape(window, cx);
            }
            arrow_keys(&menu, event, window, cx);
        })
        .children(rows)
        .focus_trap("menu-trap", &focus)
}

/// Row number `index` with its second menu, whose card starts `offset` to the right of the row.
fn nested_row(
    state: &Entity<MenuState>,
    look: MenuLook,
    index: usize,
    offset: f32,
    sub: SubMenu,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let pal = palette(cx);
    let open = state.read(cx).nested == Some(index);
    let enter: Close = {
        let state = state.clone();
        Rc::new(move |window, cx| {
            state.update(cx, |menu, cx| {
                menu.turn = None;
                menu.show(Some(index), window, cx);
                if !menu.nested_focus.contains_focused(window, cx) {
                    menu.opener = window.focused(cx);
                    menu.nested_focus.focus(window, cx);
                }
            });
        })
    };
    let clicked = enter.clone();
    let button = Press::new(("menu-nested", index), sub.text.clone())
        .role(Role::MenuItem)
        .on_click(Some(sub.on_click.unwrap_or_else(|| Rc::new(move |_, window, cx| clicked(window, cx)))))
        .render(window, cx)
        .aria_expanded(open)
        .on_key_down(move |event, window, cx| {
            if event.keystroke.key == "right" {
                cx.stop_propagation();
                enter(window, cx);
            }
        });
    let button = match look {
        MenuLook::Page => button
            .w_full()
            .h(pt(CONTEXT_MENU_ROW))
            .pl(pt(8.0))
            .pr(pt(11.0))
            .whitespace_nowrap()
            .role_text(TextRole::Label)
            .text_color(pal.text_primary)
            .when(open, |el| el.bg(pal.bg_selected))
            .hover(|style| style.bg(pal.bg_hover))
            .child(icon(sub.glyph, 13.0).mr(pt(6.5)))
            .child(div().flex_1().child(sub.text))
            .child(sign("⏵", 13.0)),
        MenuLook::Popover => button
            .w_full()
            .h(pt(20.0))
            .pl(pt(2.0))
            .pr(pt(5.0))
            .whitespace_nowrap()
            .role_text(TextRole::Body)
            .text_color(pal.text_primary)
            .when(open, |el| el.bg(pal.bg_selected))
            .hover(|style| style.bg(pal.bg_hover))
            .child(div().flex_1().child(sub.text))
            .child(sign("⏵", 13.0)),
        MenuLook::Message { .. } => message_row(button, Some(sub.glyph), sub.text, pal.text_primary, pal.bg_hover)
            .when(open, |el| el.bg(pal.bg_hover))
            .child(div().flex_1())
            .child(icon(lucide::CHEVRON_RIGHT, 12.0).top_0().mr(pt(6.0)).text_color(pal.text_muted)),
    };
    let card = open.then(|| {
        let MenuState { nested_focus, nested_area, .. } = state.read(cx);
        let (focus, area) = (nested_focus.clone(), nested_area.clone());
        let (hovered, left, keys) = (state.clone(), state.clone(), focus.clone());
        let place = canvas(move |bounds, _, _| area.set(Some(bounds)), |_, (), _, _| ()).absolute().inset_0();
        let card = look
            .card(look.nested_pad(), window, cx)
            .id(("menu-nested-card", index))
            .relative()
            .occlude()
            .w(pt(look.nested_width(sub.width)))
            .gap(pt(look.row_gap()))
            .track_focus(&focus)
            .on_hover(move |over, _, cx| {
                if *over {
                    hovered.update(cx, |menu, _| menu.turn = None);
                }
            })
            .on_key_down(move |event, window, cx| {
                if matches!(event.keystroke.key.as_str(), "left" | "escape") {
                    cx.stop_propagation();
                    return left.update(cx, |menu, cx| {
                        menu.turn = None;
                        menu.show(None, window, cx);
                    });
                }
                arrow_keys(&keys, event, window, cx);
            })
            .child(place)
            .children(sub.rows);
        let popup = anchored().snap_to_window_with_margin(pt_px(look.screen_margin(), window)).child(card);
        let popup = deferred(popup).with_priority(MENU_PRIORITY + 1);
        div().absolute().left(pt(offset)).top(pt(-look.nested_pad() - BORDER)).child(popup)
    });
    div().relative().child(button).children(card)
}
