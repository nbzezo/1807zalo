//! The window of a call: the devices at the top, the people in the middle, the controls below.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, img, AnyElement, App, AppContext, Context, Div, Entity, FocusHandle, Focusable, Hsla,
    InteractiveElement, IntoElement, KeyDownEvent, ObjectFit, ParentElement, Render, RenderImage, RenderOnce,
    SharedString, Stateful, StatefulInteractiveElement, Styled, StyledImage, Subscription, Task, WeakEntity, Window,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::Selectable;

use super::calls::Calls;
use crate::app_core::model::calls::{
    beat, camera_name, microphone_name, video_key, ActiveCall, Person, LOCAL_VIDEO, REMOTE_VIDEO,
};
use crate::gpui_ui::components::avatar::{dot_at, photo};
use crate::gpui_ui::components::popup::{menu_has_focus, popover};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::fonts::line_ratio;
use crate::gpui_ui::pictures;
use crate::gpui_ui::text::{icon, text_width, written, TextRoleExt};
use crate::gpui_ui::theme::{
    palette, pt, pt_px, see_through, shade, soft_stroke, soft_tint, solid, view_edges, view_size, white, Palette,
};
use crate::media;
use crate::text_norm::truncate_chars;
use crate::ui_core::call_layout::{self, Tile};
use crate::ui_core::lucide;
use crate::ui_core::tokens::{fixed, DARK};
use crate::ui_core::type_scale::{size, TextRole};

/// How often the window is drawn: its clock, the level of the microphone and the ring that beats
/// move all the time.
const FRAME: Duration = Duration::from_millis(66);
/// Room beside the people and the controls.
pub(super) const SIDE: f32 = 20.0;
/// Height of the bar at the top.
const TOP: f32 = 60.0;
const NO_CAMERA: &str = "⚠️ Không phát hiện camera (bấm Quét lại)";
const LOOKING: &str = "⏳ Đang quét thiết bị…";
const PIN_HINT: &str = "Bấm để ghim người này lên khung chính (Speaker View)";

pub struct CallWindow {
    pub(super) calls: WeakEntity<Calls>,
    focus: FocusHandle,
    pub(super) search: Entity<InputState>,
    title: String,
    /// Size of the middle, as it was drawn last.
    stage: Rc<Cell<(f32, f32)>>,
    _clock: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl CallWindow {
    pub fn new(calls: WeakEntity<Calls>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Tìm tên thành viên…"));
        let typed = cx.subscribe(&search, |view, search, event, cx| {
            if matches!(event, InputEvent::Change) {
                let query = search.read(cx).value().to_string();
                view.on_calls(cx, |calls, cx| calls.change(cx, |call| call.invite_search_query = query));
            }
        });
        let mut subscriptions = vec![typed];
        subscriptions.extend(calls.upgrade().map(|calls| cx.observe(&calls, |_, _, cx| cx.notify())));
        let closed = calls.clone();
        window.on_window_should_close(cx, move |_, cx| {
            let Some(calls) = closed.upgrade() else { return true };
            cx.spawn(async move |cx| calls.update(cx, |calls, cx| calls.hang_up(cx))).detach();
            false
        });
        let clock = cx.spawn(async move |view, cx| loop {
            cx.background_executor().timer(FRAME).await;
            if view.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        });
        let (title, stage) = (String::new(), Rc::default());
        Self { calls, focus, search, title, stage, _clock: clock, _subscriptions: subscriptions }
    }

    fn on_calls(&self, cx: &mut App, act: impl FnOnce(&mut Calls, &mut Context<Calls>)) {
        let _ = self.calls.update(cx, act);
    }

    pub(super) fn click(&self, act: impl Fn(&mut Calls, &mut Context<Calls>) + 'static) -> ClickHandler {
        let calls = self.calls.clone();
        Rc::new(move |_, _, cx| {
            let _ = calls.update(cx, |calls, cx| act(calls, cx));
        })
    }

    /// Keys of the call. Enter on a button presses that button instead.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.modifiers.modified() || menu_has_focus(window) || self.search.focus_handle(cx).is_focused(window) {
            return;
        }
        let Some(calls) = self.calls.upgrade() else { return };
        let Some((live, rings)) = calls.read(cx).active().map(|call| (call.is_live(), call.is_incoming_ringing)) else {
            return;
        };
        let nothing_chosen = self.focus.is_focused(window);
        calls.update(cx, |calls, cx| match keys.key.as_str() {
            "escape" if !live => calls.hang_up(cx),
            "escape" if rings => calls.decline(cx),
            "enter" if live && rings && nothing_chosen => calls.accept(true, cx),
            "m" => calls.toggle_microphone(cx),
            "v" => calls.toggle_camera(cx),
            _ => {}
        });
    }

    /// Kind of the call, microphone, camera, and the button that looks for devices again.
    fn top_bar(
        &self,
        call: &ActiveCall,
        width: f32,
        pal: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let (accent, ink) =
            if call.is_live() { (pal.accent_online, pal.accent_online) } else { (pal.danger, pal.danger_text) };
        let (glyph, kind) = match (call.is_group, call.is_video) {
            (true, _) => (lucide::VIDEO, "Video Call"),
            (false, true) => (lucide::VIDEO, "Zalo Video · ZRTP"),
            (false, false) => (lucide::SHIELD_CHECK, "Zalo Voice · ZRTP"),
        };
        let caption = size(TextRole::Caption);
        let badge_w = (text_width(kind, caption, window) + caption + 4.0 + 22.0).clamp(104.0, 168.0);
        let (bar_w, list_w) = call_layout::top_bar(width, badge_w);
        let badge = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(pt(4.0))
            .w(pt(badge_w))
            .h(pt(28.0))
            .rounded(pt(8.0))
            .bg(soft_tint(pal, accent))
            .border(pt(1.0))
            .border_color(soft_stroke(pal, accent))
            .role_text(TextRole::Caption)
            .text_color(ink)
            .whitespace_nowrap()
            .child(icon(glyph, caption))
            .child(kind);
        let again = Press::new("call-devices", "Quét lại danh sách Mic & Camera")
            .radius(8.0)
            .tooltip(Some("Quét lại danh sách Mic & Camera".into()))
            .on_click(Some(Rc::new(cx.listener(|_, _, _, cx| {
                let _ = media::list_media_devices_nonblocking(true);
                cx.notify();
            }))))
            .render(window, cx)
            .justify_center()
            .size(pt(28.0))
            .bg(pal.bg_input)
            .border(pt(1.0))
            .border_color(pal.border)
            .text_color(pal.text_secondary)
            .hover(|style| style.bg(pal.bg_hover).border_color(pal.primary).text_color(pal.text_primary))
            .child(icon(lucide::REFRESH, 13.5));
        let bar = div()
            .flex()
            .items_center()
            .w(pt(bar_w))
            .h(pt(40.0))
            .px(pt(9.0))
            .gap(pt(8.0))
            .rounded(pt(12.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .child(badge)
            .child(self.devices(Device::Microphone, list_w, cx))
            .child(self.devices(Device::Camera, list_w, cx))
            .child(again);
        div().flex().flex_none().justify_center().h(pt(TOP)).pt(pt(12.0)).child(bar)
    }

    fn devices(&self, device: Device, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let calls = self.calls.clone();
        let (names, looking) = device.found();
        let chosen = self.chosen(device, cx);
        let shown = device.shown(&chosen, &names, looking).to_owned();
        let trigger = DeviceButton { device, shown: shown.into(), width, open: false };
        popover(device.id(), trigger, width.max(260.0), move |close, window, cx| {
            let (names, looking) = device.found();
            let chosen = calls.upgrade().map(|calls| device.chosen(&calls, cx)).unwrap_or_default();
            let system = std::iter::once((String::new(), device.automatic().to_owned()));
            let rows = system.chain(names.iter().map(|name| (name.clone(), name.clone())));
            let mut rows: Vec<AnyElement> = rows
                .enumerate()
                .map(|(place, (name, text))| {
                    let is_chosen = name == chosen;
                    let (calls, close) = (calls.clone(), close.clone());
                    let pick: ClickHandler = Rc::new(move |_, window, cx| {
                        let _ = calls.update(cx, |calls, cx| device.choose(&name, calls, cx));
                        close(window, cx);
                    });
                    device_row((device.id(), place), text, is_chosen, pick, window, cx).into_any_element()
                })
                .collect();
            if names.is_empty() && device == Device::Camera {
                let text = div().mt(pt(6.0)).role_text(TextRole::Caption).text_color(palette(cx).text_muted);
                rows.push(text.child(written(if looking { LOOKING } else { NO_CAMERA })).into_any_element());
            }
            rows
        })
    }

    fn chosen(&self, device: Device, cx: &App) -> String {
        self.calls.upgrade().map(|calls| device.chosen(&calls, cx)).unwrap_or_default()
    }

    /// Whether a place in the window is below the middle part.
    pub(super) fn is_on_controls(&self, at: gpui::Point<gpui::Pixels>, window: &Window) -> bool {
        let (_, top, _, _) = view_edges(window);
        at.y / pt_px(1.0, window) - top > TOP + 8.0 + self.stage.get().1
    }

    /// Keep the size of the middle for the next time it is drawn.
    fn measure(&self) -> impl IntoElement {
        let known = self.stage.clone();
        let measure = move |bounds: gpui::Bounds<gpui::Pixels>, window: &mut Window, _: &mut App| {
            let unit = pt_px(1.0, window);
            let now = (bounds.size.width / unit, bounds.size.height / unit);
            if known.replace(now) != now {
                window.on_next_frame(|window, _| window.refresh());
            }
        };
        canvas(measure, |_, (), _, _| ()).absolute().size_full()
    }

    /// The other person alone: a call without pictures, or the reason why there is none.
    fn alone(&self, call: &ActiveCall, picture: Option<&str>, beats: f32, pal: &Palette, cx: &mut App) -> Div {
        let (_, height) = self.stage.get();
        let ring = match (call.is_live(), call.is_incoming_ringing) {
            (false, _) => pal.danger,
            (true, true) => pal.accent_online,
            (true, false) => pal.primary_hover,
        };
        let look = Face { radius: 38.0, glow: 44.0 + beats * 5.0, ring: 42.0, width: 1.8 };
        let face = look.draw(photo(&call.partner_name, call.is_group, picture, 76.0, cx), (ring, 0.10), (ring, 0.75));
        let name = div().pt(pt(18.0)).role_text(TextRole::Heading).text_color(pal.text_primary);
        div()
            .flex()
            .flex_col()
            .items_center()
            .size_full()
            .pt(pt(((height - 170.0) * 0.45).max(16.0)))
            .child(div().relative().flex_none().size(pt(96.0)).child(face.left(pt(48.0)).top(pt(48.0))))
            .child(name.child(written(call.partner_name.clone())))
            .when(call.is_live(), |el| {
                let kind = div().pt(pt(10.0)).role_text(TextRole::Label);
                el.child(kind.text_color(subtitle_ink(call, pal)).child(call.subtitle()))
            })
    }

    /// The other person with their picture or in the middle, and the user in the corner.
    fn two(
        &self,
        call: &ActiveCall,
        picture: Option<&str>,
        beats: f32,
        pal: &Palette,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let (width, height) = self.stage.get();
        let mut parts = Vec::new();
        if let Some(video) = pictures::kept(REMOTE_VIDEO, cx) {
            let (w, h) = call_layout::fitted((width - 20.0, height - 20.0), aspect_of(&video));
            let frame = div()
                .absolute()
                .left(pt((width - w) * 0.5 - 2.0))
                .top(pt((height - h) * 0.5 - 2.0))
                .w(pt(w + 4.0))
                .h(pt(h + 4.0))
                .rounded(pt(12.0))
                .bg(solid(fixed::MEDIA_TILE_EDGE))
                .p(pt(2.0))
                .child(img(video).size_full());
            let line = div().absolute().inset_0().m(pt(1.0)).rounded(pt(12.0));
            let line = line.border(pt(1.2)).border_color(see_through(fixed::MEDIA_TILE_STROKE));
            parts.push(frame.child(line).into_any_element());
        } else {
            let middle = (width * 0.5, height * 0.5 - 16.0);
            let look = Face { radius: 40.0, glow: 46.0 + beats * 6.0, ring: 43.0, width: 1.8 };
            let face = photo(&call.partner_name, call.is_group, picture, 80.0, cx);
            let face = look.draw(face, (pal.primary, 0.12), (pal.primary_hover, 0.8));
            let name = line_at(middle.1 + 56.0, TextRole::Heading, pal.text_primary, call.partner_name.clone());
            let kind = line_at(middle.1 + 79.0, TextRole::Label, subtitle_ink(call, pal), call.subtitle().to_owned());
            parts.push(face.left(pt(middle.0)).top(pt(middle.1)).into_any_element());
            parts.push(name.into_any_element());
            parts.push(kind.into_any_element());
        }
        parts.push(self.own_picture(call, pal, cx).into_any_element());
        parts
    }

    fn own_picture(&self, call: &ActiveCall, pal: &Palette, cx: &mut App) -> Div {
        let video = if call.cam_enabled { pictures::kept(LOCAL_VIDEO, cx) } else { None };
        let (glyph, text, ink) = match (&video, call.cam_enabled) {
            (Some(_), _) => (lucide::VIDEO, "Camera đang bật", DARK.accent_online),
            (None, true) => (lucide::VIDEO, "Đang mở camera…", DARK.warning),
            (None, false) => (lucide::VIDEO_OFF, "Camera đã tắt", DARK.text_muted),
        };
        let picture = match video {
            Some(video) => img(video).size_full().rounded(pt(11.0)).object_fit(ObjectFit::Cover).into_any_element(),
            None => {
                let (name, avatar) = self.calls.upgrade().map(|calls| calls.read(cx).me(cx)).unwrap_or_default();
                let name = if name.is_empty() { "Tôi".to_owned() } else { name };
                let face = photo(&name, false, avatar.as_deref(), 48.0, cx);
                div().flex().justify_center().pt(pt(30.0)).child(face).into_any_element()
            }
        };
        let badge = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(pt(4.0))
            .w(pt(136.0))
            .h(pt(20.0))
            .rounded(pt(10.0))
            .bg(shade(if pal.is_dark { 196 } else { 210 }))
            .role_text(TextRole::Caption)
            .text_color(solid(ink))
            .child(icon(glyph, size(TextRole::Caption)))
            .child(text);
        let edge = if call.cam_enabled { pal.primary_hover } else { pal.border };
        let line = div().absolute().inset_0().rounded(pt(12.0)).border(pt(1.4)).border_color(edge);
        div()
            .absolute()
            .right(pt(16.0))
            .bottom(pt(16.0))
            .w(pt(188.0))
            .h(pt(136.0))
            .p(pt(2.0))
            .rounded(pt(12.0))
            .bg(pal.bg_elevated)
            .child(picture)
            .child(div().absolute().left_0().right_0().bottom(pt(5.0)).flex().justify_center().child(badge))
            .child(line)
    }

    /// Everybody in a call of several people, a page at a time.
    fn several(
        &self,
        call: &ActiveCall,
        people: &[Person],
        since: Duration,
        pal: &Palette,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let (width, height) = self.stage.get();
        let room = Tile::new(12.0, 12.0, width - 24.0, height - 24.0);
        let on_page = call_layout::per_page(room.w);
        let page = call.call_page.min(people.len().div_ceil(on_page).max(1) - 1);
        let first = page * on_page;
        let shown = people.iter().enumerate().skip(first).take(on_page);
        let videos: Vec<_> = shown.clone().map(|(place, _)| pictures::kept(&video_key(place), cx)).collect();
        let shape = |video: &Option<_>| video.as_ref().map_or(call_layout::WIDE, aspect_of);
        let aspects: Vec<f32> = videos.iter().map(shape).collect();
        let pinned = call.speaker_view.then_some(call.pinned_tile_idx);
        let tiles = call_layout::stage(&aspects, pinned, room);
        let (microphone, others) = (media::mic_level_permille(), media::is_remote_speaking());
        let mut parts = Vec::new();
        for (index, (((place, person), video), tile)) in shown.zip(videos).zip(tiles).enumerate() {
            let Some(tile) = tile else { continue };
            let video = video.filter(|_| place > 0 || call.cam_enabled);
            let speaks = call.speaks(place, microphone, others);
            let pin = self.click(move |calls, cx| {
                calls.change(cx, |call| {
                    call.pinned_tile_idx = index;
                    call.speaker_view = true;
                });
            });
            let press = Press::new(("call-tile", place), person.0.clone())
                .radius(14.0)
                .tooltip(Some(PIN_HINT.into()))
                .on_click(Some(pin))
                .render(window, cx);
            let status = if place == 0 { "Trong cuộc gọi".to_owned() } else { call.state_label.clone() };
            let (size, beats) = ((tile.w, tile.h), beat(since, index));
            let part = PersonTile { place, person: person.clone(), status, video, size, beats }.fill(press, pal, cx);
            let (line, ink) = if speaks { (2.4, pal.accent_online) } else { (1.0, pal.border) };
            let edge = div().absolute().inset_0().rounded(pt(14.0)).border(pt(line)).border_color(ink);
            let at = div().absolute().left(pt(tile.x)).top(pt(tile.y)).w(pt(tile.w)).h(pt(tile.h));
            parts.push(at.child(part.child(edge)).into_any_element());
        }
        parts
    }
}

fn subtitle_ink(call: &ActiveCall, pal: &Palette) -> Hsla {
    if call.is_incoming_ringing {
        pal.accent_online
    } else {
        pal.text_secondary
    }
}

fn aspect_of(video: &Arc<RenderImage>) -> f32 {
    match pictures::pixels(video) {
        [_, 0] => call_layout::WIDE,
        [w, h] => w as f32 / h as f32,
    }
}

/// One line of text in the middle, `y` below the top of the area around it.
fn line_at(y: f32, role: TextRole, ink: Hsla, text: String) -> Div {
    let line = div().absolute().left_0().right_0().top(pt(y - size(role) * line_ratio() * 0.5));
    let text = div().min_w_0().truncate().child(written(text));
    line.flex().justify_center().px(pt(8.0)).role_text(role).text_color(ink).child(text)
}

/// A picture with a ring around it, and a glow that beats.
struct Face {
    radius: f32,
    glow: f32,
    ring: f32,
    width: f32,
}

impl Face {
    /// Drawn around the place the caller gives.
    fn draw(self, picture: Div, (glow, glow_part): (Hsla, f32), (line, line_part): (Hsla, f32)) -> Div {
        let round = |radius: f32| {
            div().absolute().left(pt(-radius)).top(pt(-radius)).size(pt(2.0 * radius)).rounded(pt(radius))
        };
        let ring = round(self.ring + self.width * 0.5).border(pt(self.width)).border_color(line.opacity(line_part));
        div()
            .absolute()
            .size_0()
            .child(round(self.glow).bg(glow.opacity(glow_part)))
            .child(ring)
            .child(round(self.radius).child(picture))
    }
}

/// One person in a call of several.
struct PersonTile {
    place: usize,
    person: Person,
    status: String,
    video: Option<Arc<RenderImage>>,
    size: (f32, f32),
    beats: f32,
}

impl PersonTile {
    fn fill(self, tile: Stateful<Div>, pal: &Palette, cx: &mut App) -> Stateful<Div> {
        let Self { place, person: (name, avatar), status, video, size: (width, height), beats } = self;
        let tag_w = (name.chars().count() as f32 * 7.2 + 34.0).clamp(76.0, (width - 20.0).max(76.0));
        let dot = solid(if video.is_some() { DARK.accent_online } else { DARK.warning });
        let tag = div()
            .absolute()
            .left(pt(10.0))
            .bottom(pt(8.0))
            .flex()
            .items_center()
            .w(pt(tag_w))
            .h(pt(22.0))
            .pl(pt(20.0))
            .pr(pt(8.0))
            .rounded(pt(11.0))
            .bg(shade(195))
            .role_text(TextRole::Caption)
            .text_color(white())
            .child(dot_at(11.0, 11.0, 3.8, dot))
            .child(div().min_w_0().truncate().child(written(truncate_chars(&name, 18).into_owned())));
        let tile = tile.size_full().bg(solid(fixed::MEDIA_TILE));
        let tile = if let Some(video) = video {
            let (w, h) = call_layout::fitted((width - 12.0, height - 12.0), aspect_of(&video));
            let place = div().absolute().inset_0().flex().items_center().justify_center();
            tile.child(place.child(img(video).w(pt(w)).h(pt(h))))
        } else {
            let middle = (width * 0.5, height * 0.5 - 16.0);
            let look = Face { radius: 34.0, glow: 40.0 + beats * 5.0, ring: 37.0, width: 1.6 };
            let face = photo(&name, false, avatar.as_deref(), 68.0, cx);
            let face = look.draw(face, (pal.primary, 0.12), (pal.primary_hover, 0.8));
            let ink = solid(if place == 0 { DARK.accent_online } else { fixed::MEDIA_META_TEXT });
            tile.child(face.left(pt(middle.0)).top(pt(middle.1)))
                .child(line_at(middle.1 + 52.0, TextRole::Title, white(), name))
                .child(line_at(middle.1 + 72.0, TextRole::Caption, ink, status))
        };
        tile.child(tag)
    }
}

/// A list of devices at the top of the window.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Device {
    Microphone,
    Camera,
}

impl Device {
    fn id(self) -> &'static str {
        match self {
            Self::Microphone => "call-microphone",
            Self::Camera => "call-camera",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Microphone => "Micro",
            Self::Camera => "Camera",
        }
    }

    /// The first row of its list.
    fn automatic(self) -> &'static str {
        match self {
            Self::Microphone => "Mặc định hệ thống",
            Self::Camera => "Tự động (Camera đầu tiên)",
        }
    }

    /// The devices of this kind, and whether they are still being looked for.
    fn found(self) -> (Vec<String>, bool) {
        let (microphones, cameras, looking) = media::list_media_devices_nonblocking(false);
        match self {
            Self::Microphone => (microphones, looking),
            Self::Camera => (cameras, looking),
        }
    }

    fn shown<'a>(self, chosen: &'a str, names: &'a [String], looking: bool) -> &'a str {
        match self {
            Self::Microphone => microphone_name(chosen, names),
            Self::Camera => camera_name(chosen, names, looking),
        }
    }

    fn chosen(self, calls: &Entity<Calls>, cx: &App) -> String {
        let settings = calls.read(cx).settings.read(cx);
        match self {
            Self::Microphone => settings.selected_mic_device.clone(),
            Self::Camera => settings.selected_camera_device.clone(),
        }
    }

    fn choose(self, name: &str, calls: &Calls, cx: &mut App) {
        calls.settings.update(cx, |settings, cx| {
            match self {
                Self::Microphone => {
                    media::set_selected_mic_device(name);
                    settings.selected_mic_device = name.to_owned();
                }
                Self::Camera => {
                    media::set_selected_camera_device(name);
                    settings.selected_camera_device = name.to_owned();
                }
            }
            settings.save();
            cx.notify();
        });
    }
}

/// Shows the device in use and opens the list of them.
#[derive(IntoElement)]
struct DeviceButton {
    device: Device,
    shown: SharedString,
    width: f32,
    open: bool,
}

impl Selectable for DeviceButton {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for DeviceButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let hint = SharedString::from(format!("{}: {}", self.device.name(), self.shown));
        let glyph = if self.device == Device::Microphone { lucide::MIC } else { lucide::VIDEO };
        let (fill, edge) = if self.open { (pal.bg_hover, pal.primary) } else { (pal.bg_input, pal.border) };
        Press::new((self.device.id(), 0_usize), hint.clone())
            .role(Role::ComboBox)
            .radius(8.0)
            .tooltip((!self.open).then_some(hint))
            .render(window, cx)
            .w(pt(self.width))
            .h(pt(28.0))
            .pl(pt(9.0))
            .pr(pt(5.0))
            .gap(pt(4.0))
            .bg(fill)
            .border(pt(1.0))
            .border_color(edge)
            .hover(|style| style.bg(pal.bg_hover).border_color(pal.primary))
            .role_text(TextRole::Caption)
            .text_color(pal.text_primary)
            .child(icon(glyph, size(TextRole::Caption)))
            .child(div().flex_1().min_w_0().truncate().child(self.shown))
            .child(icon(lucide::CHEVRON_DOWN, 11.5).text_color(pal.text_secondary))
    }
}

fn device_row(
    id: (&'static str, usize),
    text: String,
    chosen: bool,
    pick: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let pal = palette(cx);
    let mark = chosen.then(|| icon(lucide::CHECK, size(TextRole::Label)));
    Press::new((id.0, id.1 + 1), text.clone())
        .role(Role::ListBoxOption)
        .on_click(Some(pick))
        .render(window, cx)
        .aria_selected(chosen)
        .w_full()
        .max_w(pt(340.0))
        .px(pt(8.0))
        .min_h(pt(28.0))
        .gap(pt(7.0))
        .role_text(TextRole::Label)
        .text_color(pal.text_primary)
        .when(chosen, |el| el.bg(pal.bg_selected))
        .hover(|style| style.bg(pal.bg_hover))
        .children(mark)
        .child(div().min_w_0().truncate().child(text))
}

impl Render for CallWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let page = div()
            .id("call-window")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(pal.bg_sidebar)
            .role_text(TextRole::Body)
            .text_color(pal.text_primary);
        let Some(calls) = self.calls.upgrade() else { return page };
        let Some(call) = calls.read(cx).active().cloned() else { return page };
        let title = call.title();
        if self.title != title {
            window.set_window_title(&title);
            self.title = title;
        }
        let people = calls.update(cx, |calls, cx| calls.people(cx));
        let picture = calls.read(cx).picture(&call, cx);
        let since = cx.background_executor().now().saturating_duration_since(call.started_at);
        let (width, _) = view_size(window);
        let top = self.top_bar(&call, width, &pal, window, cx);
        let bottom = self.controls(&call, &people, width, window, cx);
        let measured = self.stage.get() != (0.0, 0.0);
        let middle = div().relative().flex_1().min_h_0().mx(pt(SIDE)).my(pt(8.0));
        let middle = if !measured {
            middle
        } else if call.has_stage() {
            let parts = if people.is_empty() {
                self.two(&call, picture.as_deref(), beat(since, 0), &pal, cx)
            } else {
                self.several(&call, &people, since, &pal, window, cx)
            };
            let fill = if pal.is_dark { solid(fixed::MEDIA_STAGE) } else { pal.bg_app };
            let line = div().absolute().inset_0().rounded(pt(16.0)).border(pt(1.0)).border_color(pal.border);
            middle.rounded(pt(16.0)).bg(fill).child(line).children(parts)
        } else {
            middle.child(self.alone(&call, picture.as_deref(), beat(since, 0), &pal, cx))
        };
        let replies = self.quick_replies(&call, width, window, cx);
        let middle = middle.child(self.measure()).children(replies);
        let members = self.members(&call, &people, window, cx);
        page.child(top).child(middle).child(bottom).children(members)
    }
}
