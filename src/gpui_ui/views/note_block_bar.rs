//! The bar over the selected text of a note: its kind, its marks and its link.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    anchored, deferred, div, px, relative, Anchor, AppContext, Context, Div, Entity, InteractiveElement, IntoElement,
    ParentElement, SharedString, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::note_block_menus::{Menu, Panel};
use super::note_blocks::{NoteBlocks, NoteBlocksEvent};
use crate::gpui_ui::components::button::TextButton;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::popup::{surface, MENU_PRIORITY, POPOVER_PAD};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, pt_px, Palette};
use crate::note_blocks::BlockKind;
use crate::note_rich::web_address;
use crate::ui_core::lucide;
use crate::ui_core::note_block_edit::rich;
use crate::ui_core::type_scale::TextRole;

/// Room between the bar and the text.
const AWAY: f32 = 6.0;
const BUTTON: f32 = 32.0;
const ADDRESS_WIDTH: f32 = 260.0;

/// The address of the letters `from..to` of a block is being typed.
pub(super) struct LinkEdit {
    pub key: u64,
    from: usize,
    to: usize,
    input: Entity<InputState>,
    /// What is wrong with it.
    problem: Option<&'static str>,
    _typed: Subscription,
}

fn byte_at(text: &str, place: usize) -> usize {
    text.char_indices().nth(place).map_or(text.len(), |(at, _)| at)
}

fn card(pal: &Palette, window: &Window) -> Div {
    div()
        .occlude()
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .relative()
        .flex()
        .items_center()
        .p(pt(4.0))
        .bg(pal.bg_elevated)
        .border(pt(1.0))
        .border_color(pal.border)
        .rounded(pt(10.0))
        .shadow(popup_shadow(pal, window))
        .role_text(TextRole::Body)
        .text_color(pal.text_primary)
        .whitespace_nowrap()
}

fn separator(pal: &Palette) -> Div {
    div().flex_none().w(pt(1.0)).h(pt(20.0)).mx(pt(4.0)).bg(pal.border)
}

type Act = Rc<dyn Fn(&mut NoteBlocks, &mut Window, &mut Context<NoteBlocks>)>;

impl NoteBlocks {
    /// The bar of the block at `index`, if it has one now, for the element with its text.
    pub(super) fn format_bar(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let key = self.key(index);
        if !self.enabled || self.pressed || self.blocks[index].kind == BlockKind::Code {
            return None;
        }
        let state = self.field(index)?.read(cx);
        let value = state.value();
        let editing = self.link.as_ref().filter(|link| link.key == key);
        let (range, bar) = if let Some(link) = editing {
            (byte_at(&value, link.from)..byte_at(&value, link.to), Bar::Address)
        } else if self.focused_block() != Some(index) || state.is_composing() || self.choosing(index) {
            return None;
        } else {
            let range = state.selected_range();
            if !range.is_empty() {
                (range, Bar::Marks)
            } else {
                let place = value.char_indices().take_while(|(at, _)| *at < range.start).count();
                let text = rich(&self.blocks[index]);
                let (from, to, url) = text.link_around(place).filter(|(from, ..)| *from < place)?;
                (byte_at(&value, from)..byte_at(&value, to), Bar::Link(from, to, url.to_string()))
            }
        };
        let (area, origin) = (state.range_to_bounds(&range)?, state.input_bounds().origin);
        let view = self.scroll().bounds();
        if view.size.height > px(0.0) && (area.bottom() <= view.top() || area.top() >= view.bottom()) {
            return None;
        }
        let lines = area.size.height / state.line_height()?;
        let left = if lines > 1.5 { px(0.0) } else { area.left() - origin.x };
        let above = matches!(bar, Bar::Marks);
        let away = pt_px(AWAY, window);
        let top = if above { area.top() - origin.y - away } else { area.bottom() - origin.y + away };
        let bar = match bar {
            Bar::Marks => self.marks_bar(index, window, cx),
            Bar::Address => self.address_bar(window, cx)?,
            Bar::Link(from, to, url) => self.link_bar((from, to), url, window, cx),
        };
        let popup = anchored().snap_to_window_with_margin(pt_px(4.0, window)).child(bar);
        let popup = if above { popup.anchor(Anchor::BottomLeft) } else { popup };
        Some(div().absolute().left(left).top(top).child(deferred(popup).with_priority(MENU_PRIORITY)))
    }

    fn bar_button(
        id: &'static str,
        name: &'static str,
        keys: &'static str,
        on: bool,
        act: Act,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let pal = palette(cx);
        let tip = if keys.is_empty() { name.to_owned() } else { format!("{name} ({keys})") };
        let press = Press::new(id, name)
            .tooltip(Some(SharedString::from(tip)))
            .on_click(Some(Rc::new(cx.listener(move |view, _, window, cx| act(view, window, cx)))));
        let over = pal.bg_hover;
        press
            .render(window, cx)
            .h(pt(BUTTON))
            .min_w(pt(BUTTON))
            .px(pt(8.0))
            .gap(pt(4.0))
            .justify_center()
            .when(on, |el| el.bg(pal.bg_selected).text_color(pal.primary_text))
            .hover(move |style| style.bg(over))
    }

    fn marks_bar(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (pal, key) = (palette(cx), self.key(index));
        let block = &self.blocks[index];
        let text = rich(block);
        let selected = self.field(index).map_or((0, 0), |field| Self::selected(field, cx));
        let mark = |id, name, keys, marker: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            let act: Act = Rc::new(move |view, window, cx| view.mark(marker, window, cx));
            Self::bar_button(id, name, keys, text.all_have(selected.0, selected.1, marker), act, window, cx)
        };
        let menu = |panel: Panel| -> Act {
            Rc::new(move |view, _, cx| {
                let menu = Menu { key, panel, in_bar: true };
                view.menu = (view.menu != Some(menu)).then_some(menu);
                cx.notify();
            })
        };
        let kind = Self::bar_button("note-bar-kind", "Chuyển thành", "", false, menu(Panel::Kinds), window, cx)
            .child(block.kind.name())
            .child(icon(lucide::CHEVRON_DOWN, 13.0).text_color(pal.text_muted));
        let bold = mark("note-bar-bold", "Chữ đậm", "Ctrl+B", "**", window, cx).child(div().strong().child("B"));
        let italic = mark("note-bar-italic", "Chữ nghiêng", "Ctrl+I", "*", window, cx).child(div().italic().child("I"));
        let strike = mark("note-bar-strike", "Gạch ngang", "Ctrl+Shift+X", "~~", window, cx);
        let strike = strike.child(div().line_through().child("S"));
        let code = mark("note-bar-code", "Mã", "Ctrl+E", "`", window, cx).child(icon(lucide::CODE, 15.0));
        let linked = text.link_around(selected.0).is_some();
        let link: Act = Rc::new(move |view, window, cx| view.edit_link(selected, window, cx));
        let link = Self::bar_button("note-bar-link", "Liên kết", "", linked, link, window, cx)
            .child(icon(lucide::LINK, 15.0))
            .child("Liên kết");
        let more = Self::bar_button("note-bar-more", "Tùy chọn khối", "", false, menu(Panel::Main), window, cx)
            .child(icon(lucide::ELLIPSIS, 15.0));
        let open = self.menu.filter(|menu| menu.key == key && menu.in_bar).map(|menu| {
            let rows = surface(POPOVER_PAD, window, cx)
                .occlude()
                .on_any_mouse_down(|_, window, _| window.prevent_default())
                .child(self.panel(menu, window, cx));
            let popup = anchored().snap_to_window_with_margin(pt_px(4.0, window)).child(rows);
            let under = div().absolute().top(relative(1.0)).mt(pt(4.0));
            let under = if menu.panel == Panel::Kinds { under.left_0() } else { under.right(pt(BUTTON)) };
            under.child(deferred(popup).with_priority(MENU_PRIORITY + 1))
        });
        card(&pal, window)
            .child(kind)
            .child(separator(&pal))
            .children([bold, italic, strike, code, link])
            .child(separator(&pal))
            .child(more)
            .children(open)
    }

    /// Where the link under the text cursor leads, and what to do with it.
    fn link_bar(&self, letters: (usize, usize), url: String, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let address = div().max_w(pt(ADDRESS_WIDTH)).truncate().px(pt(8.0)).text_color(pal.text_secondary);
        let address = address.child(url.clone());
        let open: Act = Rc::new(move |_, _, cx| cx.emit(NoteBlocksEvent::OpenLink(url.clone())));
        let open = Self::bar_button("note-link-open", "Mở liên kết", "Ctrl+bấm", false, open, window, cx).child("Mở");
        let edit: Act = Rc::new(move |view, window, cx| view.edit_link(letters, window, cx));
        let edit = Self::bar_button("note-link-edit", "Sửa liên kết", "", false, edit, window, cx).child("Sửa");
        let remove: Act = Rc::new(move |view, _, cx| {
            if let Some(index) = view.focused_block() {
                view.style_text(index, letters, |rich| rich.link(letters.0, letters.1, None), cx);
            }
        });
        let remove = Self::bar_button("note-link-remove", "Gỡ liên kết", "", false, remove, window, cx).child("Gỡ");
        card(&pal, window).child(address).child(separator(&pal)).children([open, edit, remove])
    }

    fn address_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let (pal, link) = (palette(cx), self.link.as_ref()?);
        let done = TextButton::new("note-link-done", None, "Áp dụng")
            .on_click(cx.listener(|view, _, window, cx| view.finish_link(window, cx)));
        let line =
            div().flex().items_center().gap(pt(6.0)).child(TextField::new(&link.input, "Địa chỉ liên kết").tight());
        let line = line.child(done.into_any_element());
        let problem = link.problem.map(|why| {
            div().px(pt(4.0)).pt(pt(4.0)).role_text(TextRole::Caption).text_color(pal.danger_text).child(why)
        });
        let card = card(&pal, window).w(pt(ADDRESS_WIDTH + 90.0)).flex_col().items_start();
        Some(card.child(line.w_full()).children(problem))
    }

    /// Ask for the address of the letters `from..to` of the block with the text cursor.
    fn edit_link(&mut self, (from, to): (usize, usize), window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.focused_block() else { return };
        let text = rich(&self.blocks[index]);
        let known = text.style(from).and_then(|style| style.url.clone());
        let input = cx.new(|cx| {
            let known = known.map(|url| url.to_string()).unwrap_or_default();
            InputState::new(window, cx).placeholder("Dán hoặc gõ địa chỉ").default_value(known)
        });
        let typed = cx.subscribe_in(&input, window, |view, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => view.finish_link(window, cx),
            InputEvent::Change => {
                if let Some(link) = &mut view.link {
                    link.problem = None;
                }
                cx.notify();
            }
            InputEvent::Blur => {
                view.link = None;
                cx.notify();
            }
            InputEvent::Focus => {}
        });
        self.menu = None;
        self.link =
            Some(LinkEdit { key: self.key(index), from, to, input: input.clone(), problem: None, _typed: typed });
        window.defer(cx, move |window, cx| input.update(cx, |input, cx| input.focus(window, cx)));
        cx.notify();
    }

    fn finish_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = &self.link else { return };
        let (from, to, typed) = (link.from, link.to, link.input.read(cx).value());
        let address = web_address(&typed);
        let index = self.place_of(link.key);
        let problem = match (index, address) {
            (Some(_), None) if !typed.trim().is_empty() => Some("Địa chỉ chưa đúng, ví dụ: example.com"),
            (Some(index), address) => {
                let done = self.style_text(index, (from, to), |rich| rich.link(from, to, address.as_deref()), cx);
                (!done).then_some("Không gắn được liên kết vào đoạn chữ này")
            }
            (None, _) => None,
        };
        match (&mut self.link, problem) {
            (Some(link), Some(_)) => link.problem = problem,
            _ => self.close_link(window, cx),
        }
        cx.notify();
    }

    /// Back to the text.
    pub(super) fn close_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = self.link.take() else { return };
        let field = self.place_of(link.key).and_then(|index| self.field(index)).cloned();
        if let Some(field) = field {
            field.update(cx, |field, cx| field.focus(window, cx));
        }
        cx.notify();
    }
}

enum Bar {
    Marks,
    Address,
    /// The letters of a link and where it leads.
    Link(usize, usize, String),
}
