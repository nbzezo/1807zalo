//! Right-click menus, with rows that open a second menu beside the first.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    anchored, canvas, deferred, div, point, px, AnyElement, App, Bounds, Context, ElementId, Entity, FocusHandle,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, Window,
};
use gpui_component::FocusTrapElement;

use super::popup::{arrow_keys, surface, BORDER, MENU_PAD, MENU_PRIORITY, SCREEN_MARGIN};
pub(in crate::gpui_ui) use super::popup::Close;
use super::press::Press;
use crate::gpui_ui::text::{icon, sign, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, view_size};
use crate::ui_core::control_metrics::CONTEXT_MENU_ROW;
use crate::ui_core::type_scale::TextRole;

/// Room between a menu and the one opened from it.
const GAP: f32 = 3.0;
/// How long the pointer rests on another row before the open second menu gives way. On its way
/// into that menu it may cross rows.
const TURN: Duration = Duration::from_millis(150);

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

struct MenuState {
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
        if window.is_window_active() && self.at.take().is_some() {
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

/// Width of a card around rows of `width`.
fn card_width(width: f32) -> f32 {
    width + 2.0 * (MENU_PAD + BORDER)
}

impl RenderOnce for ContextMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = (self.id.clone(), "menu");
        let state = window.use_keyed_state(key, cx, |window, cx| {
            let focus = cx.focus_handle();
            let focus_out =
                cx.on_focus_out(&focus, window, |menu: &mut MenuState, _, window, cx| menu.left(window, cx));
            MenuState {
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
        });
        let (at, opened, closed) = (state.read(cx).at, state.clone(), state.clone());
        let close: Close = Rc::new(move |window, cx| {
            closed.update(cx, |menu, cx| {
                menu.at = None;
                menu.nested = None;
                menu.turn = None;
                if let Some(focus) = menu.focused_before.take() {
                    focus.focus(window, cx);
                }
                cx.notify();
            });
        });
        div()
            .id(self.id)
            .min_w_0()
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                opened.update(cx, |menu, cx| {
                    if menu.at.replace(event.position).is_none() {
                        menu.focused_before = window.focused(cx);
                    }
                    menu.nested = None;
                    menu.focus.focus(window, cx);
                    cx.notify();
                });
                cx.stop_propagation();
            })
            .child(self.target)
            .when_some(at, |el, at| {
                let rows = (self.rows)(&close, window, cx);
                let card = menu_card(&state, at, self.width, rows, close, window, cx);
                let popup = anchored().position(at).child(card);
                // A menu that opened upwards ends just before the pointer. The target must not react to it.
                let corner = point(at.x - px(1.0), at.y - px(1.0));
                let shield = anchored().position(corner).child(div().size(px(3.0)).occlude());
                el.child(deferred(shield).with_priority(MENU_PRIORITY))
                    .child(deferred(popup).with_priority(MENU_PRIORITY))
            })
    }
}

fn menu_card(
    state: &Entity<MenuState>,
    at: Point<Pixels>,
    width: f32,
    rows: Vec<MenuRow>,
    close: Close,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let MenuState { focus, nested, nested_area, .. } = state.read(cx);
    let (focus, nested, nested_area) = (focus.clone(), *nested, nested_area.clone());
    let screen = view_size(window).0;
    // Without room at the right, the menu opens to the left of the pointer.
    let left = at.x / pt_px(1.0, window);
    let left = if left + card_width(width) > screen { left - card_width(width) } else { left };
    let rows: Vec<AnyElement> = rows
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let aims_at = matches!(row, MenuRow::Nested(_)).then_some(index);
            let hovered = state.clone();
            let row = match row {
                MenuRow::Plain(row) => row,
                MenuRow::Nested(sub) => {
                    let right = left + card_width(width) + GAP;
                    let fits_right = right + card_width(sub.width) + SCREEN_MARGIN <= screen;
                    let before = left - GAP - card_width(sub.width);
                    let offset = if fits_right || before < SCREEN_MARGIN { right } else { before } - left;
                    let offset = offset - MENU_PAD - BORDER;
                    nested_row(state, index, nested == Some(index), offset, sub, window, cx).into_any_element()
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
    surface(MENU_PAD, window, cx)
        .occlude()
        .w(pt(card_width(width)))
        .gap(pt(1.0))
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
    index: usize,
    open: bool,
    offset: f32,
    sub: SubMenu,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let pal = palette(cx);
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
        .on_click(Some(Rc::new(move |_, window, cx| clicked(window, cx))))
        .render(window, cx)
        .aria_expanded(open)
        .on_key_down(move |event, window, cx| {
            if event.keystroke.key == "right" {
                cx.stop_propagation();
                enter(window, cx);
            }
        })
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
        .child(sign("⏵", 13.0));
    let card = open.then(|| {
        let MenuState { nested_focus, nested_area, .. } = state.read(cx);
        let (focus, area) = (nested_focus.clone(), nested_area.clone());
        let (hovered, left, keys) = (state.clone(), state.clone(), focus.clone());
        let place = canvas(move |bounds, _, _| area.set(Some(bounds)), |_, (), _, _| ()).absolute().inset_0();
        let card = surface(MENU_PAD, window, cx)
            .id(("menu-nested-card", index))
            .relative()
            .occlude()
            .w(pt(card_width(sub.width)))
            .gap(pt(1.0))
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
        let popup = anchored().snap_to_window_with_margin(pt_px(SCREEN_MARGIN, window)).child(card);
        let popup = deferred(popup).with_priority(MENU_PRIORITY + 1);
        div().absolute().left(pt(offset)).top(pt(-MENU_PAD - BORDER)).child(popup)
    });
    div().relative().child(button).children(card)
}
