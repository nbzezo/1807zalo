//! Titled card floating in the middle of the window.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, point, px, AnyElement, App, AppContext, Bounds, ClickEvent, Context, Div, DragMoveEvent, ElementId,
    Empty, FocusHandle, Global, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, Point, Render,
    RenderOnce, SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};

use super::paint::{close_cross, line};
use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, window_shadow};
use crate::ui_core::type_scale::{self, TextRole};
use crate::ui_core::window_place::{Area, Edge};

const PAD: f32 = 13.0;
/// The same around small windows and questions.
const SMALL_PAD: f32 = 5.0;
const ASKING_PAD: f32 = 17.0;
/// The same at the sides of a window that shows a document.
pub const ROOMY_PAD: f32 = 17.0;
/// Title row with the line under it.
const HEADER: f32 = 49.0;
const CLOSE: f32 = 21.0;
const CLOSE_HINT: &str = "Đóng";
/// How far from its edge a window is pulled at, and the least it is pulled to.
const GRIP: f32 = 6.0;
pub const LEAST: (f32, f32) = (260.0, 160.0);

/// Where the user put the windows that can be moved, until the program ends.
#[derive(Default)]
struct Places(HashMap<ElementId, Place>);

impl Global for Places {}

#[derive(Clone, Copy, Default)]
struct Place {
    /// Where it was put, and whether its size was set too.
    put: Option<(Area, bool)>,
    /// The card and what it moves in, as drawn last.
    card: Bounds<Pixels>,
    room: Bounds<Pixels>,
    /// Where the card is held.
    held: Point<Pixels>,
}

/// A window being moved.
struct Moving(ElementId);

/// A window whose edge is being pulled.
struct Pulling(ElementId, Edge);

impl Render for Moving {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Render for Pulling {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Place {
    /// `at` inside the room, in points.
    fn inside(&self, at: Point<Pixels>, window: &Window) -> (f32, f32) {
        let (unit, at) = (pt_px(1.0, window), at - self.room.origin);
        (at.x / unit, at.y / unit)
    }

    fn room_size(&self, window: &Window) -> (f32, f32) {
        let unit = pt_px(1.0, window);
        (self.room.size.width / unit, self.room.size.height / unit)
    }

    fn area(&self, window: &Window) -> Area {
        let ((x, y), unit) = (self.inside(self.card.origin, window), pt_px(1.0, window));
        Area { x, y, width: self.card.size.width / unit, height: self.card.size.height / unit }
    }

    fn is_sized(&self) -> bool {
        self.put.is_some_and(|(_, sized)| sized)
    }
}

/// Width and height the user gave the window `id`, in points.
pub fn chosen_size(id: &ElementId, window: &Window, cx: &App) -> Option<(f32, f32)> {
    let place = place_of(id, cx);
    let (area, _) = place.put?;
    let area = area.inside(place.room_size(window));
    Some((area.width, area.height))
}

/// Where the window `id` that can be moved is, as drawn last.
pub fn card_bounds(id: &'static str, cx: &App) -> Bounds<Pixels> {
    place_of(&id.into(), cx).card
}

fn place_of(id: &ElementId, cx: &App) -> Place {
    cx.try_global::<Places>().and_then(|places| places.0.get(id)).copied().unwrap_or_default()
}

fn change_place(id: &ElementId, cx: &mut App, change: impl FnOnce(&mut Place)) {
    change(cx.default_global::<Places>().0.entry(id.clone()).or_default());
}

/// The parts of a window that change its size when they are dragged.
fn grips(id: &ElementId) -> impl Iterator<Item = Stateful<Div>> + '_ {
    Edge::ALL.into_iter().enumerate().map(|(at, edge)| {
        let grip = div().id((id.clone(), format!("edge-{at}"))).absolute();
        let grip = match edge.across {
            0 => grip.left_0().right_0(),
            1.. => grip.right_0().w(pt(GRIP)),
            _ => grip.left_0().w(pt(GRIP)),
        };
        let grip = match edge.down {
            0 => grip.top_0().bottom_0(),
            1.. => grip.bottom_0().h(pt(GRIP)),
            _ => grip.top_0().h(pt(GRIP)),
        };
        let grip = match (edge.across, edge.down) {
            (0, _) => grip.cursor_ns_resize(),
            (_, 0) => grip.cursor_ew_resize(),
            (across, down) if across == down => grip.cursor_nwse_resize(),
            _ => grip.cursor_nesw_resize(),
        };
        let pulled = Pulling(id.clone(), edge);
        grip.occlude().on_drag(pulled, |pulled, _, _, cx| {
            let Pulling(id, edge) = pulled;
            cx.new(|_| Pulling(id.clone(), *edge))
        })
    })
}

/// Lines in the lower right corner of a window whose size can be changed.
fn corner_mark(color: Hsla) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let (unit, end) = (pt_px(1.0, window), bounds.bottom_right());
        for reach in [3.0, 7.0, 11.0] {
            let [up, left] = [point(px(0.0), -unit * reach), point(-unit * reach, px(0.0))];
            line(&[end + up, end + left], unit, color, window);
        }
    };
    div().absolute().right(pt(3.0)).bottom(pt(3.0)).size(pt(11.0)).child(canvas(|_, _, _| (), paint).size_full())
}

/// What the card of a window that can be moved stands in. With a `least` size the window stays in
/// the middle.
fn room(id: &ElementId, least: Option<(f32, f32)>) -> Div {
    let (moved, pulled, drawn) = (id.clone(), id.clone(), id.clone());
    div()
        .on_drag_move(move |event: &DragMoveEvent<Moving>, window, cx| {
            if event.drag(cx).0 != moved {
                return;
            }
            let place = place_of(&moved, cx);
            let at = place.inside(event.event.position - place.held, window);
            let area = place.area(window).moved_to(at, place.room_size(window));
            change_place(&moved, cx, |place| place.put = Some((area, place.is_sized())));
            window.refresh();
        })
        .on_drag_move(move |event: &DragMoveEvent<Pulling>, window, cx| {
            let Pulling(id, edge) = event.drag(cx);
            if *id != pulled {
                return;
            }
            let (edge, place) = (*edge, place_of(&pulled, cx));
            let at = place.inside(event.event.position, window);
            let (area, room) = (place.area(window), place.room_size(window));
            let area = match least {
                Some(least) => area.pulled_around_middle(edge, at, least, room),
                None => area.pulled_to(edge, at, LEAST, room),
            };
            change_place(&pulled, cx, |place| place.put = Some((area, true)));
            window.refresh();
        })
        .on_children_prepainted(move |children, _, cx| {
            if let [card, room] = children[..] {
                change_place(&drawn, cx, |place| (place.card, place.room) = (card, room));
            }
        })
}

/// Covers its parent without blocking what is around the card.
#[derive(IntoElement)]
pub struct FloatingWindow {
    id: ElementId,
    title: SharedString,
    /// Icon before the title.
    glyph: Option<&'static str>,
    content: AnyElement,
    /// Width and height of the card, when they do not follow its content.
    size: Option<(f32, f32)>,
    /// The card has the measures of a window that shows a document.
    roomy: bool,
    /// The card holds a form: much room around it and the title at its start.
    form: bool,
    /// Width of a card in the upper left corner, as high as its content.
    corner: Option<f32>,
    /// Room to the right of it and below, for a card in the lower right corner.
    lower: Option<(f32, f32)>,
    /// Width of a card framed in the accent color.
    framed: Option<f32>,
    /// Width of a card in the middle, as high as its content.
    wide: Option<f32>,
    /// Focus of the card. Kept off its surroundings, which would take clicks from what is there.
    focus: Option<FocusHandle>,
    /// The user can move it and change its size. Until then it is at most this high.
    free: Option<f32>,
    /// The user can change its size, not below this one, but it stays in the middle.
    least: Option<(f32, f32)>,
    /// Drawn without a cross, like a window whose content has a button to close it.
    plain: bool,
    /// The title stands on the color of the card.
    bare: bool,
    /// `None`: only the buttons of the content close it.
    on_close: Option<ClickHandler>,
}

impl FloatingWindow {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        content: impl IntoElement,
        on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        let on_close: ClickHandler = Rc::new(on_close);
        Self { on_close: Some(on_close), ..Self::bare(id, title, content) }
    }

    /// Card this wide for a question that its content answers, with much room around it and no shadow.
    pub fn asking(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        content: impl IntoElement,
        width: f32,
    ) -> Self {
        Self { wide: Some(width), ..Self::bare(id, title, content) }
    }

    fn bare(id: impl Into<ElementId>, title: impl Into<SharedString>, content: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            glyph: None,
            content: content.into_any_element(),
            size: None,
            roomy: false,
            form: false,
            corner: None,
            lower: None,
            framed: None,
            wide: None,
            focus: None,
            free: None,
            least: None,
            plain: false,
            bare: false,
            on_close: None,
        }
    }

    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    pub fn without_cross(mut self) -> Self {
        self.plain = true;
        self
    }

    /// The user can move it by its title and change its size at its edges. Until then it is as high as
    /// its content, but at most `height`. The content gets the height that is left, and may scroll.
    pub fn movable(mut self, height: f32) -> Self {
        self.free = Some(height);
        self
    }

    /// The user can change its size at its edges, not below `least`. It stays in the middle.
    pub fn resizable(mut self, least: (f32, f32)) -> Self {
        self.least = Some(least);
        self
    }

    /// Icon before the title.
    pub fn led_by(mut self, glyph: &'static str) -> Self {
        self.glyph = Some(glyph);
        self
    }

    /// Card this wide, framed in the accent color.
    pub fn framed(mut self, width: f32) -> Self {
        self.framed = Some(width);
        self
    }

    /// Card this wide in the upper left corner, with less room around its content.
    pub fn in_corner(mut self, width: f32) -> Self {
        self.corner = Some(width);
        self
    }

    /// Card this far from the right and the lower edge.
    pub fn in_lower_corner(mut self, right: f32, bottom: f32) -> Self {
        self.lower = Some((right, bottom));
        self
    }

    /// Leave the title without a color of its own, as over a scrim.
    pub fn with_bare_title(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Card for a question: as large as given, with less room around its content.
    pub fn sized(mut self, width: f32, height: f32) -> Self {
        self.size = Some((width, height));
        self
    }

    /// Card around content this wide, as high as it, with less room around it.
    pub fn as_wide_as(mut self, width: f32) -> Self {
        self.wide = Some(width + 2.0 * (SMALL_PAD + 1.0));
        self
    }

    /// Card around a form this wide, as high as it, with much room around it.
    pub fn for_form(mut self, width: f32) -> Self {
        self.form = true;
        self.wide = Some(width + 2.0 * (ROOMY_PAD + 1.0));
        self
    }

    /// Window for a document, as large as given. Its content is narrower by twice [`ROOMY_PAD`].
    pub fn holding(mut self, width: f32, height: f32) -> Self {
        self.roomy = true;
        self.size = Some((width, height));
        self
    }
}

impl RenderOnce for FloatingWindow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let (pad, header) = match self.framed {
            _ if self.roomy || self.form => (ROOMY_PAD, HEADER),
            _ if self.on_close.is_none() => (ASKING_PAD, 56.0),
            _ if self.size.is_some() || self.corner.or(self.wide).is_some() => (SMALL_PAD, 36.0),
            Some(_) => (19.0, 52.0),
            None => (PAD, HEADER),
        };
        let (line, radius) = if self.framed.is_some() { (pal.primary, 14.0) } else { (pal.border, 12.0) };
        let is_asking = self.on_close.is_none();
        let close = self.on_close.filter(|_| !self.plain).map(|on_close| {
            Press::new((self.id.clone(), "close"), CLOSE_HINT)
                .on_click(Some(on_close))
                .render(window, cx)
                .justify_center()
                .size(pt(CLOSE))
                .text_color(pal.text_primary)
                .child(close_cross())
        });
        let title = div().min_w_0().truncate().role_text(TextRole::Heading).child(self.title.clone());
        let title = title.when(self.form, |el| el.strong());
        let glyph = self.glyph.map(|glyph| icon(glyph, type_scale::size(TextRole::Heading)));
        let title = div().flex().flex_1().min_w_0().items_center().gap(pt(5.0)).children(glyph).child(title);
        let title = title.when(!self.form, |el| el.justify_center());
        let place = self.free.map(|_| ()).or(self.least.map(|_| ())).map(|()| place_of(&self.id, cx));
        let header = div()
            .id((self.id.clone(), "title"))
            .flex()
            .items_center()
            .flex_none()
            .h(pt(header))
            .px(pt(pad))
            .gap(pt(8.0))
            .when(!self.bare, |el| el.bg(pal.bg_hover))
            .rounded_t(pt(radius - 1.0))
            .border_b(pt(1.0))
            .border_color(line)
            .child(title)
            .children(close)
            .when(self.free.is_some(), |el| {
                el.on_drag(Moving(self.id.clone()), |moving, held, window, cx| {
                    let border = pt_px(1.0, window);
                    change_place(&moving.0, cx, |place| place.held = held + point(border, border));
                    cx.new(|_| Moving(moving.0.clone()))
                })
            });
        let content = div().p(pt(pad)).when(self.roomy, |el| el.py(pt(PAD)).flex_1().min_h_0()).child(self.content);
        let content = content.when(self.framed.is_some(), |el| el.pt(pt(17.0)).pb(pt(15.0)));
        let content = content.when(is_asking, |el| el.pt(pt(19.0)));
        let content = content.when(place.is_some(), |el| el.flex().flex_col().flex_1().min_h_0());
        let id = self.id.clone();
        let card = div()
            .id(self.id)
            .role(Role::Dialog)
            .aria_label(self.title)
            .flex()
            .flex_col()
            .flex_none()
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(line)
            .rounded(pt(radius))
            .when(!is_asking, |el| el.shadow(window_shadow(&pal, window)))
            .text_color(pal.text_primary)
            .occlude()
            .when_some(self.focus, |el, focus| el.track_focus(&focus))
            .when_some(self.size, |el, (width, height)| el.w(pt(width)).h(pt(height)))
            .when_some(self.framed.or(self.corner).or(self.wide), |el, width| el.w(pt(width)))
            .child(header)
            .child(content);
        let Some(place) = place else {
            let place = div().absolute().inset_0().flex();
            return match (self.corner, self.lower) {
                (Some(_), _) => place.items_start().p(pt(16.0)).child(card),
                (None, Some((right, bottom))) => {
                    place.items_end().justify_end().pr(pt(right)).pb(pt(bottom)).child(card)
                }
                (None, None) => place.items_center().justify_center().child(card),
            };
        };
        let card = card.child(corner_mark(pal.border)).children(grips(&id));
        let around = room(&id, self.least).absolute().inset_0().flex();
        let height = self.free.unwrap_or(f32::MAX);
        let card = match place.put.map(|(area, sized)| (area.inside(place.room_size(window)), sized)) {
            Some((area, true)) if self.least.is_some() => card.w(pt(area.width)).h(pt(area.height)),
            Some((area, true)) => card.w(pt(area.width)).h(pt(area.height)).absolute().left(pt(area.x)).top(pt(area.y)),
            Some((area, false)) => card.max_h(pt(height)).absolute().left(pt(area.x)).top(pt(area.y)),
            None => card.when(self.free.is_some(), |el| el.max_h(pt(height))),
        };
        let around = match (place.put.filter(|_| self.least.is_none()), self.corner) {
            (Some(_), _) => around,
            (None, Some(_)) => around.items_start().p(pt(16.0)),
            (None, None) => around.items_center().justify_center(),
        };
        around.child(card).child(canvas(|_, _, _| (), |_, (), _, _| ()).absolute().inset_0())
    }
}
