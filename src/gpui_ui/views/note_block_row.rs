//! One block of a note: its marker, text field or picture, and the buttons left of it.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, img, point, px, relative, AnyElement, App, Bounds, Context, Div, Font, FontWeight, InteractiveElement,
    IntoElement, LineFragment, MouseButton, MouseDownEvent, ObjectFit, ParentElement, Pixels, Point, RenderImage,
    StatefulInteractiveElement, Styled, StyledImage, Window,
};
use gpui_component::input::Textarea;
use gpui_component::{ActiveTheme, Sizable};

use super::note_block_marks::paper;
use super::note_blocks::{NoteBlocks, NoteBlocksEvent};
use crate::gpui_ui::components::paint::line;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::fonts;
use crate::gpui_ui::pictures::pixels;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, soft_tint, Palette};
use crate::note_blocks::{BlockKind, NoteBlock};
use crate::ui_core::lucide;
use crate::ui_core::note_block_edit::{kind_role, rich, shown, Op};
use crate::ui_core::type_scale::{self, TextRole};

/// Room left of each block for its "+" and handle.
pub(super) const GUTTER: f32 = 40.0;
/// Room between blocks.
pub(super) const GAP: f32 = 2.0;
/// Room between a marker and the text.
const MARKER_GAP: f32 = 4.0;
/// Width of the bullet or number.
const MARKER: f32 = 22.0;
/// How far each level stands in.
pub(super) const LEVEL: f32 = MARKER + MARKER_GAP;
/// Width of the box of a to-do.
const TICK: f32 = 20.0;
const TICK_TOP: f32 = 3.5;
const QUOTE: f32 = 10.0;
/// Room around the text of a block.
const TEXT_PAD: (f32, f32) = (2.0, 3.0);
/// The same around the text and what else is in a card.
const CARD_PAD: (f32, f32) = (8.0, 6.0);
const MONO_RATIO: f32 = 1.164;
const DIVIDER: f32 = 18.0;
const CALLOUT_ICON: f32 = 16.0;
/// Line over a quoted message with the name of the sender.
const SOURCE_LINE: f32 = 20.0;
const SOURCE_LINK: &str = "Mở tin gốc";
const SOURCE_ICON: f32 = 13.0;
/// Widest a picture is drawn.
const PICTURE_MAX: f32 = 520.0;
/// Height of the frame that stands for a picture.
const NO_PICTURE: f32 = 44.0;

/// Room in pixels that the text field keeps on both sides, and that it never fills at the right.
const FIELD_PAD: f32 = 4.0;
pub(super) const FIELD_SPARE: f32 = 10.0;

/// Height of a line of text; code has one of its own.
fn line_points(kind: BlockKind) -> f32 {
    match kind_role(kind).0 {
        TextRole::Mono => type_scale::size(TextRole::Mono) * MONO_RATIO,
        role => type_scale::size(role) * fonts::line_ratio(),
    }
}

/// The same as drawn: the text field rounds it to whole pixels.
fn line_height(kind: BlockKind, window: &Window) -> f32 {
    pt_px(line_points(kind), window).round() / pt_px(1.0, window)
}

/// Name over a quoted message.
fn sender(block: &NoteBlock) -> &str {
    block.source.as_ref().map_or("Tin nhắn Zalo", |source| source.display_name.as_str())
}

/// Least height of the text of a block: a line of the page's text.
fn least_height() -> f32 {
    type_scale::size(TextRole::Body) * fonts::line_ratio()
}

/// Room left of a block for the levels it stands in.
pub(super) fn stands_in(block: &NoteBlock) -> f32 {
    LEVEL * f32::from(block.indent)
}

/// Width in points of the text in a block when the page is `page` wide.
pub(super) fn text_width(block: &NoteBlock, page: f32) -> f32 {
    let beside = match block.kind {
        BlockKind::Bullet | BlockKind::Numbered | BlockKind::Toggle => MARKER + MARKER_GAP,
        BlockKind::Todo => TICK + MARKER_GAP,
        BlockKind::Quote => QUOTE + MARKER_GAP,
        BlockKind::Message | BlockKind::Code => 2.0 * CARD_PAD.0,
        BlockKind::Callout => 2.0 * CARD_PAD.0 + CALLOUT_ICON + MARKER_GAP,
        _ => 0.0,
    };
    (page - GUTTER - stands_in(block) - beside - 2.0 * TEXT_PAD.0).max(1.0)
}

/// Size of the picture of a block when the page is `page` wide.
fn picture_size(image: &RenderImage, page: f32) -> (f32, f32) {
    let [width, height] = pixels(image).map(|side| side.max(1) as f32);
    let shown = (page - GUTTER).min(PICTURE_MAX).min(width).max(1.0);
    (shown, shown * height / width)
}

/// Height of a block whose text takes `lines`.
pub(super) fn block_height(
    block: &NoteBlock,
    lines: usize,
    page: f32,
    previews: &HashMap<String, Arc<RenderImage>>,
    window: &Window,
) -> f32 {
    let least = pt_px(least_height(), window).round() / pt_px(1.0, window);
    let text = (lines as f32 * line_height(block.kind, window)).max(least) + 2.0 * TEXT_PAD.1;
    let marker = type_scale::line_height(kind_role(block.kind).0) + 2.0 * TEXT_PAD.1;
    match block.kind {
        BlockKind::Divider => DIVIDER,
        BlockKind::Bullet | BlockKind::Numbered | BlockKind::Toggle | BlockKind::Quote => text.max(marker),
        BlockKind::Message => text + 2.0 * CARD_PAD.1 + SOURCE_LINE + GAP,
        BlockKind::Callout | BlockKind::Code => text + 2.0 * CARD_PAD.1,
        BlockKind::Image => {
            let picture = block.image.as_ref().and_then(|path| previews.get(path));
            text + GAP + picture.map_or(NO_PICTURE, |picture| picture_size(picture, page - stands_in(block)).1)
        }
        _ => text,
    }
}

/// Typeface and size of the text field of a block on a page with the typeface `page`.
pub(super) fn field_font(kind: BlockKind, page: &Font, window: &Window, cx: &App) -> (Font, Pixels) {
    let (role, strong) = kind_role(kind);
    let mut font = page.clone();
    font.weight = if strong { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
    if role == TextRole::Mono {
        font.family = cx.theme().mono_font_family.clone();
    }
    (font, pt_px(type_scale::size(role), window))
}

/// About how many lines the text takes in `width` points, for a block that is not drawn.
pub(super) fn wrapped_lines(block: &NoteBlock, width: f32, page: &Font, window: &Window, cx: &App) -> usize {
    let (font, size) = field_font(block.kind, page, window, cx);
    let mut wrapper = window.text_system().line_wrapper(font, size);
    let width = pt_px(width, window);
    let breaks = |line| wrapper.wrap_line(&[LineFragment::text(line)], width, Default::default()).count();
    shown(block).split('\n').map(breaks).map(|breaks| breaks + 1).sum()
}

impl NoteBlocks {
    /// The block at `index`, whose place in a list of numbers is `number`.
    pub(super) fn row(
        &mut self,
        index: usize,
        number: Option<usize>,
        page: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (pal, key) = (palette(cx), self.key(index));
        let focused = self.focused_block() == Some(index);
        let hovered = self.hovered == Some(key) && window.is_window_hovered();
        let menu = self.menu.filter(|menu| menu.key == key && !menu.in_bar);
        let tools = self.enabled && (hovered || focused || menu.is_some());
        let carried = self.drop.is_some_and(|drop| drop.key == key);
        let left = GUTTER + stands_in(&self.blocks[index]);
        let body = self.body(index, number, page, &pal, window, cx);
        let color = paper(&pal, self.blocks[index].color);
        let backdrop = color
            .or(carried.then(|| soft_tint(&pal, pal.primary)))
            .map(|color| div().absolute().top_0().bottom_0().right_0().left(pt(left - 4.0)).rounded(pt(6.0)).bg(color));
        div()
            .id(("note-block", key))
            .relative()
            .flex_none()
            .w_full()
            .pl(pt(left))
            .on_hover(cx.listener(move |view, over: &bool, _, cx| {
                view.hovered = if *over { Some(key) } else { view.hovered.filter(|hovered| *hovered != key) };
                cx.notify();
            }))
            .children(backdrop)
            .child(div().when(!self.enabled, |el| el.opacity(0.5)).child(body))
            .children(self.choice_tint(index, left, cx))
            .children(tools.then(|| self.gutter(index, window, cx)))
            .children(focused.then(|| self.slash_menu(index, page, window, cx)).flatten())
    }

    fn body(
        &mut self,
        index: usize,
        number: Option<usize>,
        page: f32,
        pal: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let block = &self.blocks[index];
        let kind = block.kind;
        let text = self.text_field(index, pal, window, cx);
        let (role, strong) = kind_role(kind);
        let marker = div().flex_none().w(pt(MARKER)).h(pt(type_scale::line_height(role) + 2.0 * TEXT_PAD.1));
        let line = || div().flex().items_start().w_full();
        let card = || div().w_full().rounded(pt(8.0)).px(pt(CARD_PAD.0)).py(pt(CARD_PAD.1));
        match kind {
            BlockKind::Divider => line().h(pt(DIVIDER)).items_center().child(div().w_full().h(pt(1.0)).bg(pal.border)),
            BlockKind::Bullet => {
                let dot = bullet(bullets_above(&self.blocks, index), pal);
                line().gap(pt(MARKER_GAP)).child(marker.flex().items_center().justify_center().child(dot)).child(text)
            }
            BlockKind::Numbered => {
                let marker = marker.flex().items_center().justify_end().pr(pt(1.5)).whitespace_nowrap();
                let marker = marker.role_text(role).when(strong, |el| el.strong()).text_color(pal.text_secondary);
                line().gap(pt(MARKER_GAP)).child(marker.child(format!("{}.", number.unwrap_or(1)))).child(text)
            }
            BlockKind::Toggle => {
                let (key, open) = (self.key(index), !block.folded);
                let name = if open { "Thu gọn" } else { "Mở ra" };
                let glyph = if open { lucide::CHEVRON_DOWN } else { lucide::CHEVRON_RIGHT };
                let over = pal.bg_hover;
                let fold = Press::new(("note-fold", key), name)
                    .expanded(open)
                    .enabled(self.enabled)
                    .radius(4.0)
                    .on_click(Some(Rc::new(cx.listener(move |view, _, window, cx| {
                        if let Some(index) = view.place_of(key) {
                            view.apply_in_place(Op::Fold(index), window, cx);
                        }
                    }))))
                    .render(window, cx)
                    .size(pt(20.0))
                    .justify_center()
                    .text_color(pal.text_secondary)
                    .hover(move |style| style.bg(over))
                    .child(icon(glyph, 14.0));
                let marker = marker.flex().items_center().justify_center().child(fold);
                line().gap(pt(MARKER_GAP)).child(marker).child(text)
            }
            BlockKind::Todo => {
                let key = self.key(index);
                let tick = Press::new(("note-tick", key), "Hoàn thành")
                    .toggle(Role::CheckBox, block.checked)
                    .enabled(self.enabled)
                    .radius(4.0)
                    .on_click(Some(Rc::new(cx.listener(move |view, _, _, cx| view.tick(key, cx)))))
                    .render(window, cx)
                    .child(tick_mark(block.checked, pal));
                let tick = div().flex_none().w(pt(TICK)).pt(pt(TICK_TOP)).pl(pt(1.0)).child(tick);
                line().gap(pt(MARKER_GAP)).child(tick).child(text)
            }
            BlockKind::Quote => {
                let bar = div().absolute().left(pt(2.0)).top(pt(2.0)).bottom(pt(2.0)).w(pt(3.0));
                let bar = bar.rounded(pt(2.0)).bg(pal.text_muted);
                let line = line().relative().min_h(pt(type_scale::line_height(role) + 2.0 * TEXT_PAD.1));
                line.pl(pt(QUOTE + MARKER_GAP)).child(bar).child(text)
            }
            BlockKind::Callout => {
                let sign = icon(lucide::INFO, CALLOUT_ICON).mt(pt(2.5)).text_color(pal.primary);
                card().bg(pal.bg_hover).flex().items_start().gap(pt(MARKER_GAP)).child(sign).child(text)
            }
            BlockKind::Code => card().bg(pal.code_bg).flex().child(text),
            BlockKind::Message => {
                let source = self.source_line(index, pal, window, cx);
                card()
                    .px(pt(CARD_PAD.0 - 1.0))
                    .py(pt(CARD_PAD.1 - 1.0))
                    .border(pt(1.0))
                    .border_color(pal.border)
                    .flex()
                    .flex_col()
                    .gap(pt(GAP))
                    .child(source)
                    .child(line().child(text))
            }
            BlockKind::Image => {
                let picture = self.picture(index, page, pal, window, cx);
                div().flex().flex_col().items_start().gap(pt(GAP)).child(picture).child(line().child(text))
            }
            _ => line().child(text),
        }
    }

    fn text_field(&self, index: usize, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(field) = self.field(index) else { return div() };
        let pressed = field.clone();
        let block = &self.blocks[index];
        let (role, strong) = kind_role(block.kind);
        let done = block.kind == BlockKind::Todo && block.checked;
        let input = Textarea::new(field).xsmall().appearance(false).aria_label("Khối ghi chú").disabled(!self.enabled);
        let input = input
            .role_text(role)
            .line_height(pt(line_points(block.kind)))
            .font_weight(if strong { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
            .when(role == TextRole::Mono, |el| el.font_family(cx.theme().mono_font_family.clone()))
            .text_color(if done { pal.text_muted } else { pal.text_primary });
        let field = div().ml(px(-FIELD_PAD)).mr(px(-FIELD_PAD - FIELD_SPARE)).child(input);
        let field = field.min_h(pt_px(least_height(), window).round()).relative();
        let filter = self.edit.slash_open(index, block) && block.text == "/";
        let filter = filter.then(|| {
            let hint = div().absolute().left(pt(12.0)).top_0().role_text(role).line_height(pt(line_points(block.kind)));
            hint.text_color(pal.text_muted).child("Gõ để lọc")
        });
        let field = field.children(filter).children(self.format_bar(index, window, cx));
        let key = self.key(index);
        let follow = cx.listener(move |view, press: &MouseDownEvent, window, cx| {
            if press.button != MouseButton::Left {
                return;
            }
            if press.modifiers.secondary(cx) {
                view.follow_link(index, press.position, cx);
            } else if let Some(from) = view.focused_block().filter(|from| press.modifiers.shift && *from != index) {
                cx.stop_propagation();
                window.prevent_default();
                view.choose_blocks(from, index, window, cx);
            } else {
                view.pressed_block = Some(key);
            }
        });
        let press = cx.listener(move |view, press: &MouseDownEvent, window, cx| {
            if view.enabled && !window.default_prevented() {
                window.prevent_default();
                pressed.update(cx, |field, cx| {
                    let area = field.input_bounds();
                    let y = press.position.y.min(area.bottom() - px(1.0)).max(area.top() + px(1.0));
                    let (at, _) = field.index_for_mouse_position(point(press.position.x, y));
                    field.set_selected_range(at..at, cx);
                    field.focus(window, cx);
                });
            }
        });
        let around = div().flex_1().min_w_0().px(pt(TEXT_PAD.0)).py(pt(TEXT_PAD.1));
        around.cursor_text().capture_any_mouse_down(follow).on_mouse_down(MouseButton::Left, press).child(field)
    }

    /// Open the link of the block at `index` that is at `position`.
    fn follow_link(&mut self, index: usize, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(field) = self.field(index) else { return };
        let field = field.read(cx);
        let (at, _) = field.index_for_mouse_position(position);
        let place = field.value().char_indices().take_while(|(start, _)| *start < at).count();
        let text = rich(&self.blocks[index]);
        let around = text.link_around(place).or_else(|| text.link_around(place.checked_sub(1)?));
        if let Some((.., url)) = around.filter(|_| field.input_bounds().contains(&position)) {
            cx.stop_propagation();
            cx.emit(NoteBlocksEvent::OpenLink(url.to_string()));
        }
    }

    /// Who wrote a quoted message, and the way to it.
    fn source_line(&self, index: usize, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let block = &self.blocks[index];
        let link = block.source.clone().map(|source| {
            Press::new(("note-source", self.key(index)), SOURCE_LINK)
                .role(Role::Link)
                .enabled(self.enabled)
                .on_click(Some(Rc::new(cx.listener(move |_, _, _, cx| {
                    cx.emit(NoteBlocksEvent::OpenSource(source.clone()));
                }))))
                .render(window, cx)
                .text_color(pal.text_primary)
                .hover(|link| link.underline())
                .child(SOURCE_LINK)
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .max_w_full()
            .h(pt(SOURCE_LINE))
            .gap(pt(MARKER_GAP))
            .whitespace_nowrap()
            .role_text(TextRole::Caption)
            .child(icon(lucide::MESSAGE_SQUARE, SOURCE_ICON).text_color(pal.primary))
            .child(div().min_w_0().truncate().text_color(pal.text_secondary).child(sender(block).to_owned()))
            .children(link)
    }

    fn picture(
        &self,
        index: usize,
        page: f32,
        pal: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path = self.blocks[index].image.clone().unwrap_or_default();
        if let Some(image) = self.previews.get(&path) {
            let (width, height) = picture_size(image, page - stands_in(&self.blocks[index]));
            let picture = img(image.clone()).size_full().rounded(pt(8.0)).object_fit(ObjectFit::Fill);
            return Press::new(("note-picture", self.key(index)), "Xem lớn")
                .tooltip(Some("Xem lớn".into()))
                .enabled(self.enabled)
                .radius(8.0)
                .on_click(Some(Rc::new(cx.listener(move |_, _, _, cx| {
                    cx.emit(NoteBlocksEvent::OpenImage(path.clone()));
                }))))
                .render(window, cx)
                .w(pt(width))
                .h(pt(height))
                .child(picture)
                .into_any_element();
        }
        let gone = !self.edit.files.contains(&path);
        let text = if gone { "Ảnh đã bị gỡ khỏi ghi chú" } else { "Đang tải ảnh xem trước…" };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(4.0))
            .h(pt(NO_PICTURE))
            .px(pt(11.0))
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(8.0))
            .role_text(TextRole::Caption)
            .text_color(pal.text_muted)
            .child(icon(lucide::IMAGE, 16.0).mt(pt(2.0)))
            .child(text)
            .into_any_element()
    }

    /// "+" and the handle, left of the block under the pointer or with the text cursor.
    fn gutter(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (pal, key) = (palette(cx), self.key(index));
        let plus = Press::new(("note-block-plus", key), "Thêm khối bên dưới")
            .tooltip(Some("Thêm khối bên dưới".into()))
            .radius(4.0)
            .on_click(Some(Rc::new(cx.listener(move |view, _, window, cx| {
                if let Some(index) = view.place_of(key) {
                    view.apply(Op::InsertBelow { index, slash: true }, window, cx);
                }
            }))))
            .render(window, cx);
        let plus = gutter_look(plus, lucide::PLUS, &pal);
        let left = pt(stands_in(&self.blocks[index]));
        let tools = div().absolute().left(left).top(pt(2.0)).flex().gap(pt(1.0));
        tools.child(plus).child(self.handle(index, window, cx))
    }

    /// Where a menu under the text of a block starts.
    pub(super) fn under_text(&self, index: usize, page: f32) -> Div {
        let block = &self.blocks[index];
        let card = matches!(block.kind, BlockKind::Message | BlockKind::Callout | BlockKind::Code);
        let after = 2.0 * TEXT_PAD.0 + if card { CARD_PAD.0 } else { 0.0 };
        let left = page - text_width(block, page) - after;
        div().absolute().left(pt(left)).top(relative(1.0)).mt(pt(if card { 4.0 - CARD_PAD.1 } else { 4.0 }))
    }
}

/// Look of a button left of a block.
pub(super) fn gutter_look<E: Styled + ParentElement + InteractiveElement>(
    button: E,
    glyph: &'static str,
    pal: &Palette,
) -> E {
    let over = pal.bg_hover;
    button
        .w(pt(18.0))
        .h(pt(22.0))
        .justify_center()
        .text_color(pal.text_muted)
        .hover(move |style| style.bg(over))
        .child(icon(glyph, 14.0))
}

/// How many list items the one at `index` stands below in a row.
fn bullets_above(blocks: &[NoteBlock], index: usize) -> usize {
    let mut level = blocks[index].indent;
    let parents = blocks[..index].iter().rev().filter(|block| {
        let parent = block.indent < level;
        level = level.min(block.indent);
        parent
    });
    parents.take_while(|block| block.kind == BlockKind::Bullet).count()
}

/// Mark of a list item: a dot, a ring, then a square.
fn bullet(level: usize, pal: &Palette) -> Div {
    let mark = div().size(pt(5.0));
    match level % 3 {
        0 => mark.rounded(pt(2.5)).bg(pal.text_secondary),
        1 => mark.rounded(pt(2.5)).border(pt(1.0)).border_color(pal.text_secondary),
        _ => mark.bg(pal.text_secondary),
    }
}

/// Box of a to-do.
fn tick_mark(on: bool, pal: &Palette) -> Div {
    let mark = div().flex_none().size(pt(14.0)).rounded(pt(4.0)).bg(pal.bg_elevated);
    let mark = mark.border(pt(1.5)).border_color(pal.text_primary.opacity(0.6));
    let ink = pal.text_primary;
    let check = move |area: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let arm = pt_px(4.0, window);
        let at = |x: f32, y: f32| area.center() + point(arm * x, arm * y);
        line(&[at(-1.0, 0.0), at(0.0, 1.0), at(1.0, -1.0)], pt_px(1.0, window), ink, window);
    };
    mark.children(on.then(|| canvas(|_, _, _| (), check).size_full()))
}
