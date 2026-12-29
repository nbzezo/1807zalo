//! Shows a photo large, and steps through the other photos of its conversation.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, AnyElement, App, ClickEvent, ClipboardItem, Context, Div, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseMoveEvent, ObjectFit, ParentElement, Pixels,
    Point, Render, ScrollDelta, ScrollEvent, Stateful, StatefulInteractiveElement, Styled, StyledImage, Window,
};

use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::desktop::open_external_url;
use crate::app_core::hd_cache_key;
use crate::app_core::model::print_work::PrintAsk;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::{is_drag, ClickHandler, Press};
use crate::gpui_ui::files::FileAsk;
use crate::gpui_ui::pictures::{self, pixels, Shown};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, see_through, shade, view_edges, view_size, white};
use crate::text_norm::truncate_chars;
use crate::ui_core::photo_viewer::{
    clean_name, details, fitted_size, is_picture, strip, GalleryPhoto, Placing, STRIP_CELL, STRIP_GAP, STRIP_HEIGHT,
    TOOLBAR_HEIGHT,
};
use crate::ui_core::tokens::fixed;
use crate::ui_core::type_scale::TextRole;
use crate::ui_core::{lucide, title_bar};

/// Letters shown of the name of the photo.
const NAME_CHARS: usize = 44;
const BUTTON: f32 = 28.0;
/// Each smaller copy of a photo is this much larger than the one before, so that zooming and a
/// window that changes its size need few of them.
const COPY_STEP: f32 = std::f32::consts::SQRT_2;
/// Width of a button with only a sign.
const SQUARE: f32 = 32.0;
const FAILED: &str = "Không thể tải hình ảnh (ảnh lỗi hoặc đã hết hạn)";
const LINK_COPIED: &str = "Đã sao chép đường dẫn ảnh vào bộ nhớ tạm";

pub struct ViewerClosed;

pub struct PhotoViewer {
    photos: Rc<[GalleryPhoto]>,
    at: usize,
    placing: Placing,
    /// Where the pointer was while it drags the photo.
    held: Option<Point<Pixels>>,
    workspace: Entity<Workspace>,
    focus: FocusHandle,
}

impl EventEmitter<ViewerClosed> for PhotoViewer {}

/// The full photo, when its address is one of a picture.
fn full_key(photo: &GalleryPhoto) -> Option<String> {
    is_picture(&photo.full_url).then(|| hd_cache_key(&photo.full_url))
}

/// Something round over the photo that answers a click.
fn round_button(
    id: &'static str,
    name: &'static str,
    glyph: &'static str,
    (radius, size, rest): (f32, f32, u8),
    act: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let button = Press::new(id, name).radius(radius).tooltip(Some(name.into())).on_click(Some(act));
    let button = button.render(window, cx).absolute().justify_center().size(pt(2.0 * radius)).bg(shade(rest));
    let button = button.hover(|style| style.bg(shade(200))).text_color(white());
    button.block_mouse_except_scroll().child(icon(glyph, size))
}

impl PhotoViewer {
    /// Takes the focus. `at` is the place of the photo to start with.
    pub fn new(
        photos: Rc<[GalleryPhoto]>,
        at: usize,
        workspace: Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self { photos, at, placing: Placing::default(), held: None, workspace, focus }
    }

    /// The photo on the stage.
    pub fn photo(&self) -> Option<&GalleryPhoto> {
        self.photos.get(self.at)
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    pub fn placing(&self) -> Placing {
        self.placing
    }

    /// How many photos there are, and which one is shown.
    pub fn place(&self) -> (usize, usize) {
        (self.photos.len(), self.at)
    }

    /// Give back the memory of the full photo.
    pub fn finish(&self, cx: &mut App) {
        if let Some(photo) = self.photo().filter(|photo| photo.is_loaded_only()) {
            self.workspace.update(cx, |page, cx| page.note_picture_closed(&photo.tex_key, cx));
        }
        if let Some(key) = self.photo().and_then(full_key) {
            pictures::drop_picture(&key, cx);
        }
    }

    fn go_to(&mut self, at: usize, cx: &mut Context<Self>) {
        if at < self.photos.len() && at != self.at {
            self.finish(cx);
            self.at = at;
            self.placing = Placing::default();
            self.held = None;
            cx.notify();
        }
    }

    fn tell(&self, event: WorkspaceEvent, cx: &mut Context<Self>) {
        self.workspace.update(cx, |_, cx| cx.emit(event));
    }

    /// Print the photo, when it has an address.
    fn print(&self, cx: &mut Context<Self>) {
        let Some(photo) = self.photo().filter(|photo| !photo.full_url.is_empty()) else { return };
        let fallback_url = Some(photo.thumb_url.clone()).filter(|url| !url.is_empty());
        let ask = PrintAsk { url: photo.full_url.clone(), fallback_url, title: photo.title.clone() };
        self.tell(WorkspaceEvent::Print(ask), cx);
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        let prints = held.control || held.platform;
        let step = match event.keystroke.key.as_str() {
            "left" => -1,
            "right" => 1,
            _ => 0,
        };
        if step != 0 && self.workspace.update(cx, |page, cx| page.step_note_image(step, cx)) {
            return cx.stop_propagation();
        }
        match event.keystroke.key.as_str() {
            "left" if self.at > 0 => self.go_to(self.at - 1, cx),
            "right" => self.go_to(self.at + 1, cx),
            "p" if prints => self.print(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Width and height of the stage in points.
    fn stage(window: &Window) -> (f32, f32) {
        let (width, height) = view_size(window);
        (width, (height - title_bar::HEIGHT - TOOLBAR_HEIGHT).max(0.0))
    }

    /// `place` in points from the middle of the stage; `None` outside it.
    fn from_middle(place: Point<Pixels>, window: &Window) -> Option<(f32, f32)> {
        let (left, top, ..) = view_edges(window);
        let (stage, unit) = (Self::stage(window), pt_px(1.0, window));
        let across = place.x / unit - left;
        let down = place.y / unit - top - title_bar::HEIGHT - TOOLBAR_HEIGHT;
        let inside = (0.0..=stage.0).contains(&across) && (0.0..=stage.1).contains(&down);
        inside.then_some((across - stage.0 * 0.5, down - stage.1 * 0.5))
    }

    /// The best copy of the photo that is there, made smaller in a few steps, and its size.
    fn picture(&self, window: &mut Window, cx: &mut App) -> (Shown, Option<[usize; 2]>) {
        let Some(photo) = self.photo() else { return (Shown::Missing, None) };
        let full = full_key(photo);
        if let Some(key) = &full {
            if let Shown::Ready(large) = pictures::picture(key.clone(), &photo.full_url, cx) {
                let size = pixels(&large);
                let base = fitted_size(Some(size), Self::stage(window));
                let shown = base.0.max(base.1) * self.placing.zoom.max(1.0);
                let side = COPY_STEP.powf(shown.max(1.0).log(COPY_STEP).ceil());
                return (pictures::fitted(key.clone(), &photo.full_url, side, window, cx), Some(size));
            }
        }
        let small = if photo.is_loaded_only() {
            pictures::kept(&photo.tex_key, cx).map_or(Shown::Missing, Shown::Ready)
        } else if photo.thumb_url.is_empty() {
            Shown::Missing
        } else {
            pictures::picture(photo.tex_key.clone(), &photo.thumb_url, cx)
        };
        if let Shown::Ready(image) = small {
            let size = pixels(&image);
            return (Shown::Ready(image), Some(size));
        }
        let lost = |key: &str| pictures::gave_up(key, cx);
        let none_left = (photo.thumb_url.is_empty() || lost(&photo.tex_key)) && full.is_none_or(|key| lost(&key));
        (if none_left { Shown::Missing } else { Shown::Waiting }, None)
    }

    fn ask_again(&self, cx: &mut App) {
        if let Some(photo) = self.photo() {
            pictures::ask_again(&photo.tex_key, cx);
            if let Some(key) = full_key(photo) {
                pictures::ask_again(&key, cx);
            }
        }
    }

    fn on_stage_click(
        &mut self,
        event: &ClickEvent,
        size: (f32, f32),
        there: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let ClickEvent::Mouse(mouse) = event else { return };
        if is_drag(mouse.up.position - mouse.down.position, window) {
            return;
        }
        if there && event.click_count() == 2 {
            self.placing.toggle();
            return cx.notify();
        }
        let Some(at) = Self::from_middle(mouse.up.position, window) else { return };
        let off = ((at.0 - self.placing.pan.0).abs(), (at.1 - self.placing.pan.1).abs());
        if off.0 > size.0 * 0.5 || off.1 > size.1 * 0.5 {
            cx.emit(ViewerClosed);
        }
    }

    fn act(cx: &Context<Self>, act: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> ClickHandler {
        Rc::new(cx.listener(move |view, _, _, cx| act(view, cx)))
    }

    /// Zoom. Only a wheel with Ctrl held still comes in lines here, and that does nothing.
    fn on_wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let points = match event.delta {
            ScrollDelta::Pixels(moved) => moved.y / pt_px(1.0, window),
            ScrollDelta::Lines(_) => 0.0,
        };
        if points != 0.0 {
            self.placing.wheel(points, Self::from_middle(event.position, window));
            cx.notify();
        }
    }

    fn on_drag(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.held else { return };
        if !event.dragging() {
            self.held = None;
            return cx.notify();
        }
        let moved = event.position - from;
        let unit = pt_px(1.0, window);
        self.placing.pan.0 += moved.x / unit;
        self.placing.pan.1 += moved.y / unit;
        self.held = Some(event.position);
        cx.notify();
    }

    fn toolbar(&self, size: Option<[usize; 2]>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let photo = self.photo().cloned();
        let (title, about, url) = photo.map_or_else(Default::default, |photo| {
            let name = truncate_chars(clean_name(&photo.title), NAME_CHARS).to_string();
            let about = details(&photo.sender, &photo.time, size);
            (name, about, Some((photo.full_url, photo.title)).filter(|(url, _)| !url.is_empty()))
        });
        let badge = div().flex().flex_none().items_center().justify_center().size(pt(BUTTON)).rounded(pt(6.0));
        let badge = badge.bg(pal.bg_elevated).text_color(pal.primary_hover).child(icon(lucide::IMAGE, 15.0));
        let name = div().truncate().role_text(TextRole::Body).text_color(pal.text_primary).child(title);
        let about = div().truncate().role_text(TextRole::Caption).text_color(pal.text_muted).child(about);
        let words = div().flex().flex_col().flex_1().min_w_0().gap(pt(1.0)).mb(pt(6.0)).child(name).child(about);
        let raised = |el: Stateful<Div>, width: f32| {
            let el = el.justify_center().w(pt(width)).h(pt(BUTTON)).bg(pal.bg_elevated);
            el.border(pt(1.0)).border_color(pal.border).text_color(pal.text_secondary)
        };
        let press = |id: &'static str, hint: &'static str, act: ClickHandler| {
            Press::new(id, hint).tooltip(Some(hint.into())).on_click(Some(act))
        };
        let lights = |el: Stateful<Div>| el.hover(|style| style.border_color(pal.primary).bg(pal.bg_hover));
        let smaller = Self::act(cx, |view, cx| view.replace(Placing::smaller, cx));
        let smaller = press("photo-smaller", "Thu nhỏ (-25%)", smaller).render(window, cx);
        let smaller = lights(raised(smaller, SQUARE)).child(icon(lucide::MINUS, 12.5));
        let larger = Self::act(cx, |view, cx| view.replace(Placing::larger, cx));
        let larger = press("photo-larger", "Phóng to (+25%)", larger).render(window, cx);
        let larger = lights(raised(larger, SQUARE)).child(icon(lucide::PLUS, 12.5));
        let whole = Self::act(cx, |view, cx| view.replace(|placing| *placing = Placing::default(), cx));
        let whole = press("photo-whole", "Đặt lại 100% (hoặc nhấp đúp vào ảnh)", whole).render(window, cx);
        let whole = raised(whole, 52.0).bg(pal.bg_input).text_color(pal.primary_hover).role_text(TextRole::Label);
        let whole =
            whole.hover(|style| style.border_color(pal.primary)).child(format!("{:.0}%", self.placing.zoom * 100.0));
        let close = Self::act(cx, |_, cx| cx.emit(ViewerClosed));
        let close = press("photo-close", "Đóng xem ảnh (Esc)", close).render(window, cx);
        let close = raised(close, 30.0).hover(|style| style.bg(pal.danger).text_color(white()));
        let close = close.child(icon(lucide::X, 14.5));
        let about_photo = url.map(|(url, title)| Self::photo_buttons(url, title, cx)).unwrap_or_default();
        let buttons = div().flex().flex_none().items_center().gap(pt(6.0));
        let buttons = buttons.child(smaller).child(whole).child(larger).children(about_photo).child(close);
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(pt(TOOLBAR_HEIGHT))
            .px(pt(16.0))
            .gap(pt(12.0))
            .bg(pal.bg_sidebar)
            .border(pt(1.0))
            .border_color(pal.border)
            .child(badge)
            .child(words)
            .child(buttons)
    }

    fn replace(&mut self, change: impl FnOnce(&mut Placing), cx: &mut Context<Self>) {
        change(&mut self.placing);
        cx.notify();
    }

    /// Buttons for the photo at `url`: its address, the original, saving, copying and printing.
    fn photo_buttons(url: String, title: String, cx: &Context<Self>) -> Vec<FormButton> {
        let pal = palette(cx);
        let button = |id: &'static str, glyph: &'static str, text: &'static str| {
            FormButton::raised(id, text).letter(glyph).role(TextRole::Label).height(BUTTON).radius(6.0)
        };
        let link = url.clone();
        let copy_link = cx.listener(move |view, _, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
            view.tell(WorkspaceEvent::Told(LINK_COPIED.to_owned()), cx);
        });
        let original = url.clone();
        let open = cx.listener(move |view, _, _, cx| {
            if let Err(why) = open_external_url(&original) {
                view.tell(WorkspaceEvent::Warned(format!("⚠️ {why}")), cx);
            }
        });
        let file = url.clone();
        let save = cx.listener(move |view, _, _, cx| {
            let ask = FileAsk::Save { url: file.clone(), file_name: title.clone() };
            view.workspace.update(cx, |page, cx| page.file_asked(ask, cx));
        });
        let picture = url.clone();
        let copy = cx.listener(move |view, _, _, cx| {
            view.workspace.update(cx, |page, cx| page.copy_picture(picture.clone(), None, cx));
        });
        let print = cx.listener(|view, _, _, cx| view.print(cx));
        vec![
            button("photo-link", lucide::COPY, "Sao chép").ink(pal.text_secondary).on_click(copy_link),
            button("photo-original", lucide::EXTERNAL_LINK, "Mở gốc").tooltip(url).on_click(open),
            button("photo-save", lucide::DOWNLOAD, "Tải về").tooltip("Tải ảnh về máy").on_click(save),
            button("photo-copy", lucide::COPY, "Sao chép").tooltip("Sao chép ảnh vào bộ nhớ tạm").on_click(copy),
            button("photo-print", lucide::PRINTER, "In")
                .width(56.0)
                .tooltip("In ảnh trực tiếp (Ctrl+P)")
                .on_click(print),
        ]
    }

    /// What stands in the place of a photo that is not there.
    fn no_photo(&self, waits: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let words = |text: &'static str| div().role_text(TextRole::Body).text_color(pal.text_primary).child(text);
        let frame = div().flex().size_full().items_center().justify_center().rounded(pt(8.0)).bg(pal.bg_elevated);
        let frame = frame.border(pt(1.0)).border_color(pal.border);
        if waits {
            return frame.child(words("Đang tải hình ảnh…"));
        }
        const AGAIN: &str = "Thử tải lại";
        let again = Self::act(cx, |view, cx| view.ask_again(cx));
        let again = Press::new("photo-again", AGAIN).on_click(Some(again)).render(window, cx);
        let again = again.justify_center().w(pt(124.0)).h(pt(30.0)).bg(pal.primary).text_color(pal.primary_fg);
        let again = again.role_text(TextRole::Label).hover(|style| style.bg(pal.primary_hover));
        let again = again.block_mouse_except_scroll().child(format!("↻ {AGAIN}"));
        let line = div().flex().items_center().justify_center().h(pt(30.0)).whitespace_nowrap().child(words(FAILED));
        frame.child(div().flex().flex_col().items_center().gap(pt(4.0)).mt(pt(6.0)).child(line).child(again))
    }

    /// Small photos around the one on the stage.
    fn strip(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let cells = strip(self.at, self.photos.len()).filter_map(|at| Some((at, self.photos.get(at)?)));
        let cells = cells.map(|(at, photo)| {
            let shown = (!photo.thumb_url.is_empty())
                .then(|| pictures::filling(photo.tex_key.clone(), &photo.thumb_url, STRIP_CELL, window, cx));
            let act = Self::act(cx, move |view, cx| view.go_to(at, cx));
            let name = format!("Ảnh {}", at + 1);
            let cell = Press::new(("photo-cell", at), name).radius(4.0).on_click(Some(act)).render(window, cx);
            let cell = cell.size(pt(STRIP_CELL)).group("photo-cell");
            let cell = match shown {
                Some(Shown::Ready(image)) => cell.child(img(image).size_full().object_fit(ObjectFit::Cover)),
                _ => cell.bg(pal.bg_elevated),
            };
            let edge = div().absolute().inset_0().rounded(pt(4.0));
            let edge = if at == self.at {
                edge.border(pt(2.5)).border_color(pal.primary)
            } else {
                let edge = edge.border(pt(1.0)).border_color(white().opacity(40.0 / 255.0)).bg(shade(70));
                edge.group_hover("photo-cell", |style| style.border(pt(1.5)).border_color(white()))
            };
            cell.child(edge).into_any_element()
        });
        let cells: Vec<AnyElement> = cells.collect();
        let across = cells.len() as f32 * (STRIP_CELL + STRIP_GAP) - STRIP_GAP + 16.0;
        div()
            .absolute()
            .left(pt((width - across) * 0.5))
            .bottom(pt((STRIP_HEIGHT - STRIP_CELL - 12.0) * 0.5))
            .flex()
            .items_center()
            .w(pt(across))
            .h(pt(STRIP_CELL + 12.0))
            .px(pt(8.0))
            .gap(pt(STRIP_GAP))
            .rounded(pt(10.0))
            .bg(shade(140))
            .block_mouse_except_scroll()
            .children(cells)
    }

    /// Ways to the other photos, drawn over the stage.
    fn steps(&self, stage: (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let count = self.photos.len();
        if count < 2 {
            return Vec::new();
        }
        let pill = div().absolute().flex().items_center().justify_center().w(pt(72.0)).h(pt(26.0)).rounded(pt(13.0));
        let pill = pill.left(pt(stage.0 * 0.5 - 36.0)).top(pt(13.0)).bg(shade(150)).text_color(white());
        let pill = pill.role_text(TextRole::Label).child(format!("{} / {count}", self.at + 1));
        let top = pt((stage.1 - STRIP_HEIGHT) * 0.5 - 23.0);
        let look = (23.0, 22.0, 120);
        let before = self.at.checked_sub(1).map(|at| {
            let act = Self::act(cx, move |view, cx| view.go_to(at, cx));
            let button = round_button("photo-before", "Ảnh trước (←)", lucide::CHEVRON_LEFT, look, act, window, cx);
            button.left(pt(17.0)).top(top).into_any_element()
        });
        let after = Some(self.at + 1).filter(|at| *at < count).map(|at| {
            let act = Self::act(cx, move |view, cx| view.go_to(at, cx));
            let button = round_button("photo-after", "Ảnh sau (→)", lucide::CHEVRON_RIGHT, look, act, window, cx);
            button.right(pt(17.0)).top(top).into_any_element()
        });
        let strip = self.strip(stage.0, window, cx).into_any_element();
        [Some(pill.into_any_element()), before, after, Some(strip)].into_iter().flatten().collect()
    }
}

impl Render for PhotoViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let stage = Self::stage(window);
        let (shown, pixels) = self.picture(window, cx);
        let base = fitted_size(pixels, stage);
        let reach = self.placing.reach(base, stage);
        self.placing.hold(reach);
        let size = self.placing.size(base);
        let there = matches!(shown, Shown::Ready(_));
        let photo = match shown {
            Shown::Ready(image) => {
                let edge = div().absolute().inset_0().border(pt(1.0)).border_color(pal.border);
                let photo = div().size_full().child(img(image).size_full().object_fit(ObjectFit::Fill)).child(edge);
                photo.into_any_element()
            }
            Shown::Waiting => self.no_photo(true, window, cx).into_any_element(),
            Shown::Missing => self.no_photo(false, window, cx).into_any_element(),
        };
        let movable = there && (reach.0 > 1.0 || reach.1 > 1.0);
        let photo = div()
            .id("photo")
            .absolute()
            .left(pt((stage.0 - size.0) * 0.5 + self.placing.pan.0))
            .top(pt((stage.1 - size.1) * 0.5 + self.placing.pan.1))
            .w(pt(size.0))
            .h(pt(size.1))
            .when(movable, |el| if self.held.is_some() { el.cursor_grabbing() } else { el.cursor_grab() })
            .child(photo);
        let close = Self::act(cx, |_, cx| cx.emit(ViewerClosed));
        let close = round_button("photo-leave", "Đóng (Esc)", lucide::X, (18.0, 16.0, 130), close, window, cx);
        let steps = self.steps(stage, window, cx);
        let ground = if pal.is_dark { fixed::MEDIA_BACKDROP_DARK } else { fixed::MEDIA_BACKDROP_LIGHT };
        let hold = cx.listener(move |view, event: &gpui::MouseDownEvent, _, cx| {
            view.held = there.then_some(event.position);
            cx.notify();
        });
        let release = cx.listener(|view, _: &gpui::MouseUpEvent, _, cx| {
            view.held = None;
            cx.notify();
        });
        let click = cx.listener(move |view, event, window, cx| view.on_stage_click(event, size, there, window, cx));
        let canvas = div()
            .id("photo-stage")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(see_through(ground))
            .on_mouse_down(MouseButton::Left, hold)
            .on_mouse_up(MouseButton::Left, release)
            .on_click(click)
            .child(photo)
            .children(steps)
            .child(close.right(pt(12.0)).top(pt(12.0)));
        let toolbar = self.toolbar(pixels, window, cx);
        div()
            .id("photo-viewer")
            .role(gpui::accesskit::Role::Dialog)
            .aria_label("Xem ảnh")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .top(pt(title_bar::HEIGHT))
            .flex()
            .flex_col()
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_scroll(cx.listener(Self::on_wheel))
            .on_mouse_move(cx.listener(Self::on_drag))
            .child(toolbar)
            .child(canvas)
    }
}
