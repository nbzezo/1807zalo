//! What is below the people in the window of a call: how it goes, its buttons, the microphone, and
//! the small windows they open.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, Context, Div, Hsla, InteractiveElement, IntoElement, MouseDownEvent, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::ActiveTheme;

use super::call_window::{CallWindow, SIDE};
use super::calls::Calls;
use crate::app_core::model::calls::{self, ActiveCall, Person};
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::slider::Slider;
use crate::gpui_ui::text::{icon, sign, text_width, written, TextRoleExt};
use crate::gpui_ui::theme::{hovered_fill, palette, pt, soft_stroke, soft_tint, solid, transparent, white, Palette};
use crate::media;
use crate::text_norm::truncate_chars;
use crate::ui_core::call_layout;
use crate::ui_core::lucide;
use crate::ui_core::tokens::fixed;
use crate::ui_core::type_scale::{size, TextRole};

/// Space between two rows, on top of the gap named at each place.
const ROW: f32 = 6.0;
const GAIN: &str = "Độ nhạy Micro (0% – 200%)";

/// A round button with a word below it.
struct RoundButton {
    id: &'static str,
    /// What the button does, also as its tooltip.
    hint: SharedString,
    label: &'static str,
    label_ink: Hsla,
    glyph: &'static str,
    glyph_size: f32,
    ink: Hsla,
    fill: Hsla,
    /// Width and color of the line around it.
    edge: Option<(f32, Hsla)>,
    radius: f32,
    on_click: ClickHandler,
}

impl RoundButton {
    /// In a column this wide, with the middle of the circle at `middle` and the word at `word`.
    fn draw(self, width: f32, (middle, word): (f32, f32), window: &mut Window, cx: &mut App) -> Div {
        let pal = palette(cx);
        let (radius, fill) = (self.radius, self.fill);
        let caption = size(TextRole::Caption) * crate::gpui_ui::fonts::line_ratio();
        let button = Press::new(self.id, self.hint.clone())
            .radius(radius)
            .tooltip(Some(self.hint))
            .on_click(Some(self.on_click))
            .render(window, cx)
            .justify_center()
            .size(pt(radius * 2.0))
            .bg(fill)
            .hover(|style| style.bg(hovered_fill(&pal, fill)))
            .when_some(self.edge, |el, (width, ink)| el.border(pt(width)).border_color(ink))
            .text_color(self.ink)
            .child(icon(self.glyph, self.glyph_size));
        let label = div()
            .absolute()
            .top(pt(word - caption * 0.5))
            .role_text(TextRole::Caption)
            .text_color(self.label_ink)
            .whitespace_nowrap()
            .child(self.label);
        let column = div().relative().flex().flex_none().flex_col().items_center().w(pt(width));
        column.pt(pt(middle - radius)).child(button).child(label)
    }
}

impl CallWindow {
    /// The panel at the bottom. It is as high as what is in it, so that nothing is cut off.
    pub(super) fn controls(
        &self,
        call: &ActiveCall,
        people: &[Person],
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pal = palette(cx);
        let room = (width - 2.0 * SIDE).max(280.0);
        let panel = div()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .min_h(pt(call_layout::controls_height(!call.is_live(), call.is_incoming_ringing)))
            .px(pt(SIDE))
            .pt(pt(4.0))
            .pb(pt(14.0));
        if let Some(reason) = call.error() {
            return panel.children(self.failure(reason, room, &pal, window, cx));
        }
        let now = cx.background_executor().now();
        let panel = panel.child(status(call, call.timer(now), room, &pal, window, cx));
        let panel = panel.when(crate::call_recording::is_recording(), |el| {
            let note = div().flex().flex_none().items_center().gap(pt(4.0)).pt(pt(4.0 + ROW));
            let note = note.role_text(TextRole::Caption).text_color(pal.danger_text);
            el.child(note.child(icon(lucide::CIRCLE_DOT, size(TextRole::Caption))).child(calls::RECORDING))
        });
        let (height, places, buttons) = if call.is_incoming_ringing {
            (78.0, (27.0, 66.0), self.answers(call, &pal, cx))
        } else {
            (74.0, (26.0, 63.0), self.switches(call, people, &pal))
        };
        let columns = call_layout::dock_columns(buttons.len(), room * 0.5, room);
        let column = columns.first().map_or(0.0, |(_, width)| *width);
        let gap = match columns[..] {
            [(first, width), (second, _), ..] => second - first - width,
            _ => 0.0,
        };
        let buttons: Vec<_> = buttons.into_iter().map(|button| button.draw(column, places, window, cx)).collect();
        let dock = div().flex().flex_none().justify_center().gap(pt(gap)).h(pt(height)).mt(pt(10.0 + ROW));
        let panel = panel.child(dock.children(buttons).when(call.is_group && !call.is_incoming_ringing, |el| {
            let count = div()
                .absolute()
                .right(pt(column * 0.5 - 15.0 - 8.5))
                .top(pt(26.0 - 14.0 - 8.5))
                .flex()
                .items_center()
                .justify_center()
                .size(pt(17.0))
                .rounded(pt(8.5))
                .bg(pal.primary)
                .role_text(TextRole::Caption)
                .text_color(pal.primary_fg)
                .child(people.len().to_string());
            el.relative().child(count)
        }));
        if call.is_incoming_ringing {
            return panel;
        }
        panel.child(self.microphone(call, people.len(), room, window, cx))
    }

    /// Why there is no call, and what can be done about it.
    fn failure(
        &self,
        reason: &str,
        room: f32,
        pal: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let heading = div().role_text(TextRole::Label).text_color(pal.danger_text).child(calls::NOT_CONNECTED);
        let banner = div()
            .flex()
            .justify_center()
            .w(pt(room.min(484.0)))
            .mt(pt(6.0 + ROW))
            .px(pt(11.0))
            .py(pt(7.0))
            .rounded(pt(10.0))
            .bg(soft_tint(pal, pal.danger))
            .border(pt(1.0))
            .border_color(soft_stroke(pal, pal.danger))
            .role_text(TextRole::Label)
            .text_color(pal.danger_text)
            .child(div().min_w_0().child(written(truncate_chars(reason, 120).into_owned())));
        let mut button = |id, glyph, text: &'static str, width: f32, fill: Hsla, ink: Hsla, act: ClickHandler| {
            Press::new(id, text)
                .radius(18.0)
                .on_click(Some(act))
                .render(window, cx)
                .justify_center()
                .gap(pt(4.0))
                .min_w(pt(width))
                .h(pt(36.0))
                .bg(fill)
                .hover(|style| style.bg(hovered_fill(pal, fill)))
                .role_text(TextRole::Label)
                .text_color(ink)
                .child(icon(glyph, size(TextRole::Label)))
                .child(text)
        };
        let (retry, close) = (self.click(Calls::retry), self.click(Calls::hang_up));
        let retry = button("call-retry", lucide::PHONE_CALL, "Gọi lại", 106.0, pal.primary, pal.primary_fg, retry);
        let close = button("call-close", lucide::X, "Đóng", 102.0, pal.bg_elevated, pal.text_primary, close);
        let close = close.border(pt(1.0)).border_color(pal.border);
        let buttons = div().flex().flex_none().items_center().gap(pt(12.0)).h(pt(40.0)).mt(pt(10.0 + ROW));
        let buttons = buttons.child(retry).child(close);
        vec![heading.into_any_element(), banner.into_any_element(), buttons.into_any_element()]
    }

    /// The buttons of a call that rings.
    fn answers(&self, call: &ActiveCall, pal: &Palette, cx: &App) -> Vec<RoundButton> {
        let button = |id, hint: &'static str, label, glyph, on_click| RoundButton {
            id,
            hint: hint.into(),
            label,
            label_ink: pal.text_primary,
            glyph,
            glyph_size: 19.5,
            ink: pal.text_primary,
            fill: pal.bg_elevated,
            edge: Some((1.0, pal.border)),
            radius: 25.0,
            on_click,
        };
        let refuse = self.click(Calls::decline);
        let mut buttons = vec![RoundButton {
            label_ink: pal.text_secondary,
            ink: white(),
            fill: pal.danger,
            edge: None,
            ..button("call-refuse", "Từ chối cuộc gọi (Esc)", "Từ chối", lucide::PHONE_OFF, refuse)
        }];
        if !self.replies(call, cx).is_empty() {
            let toggle = self.click(|calls, cx| {
                calls.change(cx, |call| call.quick_reply_popover_open = !call.quick_reply_popover_open);
            });
            let hint = "Từ chối & gửi tin nhắn phản hồi nhanh";
            let reply = button("call-reply", hint, "Phản hồi", lucide::MESSAGE_SQUARE, toggle);
            buttons.push(if call.quick_reply_popover_open { reply.lit(pal) } else { reply });
        }
        if call.is_video {
            let accept = self.click(|calls, cx| calls.accept(false, cx));
            buttons.push(RoundButton {
                edge: Some((1.2, soft_stroke(pal, pal.primary))),
                ..button("call-voice-only", "Trả lời không mở camera", "Chỉ thoại", lucide::VIDEO_OFF, accept)
            });
        }
        let (label, glyph) =
            if call.is_video { ("Bật cam", lucide::VIDEO) } else { ("Nghe máy", lucide::PHONE_CALL) };
        let accept = self.click(|calls, cx| calls.accept(true, cx));
        buttons.push(RoundButton {
            label_ink: pal.accent_online,
            ink: if pal.is_dark { solid(fixed::CALL_ACCEPT_FG_DARK) } else { white() },
            fill: pal.accent_online,
            edge: None,
            ..button("call-accept", "Nghe máy (Enter)", label, glyph, accept)
        });
        buttons
    }

    /// The buttons of a call that goes on.
    fn switches(&self, call: &ActiveCall, people: &[Person], pal: &Palette) -> Vec<RoundButton> {
        let button = |id, hint: SharedString, label, glyph, on_click| RoundButton {
            id,
            hint,
            label,
            label_ink: pal.text_secondary,
            glyph,
            glyph_size: 18.5,
            ink: pal.text_primary,
            fill: pal.bg_elevated,
            edge: Some((1.0, pal.border)),
            radius: 23.0,
            on_click,
        };
        let click = self.click(Calls::toggle_microphone);
        let microphone = if call.mic_muted {
            RoundButton {
                label_ink: pal.warning,
                ink: pal.warning,
                fill: soft_tint(pal, pal.warning),
                edge: Some((1.0, pal.warning)),
                ..button("call-mute", "Bật Micro (M)".into(), "Bật mic", lucide::MIC_OFF, click)
            }
        } else {
            button("call-mute", "Tắt Micro (M)".into(), "Tắt mic", lucide::MIC, click)
        };
        let end = RoundButton {
            label_ink: pal.danger_text,
            glyph_size: 20.5,
            ink: white(),
            fill: pal.danger,
            edge: None,
            radius: 26.0,
            ..button("call-end", "Kết thúc cuộc gọi".into(), "Kết thúc", lucide::PHONE_OFF, self.click(Calls::hang_up))
        };
        let click = self.click(Calls::toggle_camera);
        let camera = if call.cam_enabled {
            let on = button("call-camera-switch", "Tắt Camera (V)".into(), "Tắt cam", lucide::VIDEO, click).lit(pal);
            RoundButton { label_ink: pal.primary_hover, ..on }
        } else {
            button("call-camera-switch", "Bật Camera (V)".into(), "Bật cam", lucide::VIDEO_OFF, click)
        };
        let mut buttons = vec![microphone, end, camera];
        if !people.is_empty() {
            let toggle = self.click(|calls, cx| calls.change(cx, |call| call.speaker_view = !call.speaker_view));
            let hint = if call.speaker_view {
                "Chế độ Người nói (Bấm để chuyển sang Lưới Gallery)"
            } else {
                "Chế độ Lưới Gallery (Bấm để chuyển sang Người nói)"
            };
            let layout = button("call-layout", hint.into(), "Bố cục", lucide::PANEL_RIGHT, toggle);
            let layout = RoundButton { radius: 21.0, glyph_size: 16.5, ..layout };
            buttons.push(if call.speaker_view { layout.lit(pal) } else { layout });
        }
        if call.is_group {
            let toggle = self.click(|calls, cx| {
                calls.change(cx, |call| call.members_popover_open = !call.members_popover_open);
            });
            let hint = format!("Thành viên cuộc gọi ({}) & Mời thêm", people.len());
            let members = button("call-members", hint.into(), "Thành viên", lucide::USERS, toggle);
            let members = RoundButton { radius: 21.0, glyph_size: 17.0, ..members };
            buttons.push(if call.members_popover_open { members.lit(pal) } else { members });
        }
        buttons
    }

    /// How loud the microphone is and may be, and the pages of a large call.
    fn microphone(
        &self,
        call: &ActiveCall,
        people: usize,
        room: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pal = palette(cx);
        let (width, _) = crate::gpui_ui::theme::view_size(window);
        let pages = people.div_ceil(call_layout::per_page((width - 64.0).max(280.0))).max(1);
        let level = (media::mic_level_permille() as f32 / 1000.0).clamp(0.0, 1.0);
        let level = if call.mic_muted { 0.0 } else { level };
        let color = match level {
            level if level > 0.85 => pal.danger,
            level if level > 0.6 => pal.warning,
            _ => pal.accent_online,
        };
        let bar = div().relative().flex_none().w(pt(62.0)).h(pt(5.0)).rounded(pt(2.5)).bg(pal.bg_input_track);
        let bar = bar.when(level > 0.005, |el| {
            el.child(div().h(pt(5.0)).w(pt((62.0 * level).max(3.0))).rounded(pt(2.5)).bg(color))
        });
        let (glyph, ink) =
            if call.mic_muted { (lucide::MIC_OFF, pal.warning) } else { (lucide::MIC, pal.text_secondary) };
        let gain = self.calls.upgrade().map_or(100, |calls| calls.read(cx).settings.read(cx).mic_gain_percent);
        let calls = self.calls.clone();
        let slider = Slider::new("call-gain", GAIN, gain as f32 / 200.0, move |part, _, cx| {
            let _ = calls.update(cx, |calls, cx| calls.set_gain((part * 200.0).round() as u32, cx));
        });
        let mono = cx.theme().mono_font_family.clone();
        let number = |text: String| {
            div()
                .flex_none()
                .font_family(mono.clone())
                .role_text(TextRole::Caption)
                .text_color(pal.text_secondary)
                .child(text)
        };
        let strip = div()
            .flex()
            .flex_none()
            .items_center()
            .w(pt(if pages > 1 { 344.0_f32 } else { 256.0 }.min(room)))
            .h(pt(26.0))
            .mt(pt(6.0 + ROW))
            .px(pt(9.0))
            .gap(pt(7.0))
            .rounded(pt(11.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .child(div().flex_none().px(pt(1.0)).text_color(ink).child(icon(glyph, 12.0)))
            .child(bar)
            .child(div().flex_none().mx(pt(7.0)).child(slider.room(86.0)))
            .child(number(format!("{gain:>3}%")));
        if pages < 2 {
            return strip;
        }
        let page = call.call_page.min(pages - 1);
        let mut step = |id, hint: &'static str, text, enabled: bool, to: usize| {
            Press::new(id, hint)
                .enabled(enabled)
                .fade_disabled()
                .tooltip(Some(hint.into()))
                .on_click(Some(self.click(move |calls, cx| calls.change(cx, |call| call.call_page = to))))
                .render(window, cx)
                .justify_center()
                .w(pt(20.0))
                .h(pt(18.0))
                .bg(transparent())
                .hover(|style| style.bg(pal.bg_hover))
                .text_color(pal.text_primary)
                .child(sign(text, 13.0))
        };
        let back = step("call-page-back", "Trang trước", "‹", page > 0, page.saturating_sub(1));
        let next = step("call-page-next", "Trang sau", "›", page + 1 < pages, page + 1);
        strip.child(back.ml(pt(4.0))).child(number(format!("{}/{pages}", page + 1))).child(next)
    }

    /// The answers to a call that can be sent instead of taking it.
    fn replies(&self, call: &ActiveCall, cx: &App) -> Vec<String> {
        let Some(calls) = self.calls.upgrade() else { return Vec::new() };
        let settings = calls.read(cx).settings.read(cx);
        let may = call.is_live() && call.is_incoming_ringing && !call.is_group && settings.quick_reply_enabled;
        if may {
            settings.quick_reply_items.clone()
        } else {
            Vec::new()
        }
    }

    /// The list of answers, right above the panel. `below` is where it ends in the middle part.
    pub(super) fn quick_replies(
        &self,
        call: &ActiveCall,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let replies = self.replies(call, cx);
        if !call.quick_reply_popover_open || replies.is_empty() {
            return None;
        }
        let pal = palette(cx);
        let rows: Vec<_> = replies
            .into_iter()
            .enumerate()
            .map(|(place, text)| {
                let sent = text.clone();
                Press::new(("call-reply-with", place), text.clone())
                    .radius(8.0)
                    .on_click(Some(self.click(move |calls, cx| calls.reply(sent.clone(), cx))))
                    .render(window, cx)
                    .w_full()
                    .min_h(pt(30.0))
                    .px(pt(8.0))
                    .py(pt(4.0))
                    .bg(pal.bg_input)
                    .border(pt(1.0))
                    .border_color(pal.border)
                    .hover(|style| style.bg(pal.bg_hover))
                    .role_text(TextRole::Label)
                    .text_color(pal.text_primary)
                    .child(div().min_w_0().child(written(text)))
            })
            .collect();
        let heading =
            div().role_text(TextRole::Label).text_color(pal.text_secondary).mb(pt(3.0)).child(calls::PICK_REPLY);
        let calls = self.calls.clone();
        let card = div()
            .id("call-replies")
            .occlude()
            .flex()
            .flex_col()
            .w(pt((width - 64.0).clamp(240.0, 340.0) + 24.0))
            .px(pt(11.0))
            .pt(pt(9.0))
            .pb(pt(9.0 + 4.0 + ROW))
            .gap(pt(4.0 + ROW))
            .rounded(pt(12.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .on_mouse_down_out(cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                if !view.is_on_controls(event.position, window) {
                    let _ = calls.update(cx, |calls, cx| {
                        calls.change(cx, |call| call.quick_reply_popover_open = false);
                    });
                }
            }))
            .child(heading)
            .children(rows);
        Some(div().absolute().left_0().right_0().bottom(pt(2.0)).flex().justify_center().child(card))
    }

    /// Who is in the call of a group, and who can be asked to join.
    pub(super) fn members(
        &self,
        call: &ActiveCall,
        people: &[Person],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !call.is_group || !call.members_popover_open || !call.is_live() {
            return None;
        }
        let pal = palette(cx);
        let calls = self.calls.upgrade()?;
        let caption = |text: &'static str| div().role_text(TextRole::Caption).text_color(pal.text_muted).child(text);
        let row = |name: &str, avatar: Option<&str>, cx: &mut App| {
            let face = div().flex().flex_none().items_center().justify_center().size(pt(26.0));
            let text = div().flex_1().min_w_0().truncate().role_text(TextRole::Label).text_color(pal.text_primary);
            let row = div().flex().flex_none().items_center().gap(pt(8.0));
            row.child(face.child(photo(name, false, avatar, 24.0, cx))).child(text.child(written(name.to_owned())))
        };
        let list = |id: &'static str, height: f32| {
            let list = div().id(id).flex().flex_col().gap(pt(2.0 + ROW)).max_h(pt(height));
            list.overflow_y_scroll()
        };
        let joined: Vec<_> = people.iter().map(|(name, avatar)| row(name, avatar.as_deref(), cx)).collect();
        let others = calls.read(cx).invitable(call, people, cx);
        let nobody = others.is_empty().then(|| caption("Không còn thành viên nào phù hợp"));
        let others: Vec<_> = others
            .into_iter()
            .map(|member| {
                let (id, name) = (member.id.clone(), member.name.clone());
                let ask = self.click(move |calls, cx| calls.invite(id.clone(), &name, cx));
                let button = Press::new(
                    SharedString::from(format!("call-ask-{}", member.id)),
                    format!("Mời gọi {}", member.name),
                )
                .radius(5.0)
                .on_click(Some(ask))
                .render(window, cx)
                .px(pt(8.0))
                .py(pt(4.0))
                .bg(pal.primary)
                .hover(|style| style.bg(hovered_fill(&pal, pal.primary)))
                .role_text(TextRole::Label)
                .text_color(pal.primary_fg)
                .child("Mời gọi");
                row(&member.name, member.avatar.as_deref(), cx).child(button)
            })
            .collect();
        let line = div().flex_none().h(pt(1.0)).w_full().my(pt(3.0)).bg(pal.border);
        let content = div()
            .flex()
            .flex_col()
            .gap(pt(ROW))
            .child(caption("Đang trong cuộc gọi"))
            .child(list("call-joined", 130.0).children(joined))
            .child(line)
            .child(caption("Mời thêm thành viên nhóm"))
            .child(TextField::new(&self.search, "Tìm tên thành viên").tight())
            .child(list("call-invitable", 160.0).children(others).children(nobody));
        let close = self.click(|calls, cx| calls.change(cx, |call| call.members_popover_open = false));
        let title = format!("Thành viên cuộc gọi ({})", people.len());
        let card = FloatingWindow::new("call-members-window", title, content, move |event, window, cx| {
            close(event, window, cx);
        });
        Some(card.as_wide_as(288.0).in_lower_corner(20.0, 110.0))
    }
}

impl RoundButton {
    /// Colors of a button whose function is on.
    fn lit(self, pal: &Palette) -> Self {
        Self { ink: pal.primary_hover, fill: soft_tint(pal, pal.primary), edge: Some((1.0, pal.primary)), ..self }
    }
}

/// What the call does, and for how long.
fn status(call: &ActiveCall, timer: String, room: f32, pal: &Palette, window: &Window, cx: &App) -> Div {
    let whole = format!("{}  ·  {timer}", call.state_label);
    let width = (text_width(whole, size(TextRole::Body), window) + 32.0).max(180.0).min(room.max(180.0));
    let text = div().flex().min_w_0().role_text(TextRole::Label).text_color(pal.text_primary);
    let timer =
        div().flex_none().font_family(cx.theme().mono_font_family.clone()).role_text(TextRole::Mono).child(timer);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(pt(width))
        .h(pt(28.0))
        .rounded(pt(14.0))
        .bg(pal.bg_elevated)
        .border(pt(1.0))
        .border_color(pal.border)
        .child(text.child(div().min_w_0().truncate().child(call.state_label.clone())))
        .child(div().flex_none().px(pt(7.0)).role_text(TextRole::Label).text_color(pal.text_muted).child("·"))
        .child(timer.text_color(pal.accent_online))
}
