//! Look of the message box: the banners above it, waiting files, the text, its tools, and what
//! floats over the messages while typing or dragging files.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    deferred, div, img, Anchor, AnyElement, App, Context, Div, DragMoveEvent, ElementId, ExternalPaths, Focusable,
    FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ObjectFit, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window,
};
use gpui_component::input::{
    Enter, Escape, IndentInline, MoveDown, MoveLeft, MoveRight, MoveUp, OutdentInline, Paste, Textarea,
};
use gpui_component::{Selectable, Sizable};

use super::chat_tools::ToolRow;
use super::composer::PastedBy;
use super::stickers::StripKey;
use super::workspace::Workspace;
use crate::app_core::attachments::{is_image_path, is_video_path, PickMode, MAX_PENDING_ATTACHMENTS};
use crate::chat::LinkMetadata;
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::context_menu::{menu_popup, Close, MenuLook};
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::paint::{clock_icon, dots_icon};
use crate::gpui_ui::components::popup::popover;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::pictures::{gave_up, picture, Shown};
use crate::gpui_ui::text::{icon, line_width, text_width, written, TextRoleExt};
use crate::gpui_ui::theme::{
    elevation, link_card_shadow, mention_shadow, palette, pt, pt_px, soft_stroke, soft_tint, through, transparent,
};
use crate::media::mic_level_permille;
use crate::text_norm::truncate_chars;
use crate::ui_core::composer_bar::{
    composer_bar_layout, compute_composer_layout, hd_hint, input_hint, keys_hint, level_meter, link_subtitle,
    mention_role, recording_label, restricted_notice, send_label, tile_hint, tile_label, ComposerTool, ReplyBanner, reply_hint, ESC_EDIT, ESC_REPLY,
    COMPOSER_SEND_ICON_W, COMPOSER_TOOL_BUTTON_W, COMPOSER_TOOL_DIVIDER_W, COMPOSER_TOOL_GAP, EDIT_NOTICE,
};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::{self, TextRole};

/// Corners of the message box.
const BOX_RADIUS: f32 = 26.0;
const SEND_ICON: f32 = 14.5;
const SEND_PAD: f32 = 12.0;
const SEND_GAP: f32 = 7.0;
/// Side of a waiting file.
const TILE: f32 = 52.0;
/// Least width of the box that has the files and what goes for all of them in one row.
const ONE_ROW: f32 = 460.0;
/// Size of the red dot of a voice message, and of the "@" for everybody.
const VOICE_SIGN: f32 = 14.0;
const ALL_SIGN: f32 = 12.0;
const NAME_ROW: f32 = 36.0;
/// Names shown before their list scrolls.
const NAMES_SHOWN: f32 = 6.0;
/// Over the messages, under menus.
pub(super) const FLOAT_PRIORITY: usize = 50;

/// Button of the tool row.
#[derive(IntoElement)]
struct Tool {
    id: ElementId,
    name: SharedString,
    face: AnyElement,
    /// Fill and ink while what it starts is going on.
    active: Option<(Hsla, Hsla)>,
    open: bool,
    on_click: Option<ClickHandler>,
}

impl Tool {
    fn new(id: &'static str, name: &'static str, face: impl IntoElement) -> Self {
        let face = face.into_any_element();
        Self { id: id.into(), name: name.into(), face, active: None, open: false, on_click: None }
    }

    fn glyph(id: &'static str, name: &'static str, glyph: &'static str) -> Self {
        Self::new(id, name, icon(glyph, 17.0))
    }

    fn on_click(mut self, click: ClickHandler) -> Self {
        self.on_click = Some(click);
        self
    }
}

impl Selectable for Tool {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for Tool {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let press = Press::new(self.id, self.name.clone()).tooltip((!self.open).then_some(self.name));
        let button = press.on_click(self.on_click).render(window, cx);
        let button = button.w(pt(COMPOSER_TOOL_BUTTON_W)).h(pt(28.0)).justify_center().child(self.face);
        match self.active {
            Some((fill, ink)) => button.bg(fill).text_color(ink),
            None => {
                let button = button.text_color(pal.text_secondary);
                button.hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
            }
        }
    }
}

/// Small button that takes something away.
fn cross(
    id: &'static str,
    name: &'static str,
    click: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let pal = palette(cx);
    let press = Press::new(id, name).radius(8.0).hit_margin(0.0, 6.0).tooltip(Some(name.into()));
    let button = press.on_click(Some(click)).render(window, cx);
    button
        .w(pt(33.0))
        .h(pt(16.0))
        .justify_center()
        .border(pt(1.0))
        .border_color(pal.border)
        .text_color(pal.text_primary)
        .hover(|style| style.bg(pal.bg_hover))
        .child(icon(lucide::X, type_scale::size(TextRole::Label)))
}

/// Block at the top of the box about the message that sending answers or changes.
struct Subject {
    glyph: &'static str,
    /// What happens, to whose message, and what else to know about it.
    verb: &'static str,
    who: String,
    note: Option<&'static str>,
    text: String,
    thumb: Option<Div>,
}

impl Subject {
    /// Follows the corners of the box around it.
    const RADIUS: f32 = 18.0;

    /// `jump`: leads to the message. `cross`: takes the block away.
    fn draw(
        self,
        id: &'static str,
        jump: Option<ClickHandler>,
        cross: impl IntoElement,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        const JUMP: &str = "Đi tới tin nhắn đang trả lời";
        let pal = palette(cx);
        let glyph = icon(self.glyph, type_scale::size(TextRole::Label));
        let title = div()
            .w_full()
            .flex()
            .items_center()
            .gap(pt(5.0))
            .role_text(TextRole::Label)
            .text_color(pal.text_muted)
            .child(div().flex_none().text_color(pal.primary_text).child(glyph))
            .child(div().flex_none().whitespace_nowrap().child(self.verb))
            .child(div().min_w_0().truncate().strong().text_color(pal.primary_text).child(written(self.who)))
            .children(self.note.map(|note| div().flex_1().min_w_0().truncate().child(format!("· {note}"))));
        let text = written(self.text.replace('\n', " "));
        let text = div().w_full().truncate().role_text(TextRole::Body).text_color(pal.text_primary).child(text);
        let words = div().flex_1().min_w_0().flex().flex_col().gap(pt(2.0)).child(title).child(text);
        let bar = div().flex_none().w(pt(3.0)).h(pt(34.0)).rounded(pt(2.0)).bg(pal.primary);
        let inside = [Some(bar), self.thumb, Some(words)].into_iter().flatten();
        let inside = match jump {
            Some(jump) => Press::new(id, JUMP)
                .radius(8.0)
                .tooltip(Some(JUMP.into()))
                .on_click(Some(jump))
                .render(window, cx)
                .flex_1()
                .min_w_0()
                .gap(pt(10.0))
                .children(inside)
                .into_any_element(),
            None => div().flex_1().min_w_0().flex().items_center().gap(pt(10.0)).children(inside).into_any_element(),
        };
        // The box itself has the color of a field in that theme.
        let fill = if pal.is_deep && pal.is_dark { pal.bg_hover } else { pal.bg_input };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(6.0))
            .pl(pt(12.0))
            .pr(pt(6.0))
            .py(pt(6.0))
            .rounded(pt(Self::RADIUS))
            .bg(fill)
            .child(inside)
            .child(cross)
    }
}

/// Round button at the end of such a block.
fn drop_subject(
    id: &'static str,
    name: &'static str,
    click: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let pal = palette(cx);
    let press = Press::new(id, name).radius(15.0).tooltip(Some(format!("{name} (Esc)").into()));
    let button = press.on_click(Some(click)).render(window, cx).size(pt(30.0)).justify_center();
    let button = button.text_color(pal.text_secondary);
    button.hover(|style| style.bg(pal.bg_selected).text_color(pal.text_primary)).child(icon(lucide::X, 15.0))
}

impl Workspace {
    /// The box with its banners, in a column of the chat `width` wide.
    pub(super) fn composer(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let picking = self.picking_bar(cx);
        if self.is_restricted() {
            let notice = div()
                .flex()
                .flex_none()
                .justify_center()
                .px(pt(13.0))
                .py(pt(17.0))
                .bg(through(&pal, pal.bg_sidebar))
                .border(pt(1.0))
                .border_color(through(&pal, pal.border))
                .role_text(TextRole::Body)
                .text_color(pal.text_secondary)
                .child(restricted_notice(&self.settings.read(cx).language));
            let notice = div().flex().flex_col().flex_none().gap(pt(6.0)).children(picking).child(notice);
            return notice.relative().child(self.floor.mark());
        }
        let hint = self.data.selected().map_or(String::new(), |open| {
            let model = &self.compose.model;
            match model.replying_to {
                Some(_) if model.pending_attachments.is_empty() => reply_hint(open.is_group).to_owned(),
                _ => input_hint(&open.name, open.is_group, !model.pending_attachments.is_empty()),
            }
        });
        self.sync_field(hint, window, cx);
        let names = self.name_list(width, window, cx);
        let panel = self.sticker_panel(window, cx);
        let strip = self.sticker_strip(width, window, cx);
        let (names, strip) = if self.planned.scheduling { (None, None) } else { (names, strip) };
        let covered = self.planned.scheduling || names.is_some() || strip.is_some() || self.stickers.model.open;
        let link = self.composed_link().filter(|_| !covered);
        let link = link.map(|link| self.link_card(&link, width, window, cx));
        let float = |card: Div| deferred(card.absolute().bottom_full()).with_priority(FLOAT_PRIORITY);
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .gap(pt(6.0))
            .children(picking)
            .children(self.voice_banner(window, cx))
            .children(self.schedule_strip(cx))
            .child(
                self.compose_frame(width, window, cx)
                    .relative()
                    .child(self.mark_box(cx))
                    .children(names.or(strip).or(link).map(float))
                    .children(panel),
            )
            .child(self.floor.mark())
    }

    /// The message being answered.
    fn reply_block(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let message = self.compose.model.replying_to.as_ref()?;
        let pal = palette(cx);
        let peer = self.data.selected().map_or("", |open| &open.name);
        let ReplyBanner { who, preview, picture: thumb, is_media, is_sticker, is_file } =
            ReplyBanner::of(&self.as_saved(message), peer, |key| gave_up(key, cx));
        let thumb = (is_media || is_file).then(|| {
            let shown = thumb.map(|(key, url)| picture(key, &url, cx));
            let frame = div().flex_none().size(pt(34.0)).rounded(pt(5.0));
            let glyph = match (is_sticker, is_media) {
                (true, _) => lucide::SMILE,
                (false, true) => lucide::IMAGE,
                (false, false) => lucide::FILE_TEXT,
            };
            match shown {
                Some(Shown::Ready(image)) => {
                    frame.child(img(image).size_full().rounded(pt(5.0)).object_fit(ObjectFit::Cover))
                }
                _ => frame
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(pal.bg_elevated)
                    .border(pt(1.0))
                    .border_color(pal.border)
                    .text_color(pal.text_secondary)
                    .child(icon(glyph, 16.0)),
            }
        });
        let id = message.id.clone();
        let jump = Self::on_click(cx, move |view, _, cx| view.open_message(&id, None, cx));
        let cancel = Self::on_click(cx, |view, _, cx| view.cancel_reply(cx));
        let cross = drop_subject("reply-cancel", "Hủy trả lời", cancel, window, cx);
        let subject = Subject { glyph: lucide::REPLY, verb: "Trả lời", who, note: None, text: preview, thumb };
        Some(subject.draw("reply-jump", Some(jump), cross, window, cx))
    }

    /// The message being changed.
    fn edit_block(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let editing = self.compose.model.editing_message.as_ref()?;
        let subject = Subject {
            glyph: lucide::PENCIL,
            verb: "Đang sửa",
            who: "tin nhắn của bạn".to_owned(),
            note: Some(EDIT_NOTICE),
            text: truncate_chars(&editing.old_text, 100).into_owned(),
            thumb: None,
        };
        let cancel = Self::on_click(cx, |view, _, cx| view.cancel_edit(cx));
        let cross = drop_subject("edit-cancel", "Hủy sửa", cancel, window, cx);
        Some(subject.draw("edit-subject", None, cross, window, cx))
    }

    fn voice_banner(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let recorder = self.compose.model.voice_recorder.as_ref()?;
        let held = recorder.is_held();
        let pal = palette(cx);
        let send = Self::on_click(cx, |view, _, cx| view.send_voice(cx));
        let send = Press::new("voice-send", "Gửi thoại").on_click(Some(send)).render(window, cx);
        let send = send
            .h(pt(28.0))
            .px(pt(10.0))
            .bg(pal.bg_input)
            .border(pt(1.0))
            .border_color(pal.border)
            .role_text(TextRole::Body)
            .text_color(pal.text_primary)
            .hover(|style| style.bg(pal.bg_hover))
            .child("Gửi thoại");
        let cancel = Self::on_click(cx, |view, _, cx| view.cancel_voice(cx));
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(pt(8.0))
                .px(pt(13.0))
                .py(pt(5.0))
                .rounded(pt(8.0))
                .bg(pal.danger.opacity(0.1))
                .border(pt(1.0))
                .border_color(pal.danger.opacity(0.4))
                .role_text(TextRole::Body)
                .text_color(pal.text_primary)
                .child(div().flex_none().sized_text(VOICE_SIGN).child(written("🔴")))
                .child(recording_label(recorder.elapsed().as_secs(), held))
                .child(div().text_color(pal.danger).child(level_meter(if held { 0 } else { mic_level_permille() })))
                .child(div().flex_1())
                .child(send)
                .child(cross("voice-cancel", "Hủy ghi âm", cancel, window, cx)),
        )
    }

    /// The box itself: waiting files, the text and the tools.
    fn compose_frame(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let layout = compute_composer_layout(width);
        let focused = self.compose.field.focus_handle(cx).is_focused(window);
        let fill = match (pal.is_deep, pal.is_dark) {
            (true, false) => pal.bg_elevated,
            (true, true) => pal.bg_input,
            (false, _) => pal.bg_sidebar,
        };
        let (tools, send) = self.tool_row(layout.row_inner_w, window, cx);
        let inner = div()
            .id("chat-composer")
            .flex()
            .flex_col()
            .gap(pt(6.0))
            .px(pt(layout.row_pad_x - 1.0))
            .py(pt(5.0))
            .rounded(pt(BOX_RADIUS))
            .bg(fill)
            .when(pal.is_deep, |el| el.shadow(elevation(2, &pal, window)))
            .border(pt(1.0))
            .border_color(if focused { pal.primary } else { fill })
            .children(self.reply_block(window, cx))
            .children(self.edit_block(window, cx))
            .children(self.waiting_files(layout.row_inner_w, window, cx))
            .child(tools)
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(pt(8.0))
                    .pl(pt(6.0))
                    .child(self.text_box(cx).flex_1().min_w_0())
                    .child(div().flex_none().pb(pt(1.0)).child(send)),
            );
        div()
            .flex_none()
            .px(pt(layout.frame_pad_x - 1.0))
            .pt(pt(8.0))
            .pb(pt(12.0))
            .child(inner)
            .children(self.paste_menu(window, cx))
    }

    fn text_box(&self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let pal = palette(cx);
        let input = Textarea::new(&self.compose.field).xsmall().appearance(false).aria_label("Nội dung tin nhắn");
        let input = input.role_text(TextRole::Body).text_color(pal.text_primary);
        let steps = |key: StripKey| {
            move |view: &mut Self, cx: &mut Context<Self>| {
                let vertical = matches!(key, StripKey::Up | StripKey::Down);
                if vertical && view.names_take_keys(cx) {
                    cx.stop_propagation();
                    view.step_names(key == StripKey::Up, cx);
                } else if view.step_strip(key, cx) {
                    cx.stop_propagation();
                }
            }
        };
        let (up, down) = (steps(StripKey::Up), steps(StripKey::Down));
        let (left, right) = (steps(StripKey::Left), steps(StripKey::Right));
        div()
            .id("composer-text")
            .key_context("Composer")
            .flex()
            .flex_col()
            .justify_center()
            .min_h(pt(38.0))
            .py(pt(7.0))
            .capture_action(cx.listener(move |view, _: &MoveUp, _, cx| up(view, cx)))
            .capture_action(cx.listener(move |view, _: &MoveDown, _, cx| down(view, cx)))
            .capture_action(cx.listener(move |view, _: &MoveLeft, _, cx| left(view, cx)))
            .capture_action(cx.listener(move |view, _: &MoveRight, _, cx| right(view, cx)))
            .capture_action(cx.listener(|view, enter: &Enter, window, cx| {
                if !enter.shift && view.names_take_keys(cx) {
                    cx.stop_propagation();
                    view.tag_name(view.compose.model.composer_mention_selected, window, cx);
                    return;
                }
                let sends = if view.sends_with_ctrl(cx) { enter.secondary } else { !enter.shift };
                if sends && view.send_stepped_sticker(cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|view, _: &IndentInline, window, cx| {
                cx.stop_propagation();
                if view.names_take_keys(cx) {
                    view.tag_name(view.compose.model.composer_mention_selected, window, cx);
                } else {
                    window.focus_next(cx);
                }
            }))
            .capture_action(cx.listener(|_, _: &OutdentInline, window, cx| {
                cx.stop_propagation();
                window.focus_prev(cx);
            }))
            .capture_action(cx.listener(|view, _: &Escape, _, cx| {
                view.compose.ends_input = view.compose.field.read(cx).is_composing();
                if view.names_take_keys(cx) {
                    cx.stop_propagation();
                    view.close_names(cx);
                }
            }))
            .on_action(|_: &Enter, _, _| {})
            .on_action(cx.listener(|view, _: &Escape, _, cx| {
                if !std::mem::take(&mut view.compose.ends_input) {
                    cx.propagate();
                }
            }))
            .capture_action(cx.listener(|view, _: &Paste, _, cx| {
                if Self::clipboard_has_files(cx) {
                    cx.stop_propagation();
                    view.paste_files(PastedBy::Box, cx);
                }
            }))
            .capture_any_mouse_down(cx.listener(|view, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Right {
                    cx.stop_propagation();
                    window.prevent_default();
                    view.compose.paste_menu.update(cx, |menu, cx| menu.open(event.position, window, cx));
                }
            }))
            .child(input)
    }

    fn paste_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let view = cx.entity();
        let rows = move |close: &Close, _: &mut Window, _: &mut App| {
            let close = close.clone();
            let row = MenuItem::context("composer-paste", "Dán ảnh / tệp từ Clipboard (Ctrl+V)").icon(lucide::IMAGE);
            let row = row.on_click(move |_, window, cx| {
                close(window, cx);
                view.update(cx, |view, cx| view.paste_files(PastedBy::Menu, cx));
            });
            vec![row.into()]
        };
        menu_popup(&self.compose.paste_menu, MenuLook::Page, 234.0, rows, window, cx)
    }

    /// Files that wait to be sent, over a line.
    fn waiting_files(&self, row: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let files = &self.compose.model.pending_attachments;
        if files.is_empty() {
            return None;
        }
        let pal = palette(cx);
        let clear = Self::on_click(cx, |view, _, cx| view.drop_files(cx));
        let clear = Press::new("files-clear", "Bỏ toàn bộ tệp đang chờ (Esc)")
            .tooltip(Some("Bỏ toàn bộ tệp đang chờ (Esc)".into()))
            .on_click(Some(clear))
            .render(window, cx)
            .size(pt(28.0))
            .justify_center()
            .text_color(pal.text_secondary)
            .hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
            .child(icon(lucide::X, 15.0));
        let count = div().role_text(TextRole::Label).text_color(pal.text_secondary);
        let count = count.whitespace_nowrap().child(format!("{}/{MAX_PENDING_ATTACHMENTS} tệp", files.len()));
        let has_image = files.iter().any(|file| is_image_path(&file.path));
        let controls = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap(pt(8.0))
            .child(count)
            .children(has_image.then(|| self.hd_switch(window, cx)))
            .child(clear);
        let tiles: Vec<_> = (0..files.len()).filter_map(|place| self.file_tile(place, window, cx)).collect();
        let tiles =
            div().id("composer-files").flex().gap(pt(8.0)).h(pt(TILE + 4.0)).overflow_x_scroll().children(tiles);
        let strip = if row >= ONE_ROW {
            div().flex().items_center().gap(pt(8.0)).child(tiles.flex_1().min_w_0()).child(controls)
        } else {
            div().flex().flex_col().gap(pt(6.0)).child(controls.h(pt(30.0))).child(tiles.w_full())
        };
        let line = div().h(pt(5.0)).flex().items_center().child(div().w_full().h(pt(1.0)).bg(pal.border));
        Some(div().flex().flex_col().flex_none().gap(pt(6.0)).child(strip).child(line))
    }

    fn hd_switch(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (pal, on) = (palette(cx), self.compose.original_hd);
        let click = Self::on_click(cx, |view, _, cx| {
            view.compose.original_hd = !view.compose.original_hd;
            cx.notify();
        });
        let (fill, over, border, ink) = if on {
            (soft_tint(&pal, pal.primary), pal.primary.opacity(0.24), soft_stroke(&pal, pal.primary), pal.primary_text)
        } else {
            (transparent(), pal.bg_hover, pal.border, pal.text_secondary)
        };
        let pill = div()
            .flex()
            .items_center()
            .gap(pt(4.0))
            .h(pt(22.0))
            .px(pt(9.0))
            .rounded(pt(11.0))
            .bg(fill)
            .group_hover("composer-hd", |style| style.bg(over))
            .border(pt(1.0))
            .border_color(border)
            .role_text(TextRole::Label)
            .text_color(ink)
            .children(on.then(|| icon(lucide::CHECK, 13.0)))
            .child("Gửi ảnh HD");
        Press::new("composer-hd", "Gửi ảnh HD")
            .toggle(gpui::accesskit::Role::CheckBox, on)
            .radius(11.0)
            .tooltip(Some(hd_hint(on).into()))
            .on_click(Some(click))
            .render(window, cx)
            .group("composer-hd")
            .h(pt(28.0))
            .child(pill)
    }

    fn file_tile(&self, place: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let file = self.compose.model.pending_attachments.get(place)?;
        let pal = palette(cx);
        let hint = tile_hint(&file.path, file.dims);
        let click = Self::on_click(cx, move |view, _, cx| view.drop_file(place, cx));
        let press = Press::new(("composer-file", place), hint.clone()).tooltip(Some(hint.into()));
        let tile = press.on_click(Some(click)).render(window, cx).group("composer-file").size(pt(TILE));
        let tile = match &file.thumb {
            Some(thumb) => tile.child(img(thumb.clone()).size_full().rounded(pt(6.0)).object_fit(ObjectFit::Cover)),
            None => {
                let video = is_video_path(&file.path);
                let (glyph, fill, ink) = if video {
                    (lucide::FILM, pal.bg_selected, pal.primary)
                } else {
                    (lucide::FILE_TEXT, pal.bg_hover, pal.text_secondary)
                };
                let sign = icon(glyph, 18.0).absolute().top(pt(TILE * 0.5 - 16.0)).left(pt(TILE * 0.5 - 9.0));
                let line = type_scale::size(TextRole::Caption);
                let name = div().absolute().left_0().w_full().top(pt(TILE * 0.5 + 13.0 - line * 0.65)).text_center();
                let name = name.role_text(TextRole::Caption).child(tile_label(&file.path));
                tile.bg(fill).text_color(ink).child(sign).child(name)
            }
        };
        let badge = div()
            .absolute()
            .top(pt(2.0))
            .right(pt(2.0))
            .flex()
            .items_center()
            .justify_center()
            .size(pt(14.0))
            .rounded(pt(7.0))
            .bg(pal.bg_sidebar)
            .text_color(pal.text_primary)
            .group_hover("composer-file", |style| style.bg(pal.danger).text_color(pal.primary_fg))
            .child(icon(lucide::X, 10.0));
        Some(tile.child(badge))
    }

    /// The tools above the text, and the button beside it that sends.
    fn tool_row(
        &self,
        row: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Div, gpui::Stateful<Div>) {
        let pal = palette(cx);
        let model = &self.compose.model;
        let ready = !model.input_message.trim().is_empty() || !model.pending_attachments.is_empty();
        let label = send_label(model.pending_attachments.iter().map(|file| file.path.as_path()));
        let body = type_scale::size(TextRole::Body);
        let label_width =
            line_width(&label, body, FontWeight::SEMIBOLD, window) + SEND_GAP + SEND_ICON + 2.0 * SEND_PAD;
        let bar = composer_bar_layout(row, (!model.pending_attachments.is_empty()).then_some(label_width));
        let mut tools = div().flex().flex_none().items_center().gap(pt(COMPOSER_TOOL_GAP));
        for tool in &bar.tools.visible {
            if *tool == ComposerTool::Sticker && bar.tools.show_divider {
                let line = div().w(pt(1.0)).h(pt(16.0)).bg(pal.border);
                tools = tools.child(div().w(pt(COMPOSER_TOOL_DIVIDER_W)).flex().justify_center().child(line));
            }
            tools = tools.children(self.tool(*tool, cx));
        }
        if !bar.tools.overflowed.is_empty() {
            tools = tools.child(self.more_tools(&bar.tools.overflowed, cx));
        }
        let send_width = if bar.send_label { label_width } else { COMPOSER_SEND_ICON_W.min(row) };
        // What Esc does stays while text is typed, the keys that send do not.
        let esc = match (&model.editing_message, &model.replying_to) {
            (Some(_), _) => Some(ESC_EDIT),
            (None, Some(_)) if model.pending_attachments.is_empty() => Some(ESC_REPLY),
            _ => None,
        };
        let hint = esc.unwrap_or_else(|| keys_hint(self.sends_with_ctrl(cx)));
        let hint_width = text_width(hint, type_scale::size(TextRole::Caption), window);
        let left = row - bar.tools.width() - send_width - 2.0 * COMPOSER_TOOL_GAP;
        let hint = ((esc.is_some() || !ready) && hint_width + 24.0 <= left).then(|| {
            let hint = div().whitespace_nowrap().role_text(TextRole::Caption).text_color(pal.text_muted).child(hint);
            hint.mr(pt(6.0))
        });
        let schedule = bar.tools.visible.contains(&ComposerTool::Schedule).then(|| {
            let tool = Tool::new("composer-schedule", "Hẹn giờ gửi tin nhắn & Nhắc hẹn", clock_icon(17.0));
            tool.on_click(Self::on_click(cx, |view, _, cx| view.toggle_schedule(cx)))
        });
        let send = self.send_button(label, bar.send_label, ready, window, cx).w(pt(send_width));
        let tools = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(COMPOSER_TOOL_GAP))
            .h(pt(32.0))
            .child(tools)
            .child(div().flex_1())
            .children(hint)
            .children(schedule);
        (tools, send)
    }

    fn send_button(
        &self,
        label: String,
        labelled: bool,
        ready: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let pal = palette(cx);
        let click = Self::on_click(cx, |view, _, cx| view.submit(cx));
        let hint = format!("{label} (chuột phải để hẹn giờ)");
        let button = Press::new("composer-send", label.clone())
            .radius(18.0)
            .tooltip(Some(hint.into()))
            .on_click(Some(click))
            .render(window, cx)
            .h(pt(36.0))
            .justify_center()
            .gap(pt(SEND_GAP))
            .role_text(TextRole::Body)
            .strong()
            .on_mouse_down(MouseButton::Right, cx.listener(|view, _, _, cx| view.open_schedule(cx)))
            .children(labelled.then(|| div().whitespace_nowrap().child(label)))
            .child(icon(lucide::SEND, SEND_ICON));
        if ready {
            button.bg(pal.primary).text_color(pal.primary_fg).hover(|style| style.bg(pal.primary_hover))
        } else {
            button.bg(pal.bg_hover).text_color(pal.text_muted).cursor_default()
        }
    }

    /// A button at the left end of the row.
    fn tool(&self, tool: ComposerTool, cx: &Context<Self>) -> Option<AnyElement> {
        let picks = |mode| Self::on_click(cx, move |view: &mut Self, _, _| view.pick_files(mode));
        Some(match tool {
            ComposerTool::Add => self.add_menu(cx).into_any_element(),
            ComposerTool::Image => Tool::glyph("composer-image", "Gửi hình ảnh (chọn được nhiều ảnh)", lucide::IMAGE)
                .on_click(picks(PickMode::Images))
                .into_any_element(),
            ComposerTool::Attach => {
                let tool = Tool::glyph("composer-attach", "Đính kèm File / Thư mục", lucide::PAPERCLIP);
                let (files, folder) = (picks(PickMode::Files), picks(PickMode::Folder));
                let menu = popover("composer-attach-menu", tool, 170.0, move |close, _, _| {
                    let row = |id, text, glyph, pick: &ClickHandler| menu_row(id, text, glyph, pick, close);
                    tool_menu([
                        row("attach-file", "Chọn File", lucide::FILE_TEXT, &files),
                        row("attach-folder", "Chọn Thư mục", lucide::FOLDER_OPEN, &folder),
                    ])
                });
                menu.anchor(Anchor::BottomLeft).into_any_element()
            }
            ComposerTool::Screenshot => {
                Tool::glyph("composer-screenshot", "Chụp ảnh màn hình (Alt+A hoặc click)", lucide::CAMERA)
                    .on_click(Self::on_click(cx, |view, _, cx| view.take_screenshot(cx)))
                    .into_any_element()
            }
            ComposerTool::Sticker => {
                let (pal, open) = (palette(cx), self.stickers.model.open);
                let mut tool = Tool::glyph("composer-sticker", "Nhãn dán & Emoji", lucide::SMILE);
                tool.active = open.then_some((pal.bg_selected, pal.primary));
                let tool = tool.on_click(Self::on_click(cx, |view, _, cx| view.toggle_stickers(cx)));
                div().relative().flex_none().child(tool).child(self.mark_sticker_button()).into_any_element()
            }
            ComposerTool::Voice => {
                let recording = self.compose.model.voice_recorder.is_some();
                let name =
                    if recording { "Đang thu — bấm để dừng và gửi" } else { "Ghi âm tin nhắn thoại" };
                let danger = palette(cx).danger;
                let mut tool = Tool::glyph("composer-voice", name, lucide::MIC);
                tool.active = recording.then(|| (danger.opacity(0.2), danger));
                tool.on_click(Self::on_click(cx, |view, _, cx| view.voice_clicked(cx))).into_any_element()
            }
            ComposerTool::Schedule => return None,
        })
    }

    /// "+" with what goes to the conversation from a window of its own.
    fn add_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let tool = Tool::glyph("composer-add", "Thêm vào trò chuyện", lucide::PLUS);
        let menu = popover("composer-add-menu", tool, 270.0, move |close, window, cx| {
            let known = view.clone();
            window.defer(cx, move |_, cx| known.update(cx, |view, cx| view.know_open_group(cx)));
            let rows = view.read(cx).tool_rows().into_iter().map(|row| {
                let (view, close, ask) = (view.clone(), close.clone(), row.ask);
                let item = MenuItem::new(row.id, row.name).icon(row.glyph).about(row.about).enabled(row.enabled);
                item.on_click(move |_, window, cx| {
                    close(window, cx);
                    view.update(cx, |view, cx| view.ask_with_tool(ask.clone(), cx));
                })
                .into_any_element()
            });
            rows.collect()
        });
        menu.anchor(Anchor::BottomLeft)
    }

    /// "…" with the tools that have no room.
    fn more_tools(&self, tools: &[ComposerTool], cx: &Context<Self>) -> impl IntoElement {
        let picks = |mode| Self::on_click(cx, move |view: &mut Self, _, _| view.pick_files(mode));
        let recording = self.compose.model.voice_recorder.is_some();
        let rows: Vec<(&'static str, &'static str, &'static str, ClickHandler)> = tools
            .iter()
            .flat_map(|tool| match tool {
                ComposerTool::Add => {
                    let row = |row: ToolRow| {
                        let ask = row.ask;
                        let open = Self::on_click(cx, move |view, _, cx| view.ask_with_tool(ask.clone(), cx));
                        (row.id, row.name, row.glyph, open)
                    };
                    self.tool_rows().into_iter().filter(|row| row.enabled).map(row).collect()
                }
                ComposerTool::Sticker => {
                    let open = Self::on_click(cx, |view, _, cx| view.toggle_stickers(cx));
                    vec![("more-sticker", "Nhãn dán & Emoji", lucide::SMILE, open)]
                }
                ComposerTool::Image => vec![("more-image", "Gửi hình ảnh", lucide::IMAGE, picks(PickMode::Images))],
                ComposerTool::Attach => vec![
                    ("more-file", "Đính kèm File", lucide::FILE_TEXT, picks(PickMode::Files)),
                    ("more-folder", "Đính kèm Thư mục", lucide::FOLDER_OPEN, picks(PickMode::Folder)),
                ],
                ComposerTool::Screenshot => {
                    let shoot = Self::on_click(cx, |view, _, cx| view.take_screenshot(cx));
                    vec![("more-screenshot", "Chụp màn hình", lucide::CAMERA, shoot)]
                }
                ComposerTool::Voice => {
                    let name = if recording { "Dừng và gửi tin thoại" } else { "Ghi âm tin nhắn thoại" };
                    vec![("more-voice", name, lucide::MIC, Self::on_click(cx, |view, _, cx| view.voice_clicked(cx)))]
                }
                ComposerTool::Schedule => {
                    let open = Self::on_click(cx, |view, _, cx| view.open_schedule(cx));
                    vec![("more-schedule", "Hẹn giờ gửi tin nhắn", lucide::CLOCK, open)]
                }
            })
            .collect();
        let tool = Tool::new("composer-more", "Thêm công cụ", dots_icon(17.0));
        let menu = popover("composer-more-menu", tool, 210.0, move |close, _, _| {
            tool_menu(rows.iter().map(|(id, text, glyph, pick)| menu_row(id, text, glyph, pick, close)))
        });
        menu.anchor(Anchor::BottomLeft)
    }

    /// People whose name fits what is typed after an "@".
    fn name_list(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let names = &self.compose.names;
        if names.is_empty() {
            return None;
        }
        let pal = palette(cx);
        let picked = self.compose.model.composer_mention_selected;
        let rows: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(place, who)| {
                let click = Self::on_click(cx, move |view, window, cx| view.tag_name(place, window, cx));
                let name = if who.is_all { "@All".to_owned() } else { truncate_chars(&who.name, 24).into_owned() };
                let face = if who.is_all {
                    let circle = div().flex().flex_none().items_center().justify_center().size(pt(24.0));
                    circle.rounded(pt(12.0)).bg(pal.primary).text_color(pal.primary_fg).sized_text(ALL_SIGN).child("@")
                } else {
                    photo(&who.name, false, who.avatar.as_deref(), 24.0, cx)
                };
                let role = match who.role.as_str() {
                    "creator" | "Trưởng nhóm" => pal.warning,
                    "admin" | "Phó nhóm" => pal.primary,
                    _ => pal.text_muted,
                };
                let role = div().flex_none().role_text(TextRole::Caption).text_color(role);
                Press::new(("mention", place), name.clone())
                    .on_click(Some(click))
                    .render(window, cx)
                    .w_full()
                    .h(pt(NAME_ROW))
                    .pl(pt(6.0))
                    .pr(pt(8.0))
                    .gap(pt(8.0))
                    .role_text(TextRole::Body)
                    .text_color(if place == picked { pal.primary } else { pal.text_primary })
                    .when(place == picked, |el| el.bg(pal.bg_selected))
                    .when(place != picked, |el| el.hover(|style| style.bg(pal.bg_hover)))
                    .child(face)
                    .child(div().flex_1().min_w_0().truncate().child(written(name)))
                    .child(role.child(mention_role(&who.role).to_owned()))
            })
            .collect();
        let shown = NAME_ROW.mul_add(NAMES_SHOWN, 2.0);
        let line = |tall: f32| {
            let line = div().w_full().h(pt(1.0)).bg(pal.border);
            div().flex_none().h(pt(tall)).flex().items_center().child(line)
        };
        let head = div()
            .flex()
            .items_center()
            .gap(pt(7.0))
            .h(pt(20.0))
            .role_text(TextRole::Label)
            .text_color(pal.primary_text)
            .child(icon(lucide::USERS, type_scale::size(TextRole::Label)).top_0())
            .child("NHẮC ĐẾN THÀNH VIÊN (@mention)");
        let foot = div().role_text(TextRole::Caption).text_color(pal.text_muted);
        let list = div()
            .id("mention-names")
            .max_h(pt(shown))
            .overflow_y_scroll()
            .track_scroll(&self.compose.names_scroll)
            .children(rows);
        Some(
            div()
                .occlude()
                .left(pt(8.0))
                .mb(pt(4.0))
                .w(pt(width.clamp(280.0, 380.0)))
                .px(pt(9.0))
                .py(pt(7.0))
                .rounded(pt(10.0))
                .bg(pal.bg_popover)
                .border(pt(1.0))
                .border_color(pal.border)
                .shadow(mention_shadow(&pal, window))
                .child(head)
                .child(line(24.0))
                .child(list)
                .child(line(22.0))
                .child(foot.child("↑↓ duyệt · Enter/Tab chèn · Esc huỷ")),
        )
    }

    /// What the link in the text will look like.
    fn link_card(&self, link: &LinkMetadata, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let thumb = (!link.thumb.is_empty())
            .then(|| picture(crate::app_core::textures::thumb_cache_key(&link.thumb), &link.thumb, cx));
        let thumb = match thumb {
            Some(Shown::Ready(image)) => {
                let image = img(image).size(pt(48.0)).rounded(pt(7.0)).object_fit(ObjectFit::Cover);
                Some(div().flex_none().mr(pt(6.0)).child(image))
            }
            _ => None,
        };
        let label = type_scale::size(TextRole::Label);
        let title = div()
            .flex()
            .items_center()
            .gap(pt(6.0))
            .text_color(pal.primary_hover)
            .child(icon(lucide::GLOBE, label).top_0())
            .child(div().min_w_0().truncate().child(written(truncate_chars(&link.title, 54).into_owned())));
        let under = div().w_full().truncate().text_color(pal.text_secondary).child(written(link_subtitle(link)));
        let words = div().flex_1().min_w_0().flex().flex_col().gap(pt(4.0)).role_text(TextRole::Label);
        let hide = Self::on_click(cx, |view, _, cx| view.hide_link(cx));
        let card = div()
            .occlude()
            .flex()
            .items_center()
            .w_full()
            .px(pt(13.0))
            .py(pt(7.0))
            .rounded_t(pt(12.0))
            .bg(pal.bg_popover.opacity(248.0 / 255.0))
            .border(pt(1.0))
            .border_color(pal.border)
            .shadow(link_card_shadow(&pal, window))
            .children(thumb)
            .child(words.child(title).child(under))
            .child(cross("link-hide", "Ẩn xem trước liên kết", hide, window, cx));
        div().left_0().w(pt(width.max(220.0))).h(pt(72.0)).child(card)
    }

    /// Follow files dragged over the page: the upper part sends them at once.
    pub(super) fn takes_files(&self, page: Div, height: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let split = drop_split(height);
        let unit = pt_px(1.0, window);
        page.on_drag_move(cx.listener(move |view, event: &DragMoveEvent<ExternalPaths>, _, cx| {
            let at = event.event.position;
            let over = event.bounds.contains(&at) && view.can_compose(cx);
            let dragged = over.then(|| (at.y - event.bounds.top()) / unit < split);
            if view.compose.dragged != dragged {
                view.compose.dragged = dragged;
                cx.notify();
            }
        }))
        .on_file_drop_exit(cx.listener(|view, _, _, cx| {
            view.compose.dragged = None;
            cx.notify();
        }))
        .on_drop(cx.listener(|view, files: &ExternalPaths, _, cx| {
            if let Some(at_once) = view.compose.dragged.take() {
                view.files_dropped(files.paths().to_vec(), at_once, cx);
            }
            cx.notify();
        }))
    }

    /// The two places to drop files on, in a page of this size.
    pub(super) fn drop_places(&self, (width, height): (f32, f32), cx: &App) -> Option<Div> {
        let at_once = self.compose.dragged.filter(|_| cx.has_active_drag())?;
        let pal = palette(cx);
        let left = (width - 120.0).min(64.0);
        let split = drop_split(height);
        let zone = |active: bool, top: f32, tall: f32| {
            let fill =
                if active { pal.bg_selected.opacity(240.0 / 255.0) } else { pal.bg_chat_canvas.opacity(230.0 / 255.0) };
            div()
                .absolute()
                .left(pt(left))
                .top(pt(top))
                .w(pt((width - 8.0 - left).max(120.0)))
                .h(pt(tall))
                .flex()
                .flex_col()
                .items_center()
                .rounded(pt(10.0))
                .bg(fill)
                .border(pt(1.5))
                .border_color(if active { pal.primary } else { pal.border })
        };
        let line = |role: TextRole, color: Hsla, text: &'static str| {
            div().role_text(role).text_color(color).text_center().child(text)
        };
        let (upper, lower) = ((split - 6.0).max(80.0), (height - split - 10.0).max(70.0));
        let quick = zone(at_once, 0.0, upper)
            .pt(pt((upper * 0.38).max(16.0)))
            .gap(pt(4.0))
            .child(line(TextRole::Title, pal.primary_text, "Gửi nhanh"))
            .child(line(TextRole::Body, pal.text_secondary, "Thả Ảnh, Video hoặc File vào đây để gửi nhanh"))
            .child(line(TextRole::Label, pal.primary_text, "Video sẽ được gửi dạng Video phát trực tiếp"));
        let look = zone(!at_once, split, lower)
            .pt(pt((lower * 0.25).max(10.0)))
            .gap(pt(3.0))
            .child(line(TextRole::Title, pal.text_primary, "Xem trước khi gửi"))
            .child(line(
                TextRole::Label,
                pal.text_secondary,
                "Thả Ảnh, Video hoặc File vào đây để xem lại trước khi gửi",
            ));
        Some(div().absolute().inset_0().child(quick).child(look))
    }
}

/// Where the lower of the two drop places starts, in a page of this height.
fn drop_split(height: f32) -> f32 {
    (height - 135.0).max(120.0)
}

fn menu_row(
    id: &'static str,
    text: &'static str,
    glyph: &'static str,
    pick: &ClickHandler,
    close: &Close,
) -> AnyElement {
    let (pick, close) = (Rc::clone(pick), close.clone());
    let row = MenuItem::button(id, text).icon(glyph);
    row.on_click(move |event, window, cx| {
        close(window, cx);
        pick(event, window, cx);
    })
    .into_any_element()
}

/// Rows of a menu that opens from the tools.
fn tool_menu(rows: impl IntoIterator<Item = AnyElement>) -> Vec<AnyElement> {
    vec![div().flex().flex_col().gap(pt(6.0)).children(rows).into_any_element()]
}
