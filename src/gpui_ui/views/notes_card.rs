//! One note on the board: its text, what is known about it, and a toolbar that shows under the
//! pointer or with the focus.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, AppContext, Context, Div, Empty, Entity, Hsla, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::notes_text::{meta, paper_or_surface, preview, Ink};
use super::workspace::Workspace;
use crate::app_core::model::note_board::CardAction;
use crate::gpui_ui::components::button::Button;
use crate::gpui_ui::components::popup::popover;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::shortcuts::{NextThread, PreviousThread};
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, solid, transparent, Palette};
use crate::note_filter::{edited_caption, KeyStep};
use crate::personal_notes::{NoteColor, NoteView, PersonalNote};
use crate::ui_core::note_board::{self, card_name, deleted_text, PREVIEW_BLOCKS};
use crate::ui_core::type_scale::TextRole;
use crate::ui_core::{lucide, note_tree};

const TOOL: f32 = 26.0;
/// Height of a line of facts.
const FACT: f32 = 20.0;
/// How far the edit time stands above the middle of its row.
const EDITED_RISE: f32 = 2.0;
/// Most labels a card names.
const LABELS: usize = 3;

/// A note dragged to another place on the board.
pub(super) struct CarriedNote(pub i64);

/// Nothing follows the pointer: the card itself pales, as in egui.
impl Render for CarriedNote {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// How the pointer lights up something drawn in `ink`.
fn glow(ink: Hsla) -> Hsla {
    if ink.l > 0.5 {
        crate::gpui_ui::theme::white().opacity(28.0 / 255.0)
    } else {
        crate::gpui_ui::theme::shade(22)
    }
}

/// Round button of a card or of the page tree, in the ink around it.
pub(super) fn card_tool(
    id: impl Into<SharedString>,
    glyph: &'static str,
    hint: &'static str,
    ink: Hsla,
    on_click: ClickHandler,
    window: &mut Window,
    cx: &mut gpui::App,
) -> gpui::Stateful<Div> {
    let act: ClickHandler = Rc::new(move |event, window, cx| {
        cx.stop_propagation();
        on_click(event, window, cx);
    });
    let button = Press::new(id.into(), hint).tooltip(Some(hint.into())).radius(0.5 * TOOL).on_click(Some(act));
    let button = button.render(window, cx).size(pt(TOOL)).justify_center().text_color(ink);
    button.hover(move |style| style.bg(glow(ink))).child(icon(glyph, 14.0))
}

/// One disc for each color of a note.
pub(super) fn swatches(
    id: &str,
    chosen: NoteColor,
    pick: impl Fn(NoteColor) -> ClickHandler,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Div {
    let pal = palette(cx);
    let discs: Vec<_> = NoteColor::PICKER
        .into_iter()
        .map(|color| {
            let on = color == chosen;
            let ring = div().absolute().inset(pt(if on { -0.5 } else { 0.0 })).rounded(pt(12.5));
            let ring = ring.border(pt(if on { 2.0 } else { 1.0 }));
            let ring = ring.border_color(if on { pal.primary } else { transparent() });
            let ring =
                ring.group_hover("swatch", move |ring| if on { ring } else { ring.border_color(pal.text_muted) });
            let disc = div().size(pt(18.0)).rounded(pt(9.0)).bg(paper_or_surface(cx, color));
            Press::new(SharedString::from(format!("{id}-{color:?}")), color.name())
                .toggle(Role::RadioButton, on)
                .tooltip(Some(color.name().into()))
                .radius(12.0)
                .on_click(Some(pick(color)))
                .render(window, cx)
                .group("swatch")
                .justify_center()
                .size(pt(24.0))
                .child(disc.border(pt(1.0)).border_color(pal.border))
                .child(ring)
        })
        .collect();
    div().flex().flex_wrap().w(pt(7.0 * 30.0)).gap(pt(6.0)).children(discs)
}

impl Workspace {
    /// What a button or key on the card of `note` does.
    fn on_card(note: &PersonalNote, action: CardAction, cx: &Context<Self>) -> ClickHandler {
        let id = note.id;
        Self::on_click(cx, move |view, _, cx| view.card_asked(id, action, cx))
    }

    fn card_key(&mut self, id: Option<i64>, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        let moves = held.alt && !held.control && !held.shift && !held.platform;
        let action = match event.keystroke.key.as_str() {
            "left" if moves => CardAction::Move(KeyStep::Previous),
            "right" if moves => CardAction::Move(KeyStep::Next),
            "up" if moves => CardAction::Move(KeyStep::Up),
            "down" if moves => CardAction::Move(KeyStep::Down),
            "p" if !held.modified() => CardAction::Pin,
            "e" if !held.modified() => CardAction::Archive,
            "delete" if !held.modified() => CardAction::Trash,
            _ => return,
        };
        cx.stop_propagation();
        self.card_asked(id, action, cx);
    }

    /// The card of `note`, `sortable` when it can be dragged to another place.
    pub(super) fn note_card(
        &self,
        note: &PersonalNote,
        sortable: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = palette(cx);
        let ink = Ink::of(&pal, note.color);
        let (id, board) = (note.id.unwrap_or_default(), &self.notes.data.board);
        let view = board.narrow.view;
        let name = |part: &str| SharedString::from(format!("note-{part}-{id}"));

        let focus = window
            .use_keyed_state((gpui::ElementId::from(name("card")), "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let has_focus = focus.contains_focused(window, cx);
        let group = name("group");

        let title = Some(note.title.trim()).filter(|title| !title.is_empty()).map(|title| {
            let title = div().role_text(TextRole::Title).strong().child(written(note_board::preview(title, 100)));
            title.when(note.pinned, |title| title.mr(pt(18.0)))
        });
        let is_empty = title.is_none() && note.body.trim().is_empty() && note.checklist.is_empty();
        let empty = is_empty.then(|| div().role_text(TextRole::Body).text_color(ink.faint).child("Ghi chú trống"));
        let tick = |block| (view == NoteView::All).then(|| Self::on_card(note, CardAction::Check(block), cx));
        let blocks = preview(&note.content_blocks(), PREVIEW_BLOCKS, ink, tick, cx);
        let source = note.source.as_ref().map(|source| {
            let thread = self.data.threads.iter().find(|thread| thread.id == source.thread_id);
            let from = thread.map_or("hội thoại", |thread| thread.name.as_str());
            let line = div().role_text(TextRole::Caption).text_color(ink.faint);
            line.child(written(format!("Từ tin nhắn của {}", note_board::preview(from, 40))))
        });
        let tools = if view == NoteView::All {
            self.card_toolbar(note, ink, has_focus, &group, window, cx)
        } else {
            self.stored_card_buttons(note, view, ink, cx)
        };
        let words = div()
            .flex()
            .flex_col()
            .w_full()
            .gap(pt(6.0))
            .children(title)
            .children(empty)
            .children(blocks)
            .children(self.card_facts(note, ink, cx))
            .children(source)
            .child(tools);

        let hint = card_name(note);
        let hint = if sortable { format!("{hint} · Alt+mũi tên hoặc kéo để sắp xếp") } else { hint };
        let pin = note.pinned.then(|| {
            let corner = div().absolute().right(pt(15.0 - 6.5)).top(pt(15.0 - 6.5));
            corner.text_color(ink.soft).child(icon(lucide::PIN, 13.0))
        });
        let edge = if has_focus {
            pal.text_muted
        } else if note.color == NoteColor::Default {
            pal.border
        } else {
            pal.bg_app.blend(ink.ink.opacity(40.0 / 255.0))
        };
        let is_dragged = self.notes.dragging == Some(id) && cx.has_active_drag();
        let on_key = cx.listener(move |view, event: &KeyDownEvent, _, cx| view.card_key(Some(id), event, cx));
        let step =
            |step| cx.listener(move |view, (): &(), _, cx| view.card_asked(Some(id), CardAction::Move(step), cx));
        let (up, down) = (step(KeyStep::Up), step(KeyStep::Down));
        let card = Press::new(name("card"), hint)
            .radius(12.0)
            .on_click(Some(Self::on_card(note, CardAction::Open, cx)))
            .render(window, cx)
            .group(group)
            .items_start()
            .w_full()
            .px(pt(13.0))
            .py(pt(11.0))
            .bg(ink.paper)
            .text_color(ink.ink)
            .border(pt(1.0))
            .border_color(edge)
            .hover(|style| style.border_color(pal.text_muted))
            .when(is_dragged, |card| card.opacity(0.45))
            .when(view == NoteView::All, |card| card.on_key_down(on_key))
            .child(words)
            .children(pin);
        if view != NoteView::All {
            return card.into_any_element();
        }
        // Alt+up and Alt+down belong to the conversations elsewhere.
        let card = card
            .on_action(move |_: &PreviousThread, window, cx| up(&(), window, cx))
            .on_action(move |_: &NextThread, window, cx| down(&(), window, cx));
        if !sortable {
            return card.into_any_element();
        }
        self.sortable_card(card, note, id, pal, cx)
    }

    /// `card` with what drags it, and what lands on it.
    fn sortable_card(
        &self,
        card: gpui::Stateful<Div>,
        note: &PersonalNote,
        id: i64,
        pal: Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let view = cx.entity();
        let card = card.on_drag(CarriedNote(id), move |note, _, _, cx| {
            let id = note.0;
            view.update(cx, |view, cx| view.drag_note(id, cx));
            cx.new(|_| CarriedNote(id))
        });
        let (page, pinned) = (cx.entity(), note.pinned);
        let accepts = move |page: &Entity<Self>, carried: i64, cx: &gpui::App| {
            carried != id && page.read(cx).notes.data.board.is_pinned(carried) == Some(pinned)
        };
        let aim = page.clone();
        let frame = div().absolute().inset(pt(-2.0)).rounded(pt(14.0)).border(pt(2.0)).border_color(transparent());
        let frame = frame
            .drag_over::<CarriedNote>(move |style, carried, _, cx| {
                if accepts(&aim, carried.0, cx) {
                    style.border_color(pal.primary)
                } else {
                    style
                }
            })
            .on_drop(cx.listener(move |view, carried: &CarriedNote, _, cx| view.place_note(carried.0, id, cx)));
        div().relative().w_full().child(card).child(frame).into_any_element()
    }

    /// Reminder, files, subpages and labels.
    fn card_facts(&self, note: &PersonalNote, ink: Ink, _: &Context<Self>) -> Option<Div> {
        let board = &self.notes.data.board;
        let labels = self.label_catalog().iter().filter(|label| note.label_ids.contains(&label.id));
        let labels: Vec<_> = labels.collect();
        let mut facts: Vec<Div> = Vec::new();
        let meta = |glyph, text: String| meta(glyph, text, ink.soft).h(pt(FACT));
        facts.extend(board.reminder_text(note).map(|text| meta(lucide::BELL, text)));
        if !note.attachments.is_empty() {
            facts.push(meta(lucide::PAPERCLIP, note.attachments.len().to_string()));
        }
        let subpages = note.id.map_or(0, |id| note_tree::children(&board.notes, id).len());
        if subpages > 0 {
            facts.push(meta(lucide::FILE_TEXT, format!("{subpages} trang con")));
        }
        let caption =
            |ink| div().flex().flex_none().items_center().h(pt(FACT)).role_text(TextRole::Caption).text_color(ink);
        facts.extend(labels.iter().take(LABELS).map(|label| {
            let dot = div().flex_none().mr(pt(4.0)).size(pt(8.0)).rounded(pt(4.0)).bg(solid(label.color));
            caption(ink.soft).child(dot).child(div().child(written(note_board::preview(&label.name, 24))))
        }));
        if labels.len() > LABELS {
            facts.push(caption(ink.faint).child(format!("+{}", labels.len() - LABELS)));
        }
        (!facts.is_empty()).then(|| div().flex().flex_wrap().gap_x(pt(10.0)).gap_y(pt(6.0)).children(facts))
    }

    /// When the note was edited, and Màu · Ghim · Lưu trữ · Xóa.
    fn card_toolbar(
        &self,
        note: &PersonalNote,
        ink: Ink,
        shown: bool,
        group: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = note.id.unwrap_or_default();
        let name = |part: &str| SharedString::from(format!("note-{part}-{id}"));
        let mut tool = |part: &str, glyph, hint, action| {
            let act = Self::on_card(note, action, cx);
            card_tool(name(part), glyph, hint, ink.soft, act, window, cx)
        };
        let trash = tool("trash", lucide::TRASH_2, "Chuyển vào thùng rác (Delete)", CardAction::Trash);
        let archive = tool("archive", lucide::ARCHIVE, "Lưu trữ (E)", CardAction::Archive);
        let (glyph, hint) = if note.pinned { (lucide::PIN_OFF, "Bỏ ghim (P)") } else { (lucide::PIN, "Ghim (P)") };
        let pin = tool("pin", glyph, hint, CardAction::Pin);
        let (view, color) = (cx.entity(), note.color);
        let trigger = PaletteTool { id: name("palette"), ink: ink.soft, open: false };
        let colors = popover(name("colors"), trigger, 220.0, move |close, window, cx| {
            let pick = |picked: NoteColor| -> ClickHandler {
                let (view, close) = (view.clone(), close.clone());
                Rc::new(move |_, window, cx| {
                    close(window, cx);
                    if picked != color {
                        view.update(cx, |view, cx| view.card_asked(Some(id), CardAction::Color(picked), cx));
                    }
                })
            };
            let discs = swatches(&format!("note-color-{id}"), color, pick, window, cx);
            vec![discs.into_any_element()]
        });
        let edited = edited_caption(note.updated_at_ms, chrono::Local::now()).unwrap_or_default();
        let edited = div()
            .relative()
            .top(pt(-EDITED_RISE))
            .flex_1()
            .min_w_0()
            .truncate()
            .role_text(TextRole::Caption)
            .text_color(ink.faint)
            .child(edited);
        let open = window.use_keyed_state((gpui::ElementId::from(name("colors")), "open"), cx, |_, _| false);
        let shown = shown || *open.read(cx);
        let colors = colors.on_open_change(move |now, _, cx| open.update(cx, |open, _| *open = *now));
        let tools = div().flex().flex_none().gap(pt(2.0)).child(colors).child(pin).child(archive).child(trash);
        let tools =
            tools.when(!shown, |tools| tools.opacity(0.0).group_hover(group.clone(), |tools| tools.opacity(1.0)));
        div().flex().items_center().w_full().h(pt(TOOL)).gap(pt(2.0)).child(edited).child(tools)
    }

    /// What can be done with a card in the archive or the trash.
    fn stored_card_buttons(&self, note: &PersonalNote, view: NoteView, ink: Ink, cx: &Context<Self>) -> Div {
        let id = note.id.unwrap_or_default();
        let name = |part: &str| SharedString::from(format!("note-{part}-{id}"));
        let act = |action| {
            let act = Self::on_card(note, action, cx);
            move |event: &gpui::ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                cx.stop_propagation();
                act(event, window, cx);
            }
        };
        let row = div().flex().flex_wrap().items_center().gap(pt(6.0));
        if view == NoteView::Archive {
            let back = Button::secondary(name("unarchive"), "Bỏ lưu trữ").on_click(act(CardAction::Unarchive));
            return row.child(back);
        }
        let deleted = deleted_text(note)
            .map(|text| div().relative().top(pt(-5.0)).role_text(TextRole::Caption).text_color(ink.faint).child(text));
        let restore = Button::secondary(name("restore"), "Khôi phục").on_click(act(CardAction::Restore));
        row.children(deleted)
            .child(restore)
            .child(DeleteForever { id: name("delete"), on_click: Rc::new(act(CardAction::Delete)) })
    }
}

/// "Đổi màu" of a card.
#[derive(IntoElement)]
struct PaletteTool {
    id: SharedString,
    ink: Hsla,
    open: bool,
}

impl gpui_component::Selectable for PaletteTool {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl gpui::RenderOnce for PaletteTool {
    fn render(self, window: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
        let hint = "Đổi màu";
        let button = Press::new(self.id, hint).tooltip((!self.open).then(|| hint.into())).radius(0.5 * TOOL);
        let button = button.render(window, cx).size(pt(TOOL)).justify_center().text_color(self.ink);
        let light = glow(self.ink);
        button.hover(move |style| style.bg(light)).child(icon(lucide::PALETTE, 14.0))
    }
}

/// "Xóa vĩnh viễn…" of a card in the trash.
#[derive(IntoElement)]
struct DeleteForever {
    id: SharedString,
    on_click: ClickHandler,
}

impl gpui::RenderOnce for DeleteForever {
    fn render(self, window: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
        let text = "Xóa vĩnh viễn…";
        let button = Press::new(self.id, text).on_click(Some(self.on_click)).render(window, cx);
        button.h(pt(30.0)).role_text(TextRole::Label).text_color(palette(cx).danger_text).child(text)
    }
}
