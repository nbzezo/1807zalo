//! Large map of a shared place, in place of the conversation it was sent to.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, relative, App, ClipboardItem, Context, Div, FocusHandle, InteractiveElement, MouseButton, MouseMoveEvent,
    ObjectFit, ParentElement, Pixels, Point, ScrollDelta, ScrollEvent, Stateful, Styled, StyledImage, Window,
};

use super::message_place::{pin, streets};
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::desktop::open_external_url;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::pictures::{self, Shown};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, pt_px, shade, solid, view_size, white, Palette};
use crate::ui_core::map_viewer::{
    card_bottom, card_width, map_size, MapView, CARD_MARGIN, CARD_PADDING, CLOSE_SIDE, COPIED, LOADING, SOURCE,
    TOOLS_BOTTOM, TOOL_MARGIN, TOOL_SIDE,
};
use crate::ui_core::navigation::Page;
use crate::ui_core::tokens::fixed;
use crate::ui_core::type_scale::TextRole;
use crate::ui_core::{lucide, title_bar};

pub(super) struct PlaceMap {
    view: MapView,
    /// Where the pointer was while it drags the map.
    held: Option<Point<Pixels>>,
    /// Key of the picture that did not come, and why.
    failed: Option<(String, String)>,
    focus: FocusHandle,
    /// What had the focus before the map took it, once it did.
    before: Option<Option<FocusHandle>>,
}

/// Panel that floats over the map.
fn panel(id: &'static str, radius: f32, pal: &Palette, window: &Window) -> Stateful<Div> {
    let panel = div().id(id).absolute().occlude().rounded(pt(radius)).border(pt(1.0)).border_color(pal.border);
    panel.bg(pal.bg_elevated).shadow(popup_shadow(pal, window))
}

/// Button with only a sign, on a panel.
fn sign_button(
    id: &'static str,
    name: &'static str,
    (glyph, side, radius): (&'static str, f32, f32),
    act: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let pal = palette(cx);
    let button = Press::new(id, name).radius(radius).tooltip(Some(name.into())).on_click(Some(act));
    let button = button.render(window, cx).justify_center().size(pt(side)).text_color(pal.text_primary);
    button.hover(|style| style.bg(pal.bg_hover)).child(icon(glyph, 17.0).top_0())
}

impl Workspace {
    pub(super) fn open_map(&mut self, view: MapView, cx: &mut Context<Self>) {
        let Some(thread) = self.data.selected() else { return };
        let view = view.of_thread(&thread.id);
        self.map = Some(PlaceMap { view, held: None, failed: None, focus: cx.focus_handle(), before: None });
        cx.notify();
    }

    /// The large map, while it is open.
    pub fn map_view(&self) -> Option<&MapView> {
        self.map.as_ref().map(|map| &map.view)
    }

    /// Whether a map stands in place of the open conversation.
    pub(super) fn shows_map(&self) -> bool {
        let map = self.map.as_ref().map(|map| map.view.thread_id());
        map.is_some() && map == self.data.selected().map(|thread| thread.id.as_str())
    }

    /// Close the map and let go of its picture.
    pub(super) fn drop_map(&mut self, cx: &mut Context<Self>) -> Option<PlaceMap> {
        let map = self.map.take()?;
        if let Some(drawn) = map.view.drawn() {
            pictures::drop_picture(drawn.key, cx);
        }
        Some(map)
    }

    /// Whether the open map shows the picture `key` or waits for it.
    pub fn map_uses(&self, key: &str) -> bool {
        self.map.as_ref().is_some_and(|map| map.view.uses(key))
    }

    /// Returns whether a map was on screen.
    pub fn close_map(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_shown = matches!(self.page(), Page::Messages | Page::Cloud);
        if !is_shown {
            return false;
        }
        let Some(map) = self.drop_map(cx) else { return false };
        if let Some(before) = map.before.flatten().filter(|_| map.focus.is_focused(window)) {
            before.focus(window, cx);
        }
        cx.notify();
        true
    }

    pub fn map_failed(&mut self, key: String, error: String, cx: &mut Context<Self>) {
        if let Some(map) = self.map.as_mut().filter(|map| map.view.uses(&key)) {
            map.failed = Some((key, error));
            cx.notify();
        }
    }

    fn change_map(&mut self, change: impl FnOnce(&mut PlaceMap), cx: &mut Context<Self>) {
        if let Some(map) = &mut self.map {
            change(map);
            cx.notify();
        }
    }

    fn on_map_wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let points = match event.delta {
            ScrollDelta::Pixels(moved) => moved.y / pt_px(1.0, window),
            ScrollDelta::Lines(_) => 0.0,
        };
        if points != 0.0 {
            self.change_map(|map| map.view.wheel(points), cx);
        }
    }

    fn on_map_drag(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.map.as_ref().and_then(|map| map.held) else { return };
        if !event.dragging() {
            return self.let_go_of_map(cx);
        }
        let (moved, unit) = (event.position - from, pt_px(1.0, window));
        let place = event.position;
        self.change_map(
            |map| {
                map.view.drag((moved.x / unit, moved.y / unit));
                map.held = Some(place);
            },
            cx,
        );
    }

    fn let_go_of_map(&mut self, cx: &mut Context<Self>) {
        let release = |map: &mut PlaceMap| {
            if map.held.take().is_some() {
                map.view.release();
            }
        };
        self.change_map(release, cx);
    }

    /// The open map, over the rest of a pane `width` wide. That of another conversation closes.
    pub(super) fn map_pane(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let shown = self.data.selected().map(|thread| thread.id.as_str());
        if self.map.as_ref().is_some_and(|map| Some(map.view.thread_id()) != shown) {
            self.drop_map(cx);
        }
        let map = self.map.as_mut()?;
        if map.before.is_none() {
            map.before = Some(window.focused(cx));
            map.focus.focus(window, cx);
        }
        let size = map_size((width, view_size(window).1 - title_bar::HEIGHT));
        let (key, command) = map.view.picture(size);
        let shown = pictures::large_map(key.clone(), command, cx);
        let mut unused = None;
        if let Shown::Ready(_) = shown {
            unused = map.view.came(size);
        }
        let picture = map.view.drawn().and_then(|drawn| {
            let image = pictures::kept(drawn.key, cx)?;
            let (across, down) = drawn.size;
            let picture = img(image).absolute().left(relative(0.5)).top(relative(0.5)).w(pt(across)).h(pt(down));
            let picture = picture.ml(pt(drawn.offset.0 - across * 0.5)).mt(pt(drawn.offset.1 - down * 0.5));
            Some(picture.object_fit(ObjectFit::Fill))
        });
        if let Some(old) = unused {
            pictures::drop_picture(&old, cx);
        }
        let failed = matches!(shown, Shown::Missing).then(|| {
            let why = map.failed.as_ref().filter(|(failed, _)| *failed == key).map(|(_, why)| why.clone());
            why.unwrap_or_else(|| "Không tải được bản đồ".to_owned())
        });
        let (view, focus, is_held) = (map.view.clone(), map.focus.clone(), map.held.is_some());
        let pal = palette(cx);
        let hold = cx.listener(|view, event: &gpui::MouseDownEvent, _, cx| {
            let place = event.position;
            view.change_map(|map| map.held = Some(place), cx);
        });
        let ground = match (picture.is_some(), pal.is_dark) {
            (true, _) => fixed::MAP_PLACEHOLDER,
            (false, true) => fixed::MAP_DARK_BG,
            (false, false) => fixed::MAP_LIGHT_BG,
        };
        let status = Self::map_status(failed, picture.is_some(), key);
        let stage = div()
            .id("map-stage")
            .absolute()
            .inset_0()
            .bg(solid(ground))
            .map(|stage| if is_held { stage.cursor_grabbing() } else { stage.cursor_grab() })
            .on_mouse_down(MouseButton::Left, hold)
            .on_mouse_up(MouseButton::Left, cx.listener(|view, _, _, cx| view.let_go_of_map(cx)))
            .on_scroll(cx.listener(Self::on_map_wheel))
            .when(picture.is_none(), |stage| stage.child(streets(pal.is_dark)))
            .children(picture)
            .child(pin(view.pin()));
        let source = div()
            .absolute()
            .right(pt(6.0))
            .bottom(pt(6.0))
            .px(pt(6.0))
            .py(pt(3.0))
            .rounded(pt(4.0))
            .bg(white().opacity(0.9))
            .role_text(TextRole::Caption)
            .text_color(solid(fixed::MAP_ATTRIBUTION_TEXT))
            .child(SOURCE);
        let card = Self::map_card(&view, (card_width(width), card_bottom(width)), window, cx);
        let pane = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .track_focus(&focus)
            .on_mouse_move(cx.listener(Self::on_map_drag))
            .child(stage)
            .child(source)
            .child(card)
            .children(status);
        Some(Self::map_tools(pane, window, cx))
    }

    /// What the place is, and where to go from here.
    fn map_card(
        view: &MapView,
        (width, bottom): (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let pal = palette(cx);
        let line = |role: TextRole, ink, text: String| div().role_text(role).text_color(ink).line_clamp(3).child(text);
        let words = div()
            .flex()
            .flex_col()
            .gap(pt(3.0))
            .child(line(TextRole::Title, pal.text_primary, view.heading().to_owned()).strong())
            .children(view.address().map(|text| line(TextRole::Label, pal.text_secondary, text.to_owned())))
            .children(view.sent().map(|text| line(TextRole::Caption, pal.text_muted, text)));
        let coords = view.coords();
        let copied = coords.clone();
        let copy = cx.listener(move |_, _, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
            cx.emit(WorkspaceEvent::Told(COPIED.to_owned()));
        });
        let copy = std::rc::Rc::new(copy);
        let copy = sign_button("map-copy", "Sao chép tọa độ", (lucide::COPY, 28.0, 6.0), copy, window, cx);
        let coords = div()
            .flex()
            .items_center()
            .justify_between()
            .h(pt(36.0))
            .pl(pt(10.0))
            .pr(pt(4.0))
            .rounded(pt(8.0))
            .bg(pal.bg_input_track)
            .role_text(TextRole::Label)
            .text_color(pal.text_secondary)
            .child(coords)
            .child(copy);
        let open = |url: String| {
            cx.listener(move |_, _, _, cx| {
                if let Err(why) = open_external_url(&url) {
                    cx.emit(WorkspaceEvent::Warned(why));
                }
            })
        };
        let half = (width - 2.0 * CARD_PADDING - 8.0) * 0.5;
        let way = FormButton::primary("map-way", "Chỉ đường", true).letter(lucide::ROUTE);
        let google = FormButton::plain("map-google", "Google Maps").letter(lucide::EXTERNAL_LINK);
        let buttons = div()
            .flex()
            .gap(pt(8.0))
            .child(way.width(half).height(34.0).on_click(open(view.directions_url())))
            .child(google.width(half).height(34.0).on_click(open(view.google_url())));
        panel("map-card", 14.0, &pal, window)
            .left(pt(CARD_MARGIN))
            .bottom(pt(bottom))
            .w(pt(width))
            .p(pt(CARD_PADDING))
            .flex()
            .flex_col()
            .gap(pt(12.0))
            .child(words)
            .child(coords)
            .child(buttons)
    }

    /// Says that the map is on its way, or why it did not come.
    fn map_status(failed: Option<String>, is_drawn: bool, key: String) -> Option<Div> {
        let again = failed.is_some().then(|| {
            let again = FormButton::plain("map-again", "Thử lại").letter(lucide::REFRESH).width(100.0).height(30.0);
            again.on_click(move |_, _, cx| pictures::ask_again(&key, cx))
        });
        let text = failed.or_else(|| (!is_drawn).then(|| LOADING.to_owned()))?;
        let pill = div().px(pt(12.0)).py(pt(6.0)).rounded(pt(14.0)).bg(shade(200)).text_color(white());
        let pill = pill.role_text(TextRole::Body).child(text);
        let status = div().absolute().top(pt(20.0)).left(pt(80.0)).right(pt(80.0)).flex().flex_col().items_center();
        Some(status.gap(pt(8.0)).child(pill).children(again))
    }

    /// Buttons that move and close the map, on the `pane`.
    fn map_tools(pane: Div, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let tool = TOOL_SIDE - 2.0;
        let act = |change: fn(&mut MapView), cx: &mut Context<Self>| -> ClickHandler {
            std::rc::Rc::new(cx.listener(move |view, _, _, cx| view.change_map(|map| change(&mut map.view), cx)))
        };
        let (closer, out, back) =
            (act(|map| map.zoom_by(1), cx), act(|map| map.zoom_by(-1), cx), act(MapView::recenter, cx));
        let close: ClickHandler = std::rc::Rc::new(cx.listener(|view, _, window, cx| {
            view.close_map(window, cx);
        }));
        let zoom = panel("map-zoom", 10.0, &pal, window)
            .right(pt(TOOL_MARGIN))
            .bottom(pt(TOOLS_BOTTOM + TOOL_SIDE + 8.0))
            .w(pt(TOOL_SIDE))
            .flex()
            .flex_col()
            .child(sign_button("map-closer", "Phóng to", (lucide::PLUS, tool, 9.0), closer, window, cx))
            .child(div().h(pt(1.0)).mx(pt(8.0)).bg(pal.border))
            .child(sign_button("map-out", "Thu nhỏ", (lucide::MINUS, tool, 9.0), out, window, cx));
        let back = sign_button("map-back", "Về ghim", (lucide::CROSSHAIR, tool, 9.0), back, window, cx);
        let back =
            panel("map-back-panel", 10.0, &pal, window).right(pt(TOOL_MARGIN)).bottom(pt(TOOLS_BOTTOM)).child(back);
        let close = sign_button("map-close", "Đóng bản đồ", (lucide::X, CLOSE_SIDE - 2.0, 17.0), close, window, cx);
        let close =
            panel("map-close-panel", 18.0, &pal, window).right(pt(TOOL_MARGIN)).top(pt(TOOL_MARGIN)).child(close);
        pane.child(zoom).child(back).child(close)
    }
}
