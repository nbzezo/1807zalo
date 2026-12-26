//! Notion-style block editor for personal notes, and the block preview on board cards.
//!
//! Each block is one borderless text field. Enter is a line break inside the block (in lists
//! and headings it starts the next one); new blocks come from the "+" and "Thêm khối" buttons
//! or Ctrl+Enter. Backspace at a block's start turns it back into text or joins it to the
//! block above, "/" opens the block menu and
//! Markdown prefixes (`# `, `- `, `[] `, `> `, ...) change the block kind as they are typed. What
//! each of them does to the blocks is in [`crate::ui_core::note_block_edit`].

use std::sync::Arc;

use super::*;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{Galley, Modifiers};
use crate::note_blocks::{self, BlockKind, NoteBlock};
use crate::ui_core::note_block_edit::{kind_icon, kind_role, placeholder, BlockEdit, CardPreview, Op};

/// Room left of each block for its "+" and drag-handle buttons.
const GUTTER: f32 = 40.0;
/// Width of the bullet, number or checkbox column.
const MARKER_WIDTH: f32 = 22.0;
/// Inner margin of each block's text field.
const FIELD_MARGIN: Margin = Margin { left: 2, right: 2, top: 3, bottom: 3 };
/// Width of the "/" menu.
const SLASH_WIDTH: f32 = 260.0;
/// Widest an image block is drawn.
const IMAGE_MAX_WIDTH: f32 = 520.0;

/// Weight of text that is semi-bold (`strong`) or not.
fn weight_of(strong: bool) -> Weight {
    if strong { Weight::SemiBold } else { Weight::Regular }
}

/// How [`mark_job`] lays text out.
#[derive(Clone, Copy)]
pub(super) struct MarkStyle {
    pub role: TextRole,
    pub weight: Weight,
    pub color: Color32,
    pub faint: Color32,
    pub code_bg: Color32,
    /// Show the `**`, `*`, `~~` and `` ` `` characters (faint) instead of hiding them.
    pub show_markers: bool,
    /// Strike the whole text (a ticked to-do).
    pub done: bool,
}

/// Inline marks of `text` as a layout: markers faint (or hidden), bold, italic, struck and
/// code runs styled.
pub(super) fn mark_job(text: &str, style: MarkStyle) -> LayoutJob {
    let MarkStyle { role, weight, color, faint, code_bg, show_markers, done } = style;
    let mut job = LayoutJob::default();
    let base = role_font_weighted(role, weight);
    let bold = role_font_weighted(role, Weight::SemiBold);
    let mono = mono_font(role);
    if role == TextRole::Mono {
        job.append(text, 0.0, TextFormat { font_id: base, color, ..Default::default() });
        return job;
    }
    for span in note_blocks::inline_spans(text) {
        if span.marker && !show_markers {
            continue;
        }
        let marks = span.marks;
        let ink = if span.marker || done { faint } else { color };
        let format = TextFormat {
            font_id: if marks.code { mono.clone() } else if marks.bold { bold.clone() } else { base.clone() },
            color: ink,
            italics: marks.italic,
            strikethrough: if marks.strike || done { Stroke::new(1.0_f32, ink) } else { Stroke::NONE },
            background: if marks.code && !span.marker { code_bg } else { Color32::TRANSPARENT },
            ..Default::default()
        };
        job.append(&text[span.range], 0.0, format);
    }
    job
}

/// Whether the pointer is over a window, popup or menu rather than the page itself.
fn pointer_over_floating_layer(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.pointer.interact_pos())
        .and_then(|pos| ctx.layer_id_at(pos))
        .is_some_and(|layer| layer.order != egui::Order::Background)
}

/// Sorted char selection of text field `id`, or the end of `text` when it has none.
fn selection(ctx: &egui::Context, id: Id, text: &str) -> (usize, usize) {
    let end = text.chars().count();
    egui::TextEdit::load_state(ctx, id)
        .and_then(|state| state.cursor.char_range())
        .map_or((end, end), |range| {
            let (a, b) = (range.primary.index.0.min(end), range.secondary.index.0.min(end));
            (a.min(b), a.max(b))
        })
}

/// Put the cursor of text field `id` at `from..to` (char indices).
fn set_selection(ctx: &egui::Context, id: Id, from: usize, to: usize) {
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(from), CCursor::new(to))));
    state.store(ctx, id);
}

/// A small icon button painted in the gutter without taking layout space.
fn gutter_button(ui: &mut egui::Ui, pal: &ThemePalette, rect: Rect, id: Id, icon: &str, tooltip: &str) -> egui::Response {
    let response = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tooltip);
    if response.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(4), pal.bg_hover);
    }
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon, icon_font(14.0), pal.text_muted);
    response
}

/// Draw and edit `blocks`. Keeps at least one block. `images` are the previews of the attached
/// images, by path.
pub(super) fn block_editor(ui: &mut egui::Ui, pal: &ThemePalette, blocks: &mut Vec<NoteBlock>, state: &mut BlockEdit, images: &HashMap<String, TextureHandle>, salt: Id) {
    if blocks.is_empty() {
        blocks.push(NoteBlock::default());
    }
    let ctx = ui.ctx().clone();
    let numbers = note_blocks::numbering(blocks);
    let count = blocks.len();
    let mut op: Option<Op> = None;
    let mut focused_any = false;
    ui.spacing_mut().item_spacing.y = 2.0;
    for index in 0..count {
        let id = salt.with(("block", index));
        let block = &mut blocks[index];
        let focused = ui.memory(|memory| memory.has_focus(id));
        focused_any |= focused;
        if focused {
            state.current = Some(index);
        }
        if focused && state.slash.is_some_and(|open| open != index) {
            state.slash = None;
        }
        let slash_open = state.slash_open(index, block);
        if focused && op.is_none() {
            op = block_keys(ui, &ctx, id, index, block, state, slash_open);
        }
        if let Some((target, cursor)) = state.focus {
            if target == index && block.kind.has_text() {
                let end = block.text.chars().count();
                let at = cursor.unwrap_or(end).min(end);
                set_selection(&ctx, id, at, at);
            }
        }
        let backdrop = ui.painter().add(egui::Shape::Noop);
        let row = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(GUTTER);
            if block.kind == BlockKind::Image {
                ui.vertical(|ui| {
                    if image_view(ui, pal, block, state, images) {
                        state.open_image = block.image.clone();
                    }
                    block_body(ui, pal, block, id, numbers[index], count == 1, focused)
                })
                .inner
            } else {
                block_body(ui, pal, block, id, numbers[index], count == 1, focused)
            }
        });
        let (field, toggled, open) = row.inner;
        if let Some((paper, _)) = super::personal_notes::note_paper(pal, block.color) {
            let area = Rect::from_min_max(Pos2::new(row.response.rect.left() + GUTTER - 4.0, row.response.rect.top()), row.response.rect.right_bottom());
            ui.painter().set(backdrop, egui::Shape::rect_filled(area, CornerRadius::same(6), paper));
        }
        if open {
            state.open_source = block.source.clone();
        }
        let row_rect = row.response.rect;
        if state.scroll_to == Some(index) {
            ui.scroll_to_rect(row_rect, Some(egui::Align::TOP));
            state.scroll_to = None;
        }
        if let Some(field) = &field {
            if state.focus.is_some_and(|(target, _)| target == index) {
                field.request_focus();
                state.focus = None;
            }
            if field.changed() {
                if let Some(typed) = state.typed(block, index, op.is_some()) {
                    op = Some(typed);
                }
            }
            if state.slash_open(index, block) {
                if let Some(kind) = slash_menu(ui, pal, salt, field, &block.text[1..], state) {
                    op = Some(Op::Slash(index, kind));
                }
            }
        } else if state.focus.is_some_and(|(target, _)| target == index) {
            state.focus = None;
        }
        if toggled {
            ui.ctx().request_repaint();
        }
        let menu_id = salt.with(("block_menu", index));
        let menu_open = egui::Popup::is_id_open(ui.ctx(), menu_id);
        if ui.rect_contains_pointer(row_rect.expand2(Vec2::new(0.0, 1.0))) || focused || menu_open {
            let top = row_rect.top() + 2.0;
            let plus = Rect::from_min_size(Pos2::new(row_rect.left(), top), Vec2::new(18.0, 22.0));
            let grip = Rect::from_min_size(Pos2::new(row_rect.left() + 19.0, top), Vec2::new(18.0, 22.0));
            if gutter_button(ui, pal, plus, salt.with(("block_plus", index)), lucide::PLUS, "Thêm khối bên dưới").clicked() {
                op = Some(Op::InsertBelow { index, slash: true });
            }
            let handle = gutter_button(ui, pal, grip, salt.with(("block_grip", index)), lucide::GRIP_VERTICAL, "Tùy chọn khối");
            if handle.clicked() {
                egui::Popup::toggle_id(ui.ctx(), menu_id);
            }
            controls::popup_below_widget(ui, menu_id, &handle, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                ui.set_min_width(220.0);
                if let Some(chosen) = block_menu(ui, pal, index, count, (blocks_kind(block), block.color)) {
                    op = Some(chosen);
                }
            });
        }
    }
    ui.horizontal(|ui| {
        ui.add_space(GUTTER);
        if controls::text_button(ui, pal, Some(lucide::PLUS), "Thêm khối", true).on_hover_text("Tạo khối mới ở cuối (Ctrl+Enter: khối mới ngay tại con trỏ)").clicked() {
            op = Some(Op::Append);
        }
    });
    if !focused_any && state.slash.is_some() && ui.input(|input| input.pointer.any_click()) && !pointer_over_floating_layer(&ctx) {
        state.slash = None;
    }
    if let Some(op) = op {
        state.apply(blocks, op);
        ctx.request_repaint();
    }
}

/// The picture of an image block: its preview, or a placeholder while it loads or once the
/// file was taken off the note. Returns true when the picture was clicked.
fn image_view(ui: &mut egui::Ui, pal: &ThemePalette, block: &NoteBlock, state: &BlockEdit, images: &HashMap<String, TextureHandle>) -> bool {
    let path = block.image.as_deref().unwrap_or_default();
    if let Some(texture) = images.get(path) {
        let width = ui.available_width().min(IMAGE_MAX_WIDTH);
        let response = ui.add(egui::Image::new(texture).max_width(width).corner_radius(CornerRadius::same(8)).sense(Sense::click()));
        return response.on_hover_cursor(CursorIcon::ZoomIn).on_hover_text("Xem lớn").clicked();
    }
    let gone = !state.files.contains(path);
    let text = if gone { "Ảnh đã bị gỡ khỏi ghi chú" } else { "Đang tải ảnh xem trước…" };
    egui::Frame::new().stroke(Stroke::new(1.0_f32, pal.border)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(12)).stroke_inside().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(lucide::IMAGE).font(icon_font(16.0)).color(pal.text_muted));
            ui.label(egui::RichText::new(text).role(TextRole::Caption).color(pal.text_muted));
        });
    });
    false
}

/// The kind of a block (helper so the menu closure does not borrow the block).
fn blocks_kind(block: &NoteBlock) -> BlockKind {
    block.kind
}

/// Keys a focused block handles before its text field sees them.
fn block_keys(ui: &mut egui::Ui, ctx: &egui::Context, id: Id, index: usize, block: &mut NoteBlock, state: &mut BlockEdit, slash_open: bool) -> Option<Op> {
    if block.kind != BlockKind::Code {
        let pasted = ui.input_mut(|input| {
            let at = input.events.iter().position(|event| matches!(event, egui::Event::Paste(text) if text.trim_matches(['\r', '\n']).contains('\n')))?;
            match input.events.remove(at) {
                egui::Event::Paste(text) => Some(text),
                _ => None,
            }
        });
        if let Some(text) = pasted {
            let (from, to) = selection(ctx, id, &block.text);
            return Some(Op::Paste { index, from, to, text });
        }
    }
    let shift = ui.input(|input| input.modifiers.shift);
    if slash_open {
        let query = &block.text[1..];
        let (up, down, enter, escape) = ui.input_mut(|input| {
            (
                input.consume_key(Modifiers::NONE, Key::ArrowUp),
                input.consume_key(Modifiers::NONE, Key::ArrowDown),
                !shift && input.consume_key(Modifiers::NONE, Key::Enter),
                input.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        state.slash_step(isize::from(down) - isize::from(up), note_blocks::slash_matches(query).len());
        if escape {
            state.slash = None;
        }
        if enter {
            return state.slash_choice(query).map(|kind| Op::Slash(index, kind));
        }
        return None;
    }
    let (from, to) = selection(ctx, id, &block.text);
    let end = block.text.chars().count();
    let marks = [(Key::B, "**"), (Key::I, "*"), (Key::E, "`")];
    let toggled = ui.input_mut(|input| {
        if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::X) {
            return Some("~~");
        }
        marks.iter().find(|(key, _)| input.consume_key(Modifiers::COMMAND, *key)).map(|(_, marker)| *marker)
    });
    if let Some(marker) = toggled {
        if block.kind != BlockKind::Code {
            let (text, start, stop) = note_blocks::toggle_mark(&block.text, from, to, marker);
            block.text = text;
            set_selection(ctx, id, start, stop);
        }
        return None;
    }
    let moved = ui.input_mut(|input| {
        if input.consume_key(Modifiers::ALT | Modifiers::SHIFT, Key::ArrowUp) {
            Some(-1)
        } else if input.consume_key(Modifiers::ALT | Modifiers::SHIFT, Key::ArrowDown) {
            Some(1)
        } else {
            None
        }
    });
    if let Some(step) = moved {
        return Some(Op::Move(index, step));
    }
    let enter_splits = block.kind.enter_splits() && !shift;
    let split = ui.input_mut(|input| {
        input.consume_key(Modifiers::COMMAND, Key::Enter) || (enter_splits && input.consume_key(Modifiers::NONE, Key::Enter))
    });
    if split {
        return Some(Op::Split { index, from, to });
    }
    let plain = ui.input(|input| !input.modifiers.any());
    if plain && from == 0 && to == 0 && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Backspace)) {
        return Some(if block.kind == BlockKind::Text { Op::MergeUp(index) } else { Op::DropKind(index) });
    }
    if plain && from == 0 && to == 0 && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowUp)) {
        return Some(Op::FocusPrev(index));
    }
    if plain && from == end && to == end && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown)) {
        return Some(Op::FocusNext(index));
    }
    None
}

/// The block itself: its marker column and text field (or the divider line). Returns the
/// text field and whether a to-do box was ticked.
fn block_body(ui: &mut egui::Ui, pal: &ThemePalette, block: &mut NoteBlock, id: Id, number: Option<usize>, only: bool, focused: bool) -> (Option<egui::Response>, bool, bool) {
    let (role, strong) = kind_role(block.kind);
    let weight = weight_of(strong);
    let line = type_scale::line_height(role);
    let mut toggled = false;
    let mut quote_bar = None;
    match block.kind {
        BlockKind::Divider => {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::hover());
            ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0_f32, pal.border));
            return (None, false, false);
        }
        BlockKind::Bullet => {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(MARKER_WIDTH, line + FIELD_MARGIN.topf() * 2.0), Sense::hover());
            ui.painter().circle_filled(Pos2::new(rect.center().x, rect.top() + FIELD_MARGIN.topf() + line * 0.5), 2.5, pal.text_secondary);
        }
        BlockKind::Numbered => {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(MARKER_WIDTH, line + FIELD_MARGIN.topf() * 2.0), Sense::hover());
            let at = Pos2::new(rect.right() - 2.0, rect.top() + FIELD_MARGIN.topf() + line * 0.5);
            ui.painter().text(at, egui::Align2::RIGHT_CENTER, format!("{}.", number.unwrap_or(1)), role_font_weighted(role, weight), pal.text_secondary);
        }
        BlockKind::Todo => {
            ui.allocate_ui(Vec2::new(MARKER_WIDTH, line + FIELD_MARGIN.topf() * 2.0), |ui| {
                toggled = outlined_checkbox(ui, &mut block.checked, "").named("Hoàn thành").changed();
            });
        }
        BlockKind::Quote => {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(10.0, line + FIELD_MARGIN.topf() * 2.0), Sense::hover());
            quote_bar = Some((ui.painter().add(egui::Shape::Noop), rect));
        }
        _ => {}
    }
    let hint = placeholder(block, only, focused);
    let done = block.kind == BlockKind::Todo && block.checked;
    let (ink, faint, code_bg) = (pal.text_primary, pal.text_muted, pal.code_bg);
    let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| -> Arc<Galley> {
        let mut job = mark_job(text.as_str(), MarkStyle { role, weight, color: ink, faint, code_bg, show_markers: true, done });
        job.wrap.max_width = wrap;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let field = |ui: &mut egui::Ui, text: &mut String, layouter: &mut dyn FnMut(&egui::Ui, &dyn egui::TextBuffer, f32) -> Arc<Galley>| {
        ui.add(
            egui::TextEdit::multiline(text)
                .id(id)
                .frame(plain_text_frame(FIELD_MARGIN))
                .desired_rows(1)
                .hint_text(hint)
                .desired_width(ui.available_width())
                .layouter(layouter),
        )
        .named("Khối ghi chú")
    };
    let mut open = false;
    let response = match block.kind {
        BlockKind::Message => egui::Frame::new()
            .stroke(Stroke::new(1.0_f32, pal.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(8, 6))
            .stroke_inside()
            .show(ui, |ui| {
                // The row around the block is horizontal; the text goes below the sender.
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(egui::RichText::new(lucide::MESSAGE_SQUARE).font(icon_font(13.0)).color(pal.primary));
                        let name = block.source.as_ref().map_or("Tin nhắn Zalo", |source| source.display_name.as_str());
                        ui.label(egui::RichText::new(name).role(TextRole::Caption).color(pal.text_secondary));
                        if block.source.is_some() {
                            open = ui.link(egui::RichText::new("Mở tin gốc").role(TextRole::Caption)).clicked();
                        }
                    });
                    field(ui, &mut block.text, &mut layouter)
                })
                .inner
            })
            .inner,
        BlockKind::Callout | BlockKind::Code => {
            let fill = if block.kind == BlockKind::Code { pal.code_bg } else { pal.bg_hover };
            egui::Frame::new()
                .fill(fill)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        if block.kind == BlockKind::Callout {
                            ui.label(egui::RichText::new(lucide::INFO).font(icon_font(16.0)).color(pal.primary));
                        }
                        field(ui, &mut block.text, &mut layouter)
                    })
                    .inner
                })
                .inner
        }
        _ => field(ui, &mut block.text, &mut layouter),
    };
    if let Some((shape, rect)) = quote_bar {
        // The bar runs along every line of the quote, so it is drawn once the text is laid out.
        let height = response.rect.height().max(rect.height()) - 4.0;
        let bar = Rect::from_min_size(rect.left_top() + Vec2::new(2.0, 2.0), Vec2::new(3.0, height));
        ui.painter().set(shape, egui::Shape::rect_filled(bar, CornerRadius::same(2), pal.text_muted));
    }
    (Some(response), toggled, open)
}

/// The "/" menu under a block; returns the kind picked by click.
fn slash_menu(ui: &mut egui::Ui, pal: &ThemePalette, salt: Id, field: &egui::Response, query: &str, state: &mut BlockEdit) -> Option<BlockKind> {
    let matches = note_blocks::slash_matches(query);
    state.slash_pick = state.slash_pick.min(matches.len().saturating_sub(1));
    let mut picked = None;
    egui::Area::new(salt.with("slash_menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(field.rect.left_bottom() + Vec2::new(0.0, 4.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(SLASH_WIDTH);
                ui.label(egui::RichText::new("Chèn khối").font(role_font_weighted(TextRole::Caption, Weight::SemiBold)).color(pal.text_muted));
                if matches.is_empty() {
                    ui.label(egui::RichText::new("Không có loại khối phù hợp").font(role_font_weighted(TextRole::Label, Weight::Regular)).color(pal.text_muted));
                }
                for (position, kind) in matches.iter().enumerate() {
                    let background = ui.painter().add(egui::Shape::Noop);
                    let hint = kind.hint();
                    let item = controls::menu_item(ui, pal, kind_icon(*kind), kind.name(), (!hint.is_empty()).then_some(hint), true, false);
                    if position == state.slash_pick {
                        ui.painter().set(background, egui::Shape::rect_filled(item.rect, CornerRadius::same(6), pal.bg_selected));
                    }
                    if item.hovered() {
                        state.slash_pick = position;
                    }
                    if item.clicked() {
                        picked = Some(*kind);
                    }
                }
                ui.label(egui::RichText::new("↑↓ chọn · Enter chèn · Esc đóng").font(role_font_weighted(TextRole::Caption, Weight::Regular)).color(pal.text_muted));
            });
        });
    picked
}

/// The block's handle menu: change kind, move, duplicate, delete.
fn block_menu(ui: &mut egui::Ui, pal: &ThemePalette, index: usize, count: usize, (current, current_color): (BlockKind, crate::personal_notes::NoteColor)) -> Option<Op> {
    let mut op = None;
    ui.label(egui::RichText::new("Chuyển thành").font(role_font_weighted(TextRole::Caption, Weight::SemiBold)).color(pal.text_muted));
    for kind in BlockKind::ALL {
        let icon = if kind == current { Some(lucide::CHECK) } else { kind_icon(kind) };
        if controls::menu_item(ui, pal, icon, kind.name(), None, true, false).clicked() && kind != current {
            op = Some(Op::Convert(index, kind));
        }
    }
    ui.separator();
    ui.label(egui::RichText::new("Màu nền").font(role_font_weighted(TextRole::Caption, Weight::SemiBold)).color(pal.text_muted));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(4.0);
        for color in crate::personal_notes::NoteColor::PICKER {
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
            let fill = super::personal_notes::note_paper(pal, color).map_or(pal.bg_elevated, |(paper, _)| paper);
            let stroke = if color == current_color { Stroke::new(2.0_f32, pal.primary) } else { Stroke::new(1.0_f32, pal.border) };
            ui.painter().circle(rect.center(), 8.0, fill, stroke);
            if response.on_hover_text(color.name()).clicked() {
                op = Some(Op::Color(index, color));
            }
        }
    });
    ui.separator();
    if controls::menu_item(ui, pal, Some(lucide::CHEVRON_UP), "Lên trên", Some("Alt+Shift+↑"), index > 0, false).clicked() {
        op = Some(Op::Move(index, -1));
    }
    if controls::menu_item(ui, pal, Some(lucide::CHEVRON_DOWN), "Xuống dưới", Some("Alt+Shift+↓"), index + 1 < count, false).clicked() {
        op = Some(Op::Move(index, 1));
    }
    if controls::menu_item(ui, pal, Some(lucide::COPY), "Nhân bản", None, true, false).clicked() {
        op = Some(Op::Duplicate(index));
    }
    if controls::menu_item(ui, pal, Some(lucide::TRASH_2), "Xóa khối", None, true, true).clicked() {
        op = Some(Op::Remove(index));
    }
    op
}

/// Inks of a card preview.
#[derive(Clone, Copy)]
pub(super) struct PreviewInk {
    pub ink: Color32,
    pub soft: Color32,
    pub faint: Color32,
    pub paper: Color32,
    pub code_bg: Color32,
}

/// Read-only preview of the first blocks on a board card. Returns each to-do box with its
/// block index, so a click there ticks it instead of opening the note.
pub(super) fn block_preview(ui: &mut egui::Ui, blocks: &[NoteBlock], colors: PreviewInk, max_blocks: usize) -> Vec<(Rect, usize)> {
    let mut boxes = Vec::new();
    let card = CardPreview::of(blocks, max_blocks);
    for row in &card.rows {
        let (role, weight, done) = (row.role, weight_of(row.strong), row.checked);
        let job = |wrap: f32| {
            let mut job = mark_job(&row.text, MarkStyle { role, weight, color: colors.ink, faint: colors.faint, code_bg: colors.code_bg, show_markers: false, done });
            job.wrap.max_width = wrap;
            job.wrap.max_rows = row.max_lines;
            job
        };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            match row.kind {
                BlockKind::Divider => {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
                    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0_f32, colors.faint));
                    return;
                }
                BlockKind::Bullet => {
                    ui.label(egui::RichText::new("•").font(role_font_weighted(role, weight)).color(colors.soft));
                }
                BlockKind::Numbered => {
                    ui.label(egui::RichText::new(format!("{}.", row.number)).font(role_font_weighted(role, weight)).color(colors.soft));
                }
                BlockKind::Todo => {
                    let size = type_scale::line_height(role);
                    let (cell, _) = ui.allocate_exact_size(Vec2::new(14.0, size), Sense::hover());
                    let rect = Rect::from_center_size(cell.center(), Vec2::splat(12.0));
                    if row.checked {
                        ui.painter().rect_filled(rect, CornerRadius::same(4), colors.faint);
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, lucide::CHECK, icon_font(10.0), colors.paper);
                    } else {
                        ui.painter().rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.2_f32, colors.soft), egui::StrokeKind::Middle);
                    }
                    boxes.push((cell.expand(3.0), row.block));
                }
                BlockKind::Message => {
                    ui.label(egui::RichText::new(lucide::MESSAGE_SQUARE).font(icon_font(12.0)).color(colors.soft));
                }
                BlockKind::Image => {
                    ui.label(egui::RichText::new(lucide::IMAGE).font(icon_font(12.0)).color(colors.soft));
                }
                BlockKind::Quote => {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(3.0, type_scale::line_height(role)), Sense::hover());
                    ui.painter().rect_filled(rect, CornerRadius::same(2), colors.faint);
                }
                _ => {}
            }
            let wrap = ui.available_width();
            ui.add(egui::Label::new(job(wrap)).wrap());
        });
    }
    if card.hidden_todos > 0 {
        ui.label(egui::RichText::new(format!("+{} mục", card.hidden_todos)).font(role_font_weighted(TextRole::Caption, Weight::Regular)).color(colors.faint));
    }
    boxes
}
