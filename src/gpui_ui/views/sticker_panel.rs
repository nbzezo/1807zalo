//! Look of the sticker panel and of the stickers suggested while typing.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, deferred, div, img, point, px, AnyElement, App, Context, Deferred, Div, ElementId, Entity,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ObjectFit, ParentElement, ScrollHandle, SharedString,
    Stateful, StatefulInteractiveElement, Styled, StyledImage, Window,
};
use gpui_component::input::{Escape, Input, InputState};

use super::composer_view::FLOAT_PRIORITY;
use super::workspace::Workspace;
use crate::app_core::model::stickers::{is_featured, preset_tab, store_picture, Pack, StickerTab};
use crate::chat::StickerItem;
use crate::gpui_ui::components::paint::{expand_icon, spinner, SPINNER};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::fonts;
use crate::gpui_ui::pictures::{fitted, Shown};
use crate::gpui_ui::scrolling;
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{
    palette, pt, pt_px, soft_tint, sticker_shadow, transparent, view_edges, view_size, Palette,
};
use crate::text_norm::truncate_chars;
use crate::ui_core::lucide;
use crate::ui_core::message_text::sticker_address;
use crate::ui_core::sticker_panel::{
    emoji_grid, store_grid, StickerPanel, EMOJI_CATEGORIES, NOTHING_FOUND, NO_PACK_FOUND, PACK_FAILED, PACK_LOADING,
    SEARCHING, SEARCH_HINT, STORE_FAILED, STORE_HINT, STORE_LOADING, SUGGESTED_HINT,
};
use crate::ui_core::type_scale::{self, TextRole};

/// Time in which the panel rises into its place, and how far it rises.
const RISE_SECS: f32 = 0.14;
const RISE: f32 = 10.0;
/// Room inside the panel beside what its tabs show.
const SIDE: f32 = 12.0;
/// Side of the pictures of packs in the bar at the bottom, and how far its arrows move it.
const DOCK_TILE: f32 = 34.0;
const DOCK_STEP: f32 = 140.0;
const EMOJI: f32 = 21.0;
const EMOJI_HOVERED: f32 = 23.0;
/// Height of the suggested stickers, and the side of one.
const STRIP: f32 = 76.0;
const STRIP_CELL: f32 = 62.0;
const STRIP_SPINNER: f32 = 13.0;

/// Line of text in the middle, below `top` points of space.
fn note(top: f32, text: &'static str, pal: &Palette) -> Div {
    let text = div().role_text(TextRole::Label).text_color(pal.text_muted).text_center().child(text);
    div().flex().flex_col().items_center().w_full().pt(pt(top)).child(text)
}

fn loading(id: &'static str, text: &'static str, pal: &Palette) -> Div {
    let turning = spinner(id, SPINNER, pal.text_primary);
    div().w_full().pt(pt(48.0)).flex().flex_col().items_center().child(turning).child(note(6.0, text, pal))
}

/// Say that something did not load, over a button to try again.
fn failed(
    text: &'static str,
    retry: &'static str,
    click: ClickHandler,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let pal = palette(cx);
    let button = Press::new("sticker-retry", retry).radius(8.0).on_click(Some(click)).render(window, cx);
    let button = button
        .mt(pt(8.0))
        .h(pt(28.0))
        .px(pt(10.0))
        .gap(pt(4.0))
        .bg(pal.bg_input)
        .border(pt(1.0))
        .border_color(pal.border)
        .role_text(TextRole::Label)
        .text_color(pal.text_primary)
        .hover(|style| style.bg(pal.bg_hover))
        .child(icon(lucide::REFRESH, type_scale::size(TextRole::Label)))
        .child(retry);
    note(40.0, text, &pal).child(button)
}

/// Square button with an icon that is only filled under the pointer.
fn quiet(
    id: &'static str,
    name: &'static str,
    face: Div,
    click: ClickHandler,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let pal = palette(cx);
    Press::new(id, name)
        .tooltip(Some(name.into()))
        .on_click(Some(click))
        .render(window, cx)
        .justify_center()
        .text_color(pal.text_muted)
        .hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
        .child(face)
}

/// Text field with a magnifier, and a button to empty it.
fn field(
    state: &Entity<InputState>,
    hint: &'static str,
    clear_name: &'static str,
    clear: ClickHandler,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let pal = palette(cx);
    let filled = !state.read(cx).value().is_empty();
    // egui writes the hint larger than the text.
    let role = if filled { TextRole::Label } else { TextRole::Body };
    let line = type_scale::size(TextRole::Body) * fonts::line_ratio();
    let input = Input::new(state).appearance(false).aria_label(hint);
    let input = Styled::h(input, pt(line)).p(pt(0.0)).role_text(role);
    let clear = filled.then(|| {
        let button = quiet("sticker-search-clear", clear_name, icon(lucide::X, 11.5), clear, window, cx);
        button.size(pt(18.0)).rounded(pt(9.0))
    });
    let (state, composing) = (state.clone(), Rc::new(Cell::new(false)));
    let ends = composing.clone();
    div()
        .capture_action(move |_: &Escape, _, cx| composing.set(state.read(cx).is_composing()))
        .on_action(move |_: &Escape, _, cx| {
            if !ends.take() {
                cx.propagate();
            }
        })
        .flex()
        .flex_none()
        .items_center()
        .gap(pt(6.0))
        .h(pt(30.0))
        .px(pt(8.0))
        .rounded(pt(8.0))
        .bg(pal.bg_input)
        .border(pt(1.0))
        .border_color(pal.border)
        .text_color(pal.text_primary)
        .child(div().w(pt(14.0)).text_color(pal.text_muted).child(icon(lucide::SEARCH, 13.0)))
        .child(div().flex_1().min_w_0().pl(pt(4.0)).child(input))
        .children(clear)
}

/// A sticker as large as fits into a square of `side` points, a bit larger under the pointer.
fn sticker(shown: Shown, side: f32, hovered: f32, group: &'static str) -> Option<AnyElement> {
    let Shown::Ready(image) = shown else { return None };
    let image = img(image).size(pt(side)).object_fit(ObjectFit::Contain);
    Some(image.group_hover(group, |style| style.size(pt(hovered))).into_any_element())
}

impl Workspace {
    /// Remembers where the message box is, for the panel over it.
    pub(super) fn mark_box(&self, cx: &Context<Self>) -> impl IntoElement {
        let (corner, view) = (self.stickers.corner.clone(), cx.weak_entity());
        let is_open = self.stickers.model.open;
        let place = canvas(
            move |bounds, window, cx| {
                let unit = pt_px(1.0, window);
                let at = (bounds.left() / unit, bounds.top() / unit);
                if corner.replace(at) != at && is_open {
                    window.defer(cx, move |_, cx| {
                        let _ = view.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, (), _, _| (),
        );
        place.absolute().inset_0()
    }

    /// Remembers where the button is that opens the panel.
    pub(super) fn mark_sticker_button(&self) -> impl IntoElement {
        let button = self.stickers.button.clone();
        canvas(move |bounds, _, _| button.set(bounds), |_, (), _, _| ()).absolute().inset_0()
    }

    /// The panel with stickers, emoji and the store, over the message box.
    pub(super) fn sticker_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Deferred> {
        let settings = self.settings.read(cx);
        let lasts = if settings.animations_enabled { RISE_SECS / settings.normalized_animation_speed() } else { 0.0 };
        let open = self.stickers.model.open;
        let risen = self.stickers.slide.progress(open, lasts, cx.background_executor().now());
        if risen != if open { 1.0 } else { 0.0 } {
            window.request_animation_frame();
        }
        if !open && risen <= 0.01 {
            return None;
        }
        self.sync_sticker_fields(window, cx);
        let pal = palette(cx);
        let (left, top, ..) = view_edges(window);
        let corner = self.stickers.corner.get();
        let (x, y) = (corner.0 - left, corner.1 - top);
        let panel = StickerPanel::fit(view_size(window), (x, y), self.stickers.model.expanded);
        let inner = panel.width - 2.0 * SIDE;
        let (body, dock) = match self.stickers.model.tab {
            StickerTab::Store => (self.sticker_store(&panel, inner, window, cx), None),
            StickerTab::Emoji => (self.emoji_tab(&panel, inner, window, cx), None),
            tab => (self.sticker_tab(tab, &panel, window, cx), Some(self.sticker_dock(tab, window, cx))),
        };
        let body = body.flex().flex_col().flex_1().min_h_0().px(pt(SIDE - 1.0)).py(pt(8.0));
        let leave = cx.listener(|view, event: &MouseDownEvent, _, cx| {
            let on_button = view.stickers.button.get().contains(&event.position);
            if event.button == MouseButton::Left && view.stickers.model.open && !on_button {
                view.close_stickers(cx);
            }
        });
        let line = div().flex_none().w_full().h(pt(1.0)).bg(pal.border);
        let frame = div()
            .id("sticker-panel")
            .occlude()
            .on_mouse_down_out(leave)
            .absolute()
            .left(pt(panel.left - x - 1.0))
            .top(pt(panel.top - y - 1.0 + (1.0 - risen) * RISE))
            .w(pt(panel.width))
            .h(pt(panel.height))
            .flex()
            .flex_col()
            .rounded(pt(12.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .shadow(sticker_shadow(&pal, window))
            .child(self.sticker_header(window, cx))
            .child(line)
            .child(body)
            .children(dock);
        Some(deferred(frame).with_priority(FLOAT_PRIORITY))
    }

    fn sticker_header(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let model = &self.stickers.model;
        let pal = palette(cx);
        let store = match model.store.len() {
            0 => "Kho nhãn".to_owned(),
            count => format!("Kho ({count})"),
        };
        let on_stickers = !matches!(model.tab, StickerTab::Store | StickerTab::Emoji);
        let tabs = [
            ("sticker-tab", lucide::SPARKLES, "Sticker".to_owned(), on_stickers, StickerTab::Popular),
            ("emoji-tab", lucide::SMILE, "Emoji".to_owned(), model.tab == StickerTab::Emoji, StickerTab::Emoji),
            ("store-tab", lucide::STORE, store, model.tab == StickerTab::Store, StickerTab::Store),
        ];
        let tabs = tabs.map(|(id, glyph, name, active, tab)| {
            let click = Self::on_click(cx, move |view, _, cx| {
                if !active {
                    view.open_sticker_tab(tab, cx);
                }
            });
            let button = Press::new(id, name.clone()).radius(8.0).on_click(Some(click)).render(window, cx);
            button
                .h(pt(28.0))
                .px(pt(10.0))
                .gap(pt(4.0))
                .role_text(TextRole::Label)
                .text_color(if active { pal.primary } else { pal.text_secondary })
                .bg(if active { pal.bg_selected } else { transparent() })
                .child(icon(glyph, type_scale::size(TextRole::Label)))
                .child(div().whitespace_nowrap().child(name))
        });
        let expanded = model.expanded;
        let grow = Self::on_click(cx, |view, _, cx| {
            view.stickers.model.expanded = !view.stickers.model.expanded;
            cx.notify();
        });
        let grow_name = if expanded { "Thu gọn khung nhãn dán" } else { "Mở rộng khung nhãn dán" };
        let grow = quiet("sticker-expand", grow_name, expand_icon(expanded), grow, window, cx);
        let close = Self::on_click(cx, |view, _, cx| {
            view.close_stickers(cx);
            view.focus_box(cx);
        });
        let close = quiet("sticker-close", "Đóng (Esc)", icon(lucide::X, 13.5), close, window, cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(4.0))
            .px(pt(SIDE - 1.0))
            .pt(pt(6.0))
            .pb(pt(7.0))
            .children(tabs)
            .child(div().flex_1())
            .child(grow.size(pt(26.0)))
            .child(close.size(pt(26.0)))
    }

    /// Search and stickers of one pack.
    fn sticker_tab(
        &mut self,
        tab: StickerTab,
        panel: &StickerPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pal = palette(cx);
        let clear = Self::on_click(cx, |view, _, cx| view.sticker_query_typed(String::new(), cx));
        let search = field(&self.stickers.search.clone(), SEARCH_HINT, "Xóa từ khóa tìm kiếm", clear, window, cx);
        let body = div().child(search);
        let model = &self.stickers.model;
        if tab == StickerTab::Search {
            return match &model.results[..] {
                _ if model.searching => body.child(loading("sticker-searching", SEARCHING, &pal).mt(pt(6.0))),
                [] => body.child(note(48.0, NOTHING_FOUND, &pal).mt(pt(6.0))),
                items => {
                    let items = items.to_vec();
                    body.child(self.sticker_grid(tab, items, panel, window, cx).mt(pt(6.0)))
                }
            };
        }
        let (name, items, is_loading) = match tab {
            StickerTab::Pack(pack) => match model.pack(pack) {
                Pack::Ready(items) => (model.pack_name(pack), items.to_vec(), false),
                Pack::Loading => (model.pack_name(pack), Vec::new(), true),
                Pack::Failed => (model.pack_name(pack), Vec::new(), false),
            },
            _ => preset_tab(tab).map(|(name, items)| (name.to_owned(), items, false)).unwrap_or_default(),
        };
        let body = body.child(self.pack_head(tab, name, items.len(), window, cx).mt(pt(6.0)));
        if !items.is_empty() {
            return body.child(self.sticker_grid(tab, items, panel, window, cx).mt(pt(3.0)));
        }
        if is_loading {
            return body.child(loading("pack-loading", PACK_LOADING, &pal));
        }
        let retry = Self::on_click(cx, move |view, _, cx| {
            if let StickerTab::Pack(pack) = tab {
                view.stickers.model.retry_pack(pack);
                cx.notify();
            }
        });
        body.child(failed(PACK_FAILED, "Thử tải lại", retry, window, cx))
    }

    /// Name of a pack, how many stickers it has, and a button to take it out of the bar.
    fn pack_head(
        &self,
        tab: StickerTab,
        name: String,
        count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pal = palette(cx);
        let count = (count > 0).then(|| {
            let badge = div().px(pt(6.0)).py(pt(2.0)).rounded(pt(6.0)).bg(pal.bg_input_track);
            badge.role_text(TextRole::Caption).text_color(pal.text_muted).child(count.to_string())
        });
        let removable = match tab {
            StickerTab::Pack(pack) if !is_featured(pack) => Some(pack),
            _ => None,
        };
        let remove = removable.map(|pack| {
            let click = Self::on_click(cx, move |view, _, cx| {
                view.stickers.model.remove_pack(pack);
                cx.notify();
            });
            Press::new("pack-remove", "Xoá")
                .tooltip(Some("Gỡ bộ nhãn khỏi thanh nhanh".into()))
                .on_click(Some(click))
                .render(window, cx)
                .h(pt(28.0))
                .px(pt(10.0))
                .gap(pt(4.0))
                .bg(soft_tint(&pal, pal.danger))
                .role_text(TextRole::Label)
                .text_color(pal.danger)
                .child(icon(lucide::TRASH_2, type_scale::size(TextRole::Label)))
                .child("Xoá")
        });
        let name = div().min_w_0().truncate().role_text(TextRole::Label).text_color(pal.text_primary).child(name);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(6.0))
            .h(pt(22.0))
            .child(name)
            .children(count)
            .child(div().flex_1())
            .children(remove)
    }

    fn tab_scroll(&mut self, tab: StickerTab, part: usize) -> ScrollHandle {
        self.stickers.scrolls.entry((tab, part)).or_default().clone()
    }

    /// Rows of equal cells that scroll in the rest of the panel.
    fn scrolled_grid(
        &mut self,
        (tab, part): (StickerTab, usize),
        (cols, gap): (usize, f32),
        cells: Vec<Stateful<Div>>,
        window: &Window,
        cx: &App,
    ) -> Div {
        let scroll = self.tab_scroll(tab, part);
        let mut rows = Vec::with_capacity(cells.len().div_ceil(cols));
        let mut cells = cells.into_iter().peekable();
        while cells.peek().is_some() {
            rows.push(div().flex().flex_none().gap(pt(gap)).children(cells.by_ref().take(cols)));
        }
        let grid = div()
            .id("sticker-grid")
            .flex()
            .flex_col()
            .size_full()
            .gap(pt(gap))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .children(rows);
        div().relative().flex_1().min_h_0().w_full().child(grid).child(scrolling::bar(&scroll, window, cx))
    }

    fn sticker_grid(
        &mut self,
        tab: StickerTab,
        items: Vec<StickerItem>,
        panel: &StickerPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pal = palette(cx);
        let side = panel.cell;
        let cells = items.into_iter().enumerate().map(|(place, item)| {
            let (key, url) = sticker_address(item.cate_id, item.sticker_id);
            let face =
                sticker(fitted(key, &url, side, window, cx), (side - 8.0).max(24.0), (side - 4.0).max(24.0), "sticker");
            let face = face.unwrap_or_else(|| {
                div().size(pt(side - 16.0)).rounded(pt(8.0)).bg(pal.bg_input_track).into_any_element()
            });
            let name = SharedString::from(item.label.clone());
            let click = Self::on_click(cx, move |view, _, cx| view.pick_sticker(&item, cx));
            let cell = Press::new(("sticker", place), name.clone()).radius(8.0).tooltip(Some(name));
            let cell = cell.on_click(Some(click)).render(window, cx).group("sticker").size(pt(side)).justify_center();
            cell.hover(|style| style.bg(pal.bg_hover)).child(face)
        });
        let cells = cells.collect();
        self.scrolled_grid((tab, 0), (panel.cols, panel.gap), cells, window, cx)
    }

    fn sticker_store(&mut self, panel: &StickerPanel, inner: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let clear = Self::on_click(cx, |view, _, cx| {
            view.stickers.model.store_filter.clear();
            cx.notify();
        });
        let filter = field(&self.stickers.store_filter.clone(), STORE_HINT, "Xóa từ khóa tìm kiếm", clear, window, cx);
        let fetch = Self::on_click(cx, |view, _, cx| {
            view.stickers.model.fetch_store();
            cx.notify();
        });
        let reload = "Tải lại kho nhãn dán";
        let reload = Press::new("store-reload", reload)
            .radius(8.0)
            .tooltip(Some(reload.into()))
            .on_click(Some(Rc::clone(&fetch)))
            .render(window, cx)
            .size(pt(28.0))
            .justify_center()
            .bg(pal.bg_input)
            .border(pt(1.0))
            .border_color(pal.border)
            .text_color(pal.text_secondary)
            .hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
            .child(icon(lucide::REFRESH, 13.5));
        let top = div().flex().flex_none().items_center().gap(pt(6.0)).mb(pt(8.0));
        let body = div().child(top.child(filter.flex_1().min_w_0()).child(reload));
        if self.stickers.model.store.is_empty() {
            return if self.stickers.model.store_loading {
                body.child(loading("store-loading", STORE_LOADING, &pal))
            } else {
                body.child(failed(STORE_FAILED, "Thử tải lại kho", fetch, window, cx))
            };
        }
        let packs = self.stickers.model.shown_store();
        if packs.is_empty() {
            return body.child(note(40.0, NO_PACK_FOUND, &pal));
        }
        let gap = 8.0;
        let (cols, width) = store_grid(panel.width, inner, gap);
        let cells = packs.into_iter().enumerate().map(|(place, pack)| {
            let (key, url) = store_picture(&pack);
            let shown = if url.is_empty() { Shown::Missing } else { fitted(key, &url, 40.0, window, cx) };
            let face = sticker(shown, 40.0, 40.0, "pack").unwrap_or_else(|| {
                let empty = div().size_full().flex().items_center().justify_center().rounded(pt(6.0));
                let empty = empty.bg(pal.bg_input_track).text_color(pal.text_muted);
                empty.child(icon(lucide::SMILE, 16.0)).into_any_element()
            });
            let (action, ink) = if self.stickers.model.is_pinned(pack.id) {
                ("Mở", pal.text_secondary)
            } else {
                ("+ Thêm", pal.primary)
            };
            let (id, name) = (pack.id, pack.name.clone());
            let click = Self::on_click(cx, move |view, _, cx| {
                view.stickers.model.open_pack(id, name.clone());
                cx.notify();
            });
            let name = SharedString::from(pack.name);
            let count = format!("{} nhãn dán", pack.total_image);
            let words = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(pt(4.0))
                .child(div().truncate().role_text(TextRole::Label).text_color(pal.text_primary).child(name.clone()))
                .child(div().role_text(TextRole::Caption).text_color(pal.text_muted).child(count));
            Press::new(("pack", place), name.clone())
                .radius(8.0)
                .tooltip(Some(name))
                .on_click(Some(click))
                .render(window, cx)
                .w(pt(width))
                .h(pt(56.0))
                .gap(pt(8.0))
                .pl(pt(7.0))
                .pr(pt(9.0))
                .bg(pal.bg_input)
                .border(pt(1.0))
                .border_color(pal.border)
                .hover(|style| style.bg(pal.bg_hover).border_color(pal.primary))
                .child(div().flex_none().size(pt(40.0)).child(face))
                .child(words)
                .child(div().flex_none().role_text(TextRole::Caption).text_color(ink).child(action))
        });
        let cells = cells.collect();
        body.child(self.scrolled_grid((StickerTab::Store, 0), (cols, gap), cells, window, cx))
    }

    fn emoji_tab(&mut self, panel: &StickerPanel, inner: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let shown = self.stickers.model.emoji_category.min(EMOJI_CATEGORIES.len() - 1);
        let groups: Vec<_> = EMOJI_CATEGORIES
            .iter()
            .enumerate()
            .map(|(place, (name, _))| {
                let click = Self::on_click(cx, move |view, _, cx| {
                    view.stickers.model.emoji_category = place;
                    cx.notify();
                });
                let picked = place == shown;
                let pill = Press::new(("emoji-group", place), *name).radius(8.0).on_click(Some(click));
                pill.render(window, cx)
                    .h(pt(28.0))
                    .px(pt(10.0))
                    .role_text(TextRole::Label)
                    .whitespace_nowrap()
                    .text_color(if picked { pal.primary_text } else { pal.text_secondary })
                    .bg(if picked { pal.bg_selected } else { pal.bg_input_track })
                    .child(*name)
            })
            .collect();
        let groups = div().id("emoji-groups").flex().flex_none().gap(pt(5.0)).overflow_x_scroll().children(groups);
        let gap = 4.0;
        let (cols, side) = emoji_grid(panel.width, inner, gap);
        let cells = EMOJI_CATEGORIES[shown].1.iter().enumerate().map(|(place, emoji)| {
            let click = Self::on_click(cx, move |view, _, cx| view.pick_emoji(emoji, cx));
            let cell = Press::new(("emoji", place), *emoji).radius(8.0).on_click(Some(click)).render(window, cx);
            cell.size(pt(side))
                .justify_center()
                .sized_text(EMOJI)
                .text_color(pal.text_primary)
                .hover(|style| style.bg(pal.bg_hover).text_size(pt(EMOJI_HOVERED)))
                .child(written(*emoji))
        });
        let cells = cells.collect();
        let grid = self.scrolled_grid((StickerTab::Emoji, shown), (cols, gap), cells, window, cx);
        div().child(groups).child(grid.mt(pt(6.0)))
    }

    /// Bar at the bottom with the packs.
    fn sticker_dock(&self, tab: StickerTab, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let tile = |id: ElementId, name: SharedString, to: StickerTab, window: &mut Window, cx: &mut Context<Self>| {
            let opened = name.to_string();
            let click = Self::on_click(cx, move |view, _, cx| {
                let model = &mut view.stickers.model;
                match to {
                    StickerTab::Pack(pack) => model.open_pack(pack, opened.clone()),
                    _ => model.open_tab(to),
                }
                cx.notify();
            });
            let tile = Press::new(id, name.clone()).radius(8.0).tooltip(Some(name)).on_click(Some(click));
            let tile = tile.render(window, cx).size(pt(DOCK_TILE)).justify_center();
            if tab == to {
                let ring =
                    div().absolute().inset(pt(-0.75)).rounded(pt(8.75)).border(pt(1.5)).border_color(pal.primary);
                tile.bg(pal.bg_selected).text_color(pal.primary).child(ring)
            } else {
                tile.text_color(pal.text_secondary).hover(|style| style.bg(pal.bg_hover))
            }
        };
        let face = |address: Option<(String, String)>, window: &mut Window, cx: &mut Context<Self>| {
            let shown = address.map_or(Shown::Missing, |(key, url)| fitted(key, &url, 26.0, window, cx));
            sticker(shown, 26.0, 26.0, "dock").unwrap_or_else(|| icon(lucide::SMILE, 15.0).into_any_element())
        };
        let popular = tile("dock-popular".into(), "Nhãn dán phổ biến".into(), StickerTab::Popular, window, cx);
        let popular = popular.child(icon(lucide::FLAME, 16.0));
        let onion = tile("dock-onion".into(), "Củ hành (30)".into(), StickerTab::Onion, window, cx);
        let mut packs = vec![onion.child(face(Some(sticker_address(0, 1)), window, cx))];
        for (pack, name) in self.stickers.model.pinned.clone() {
            let picture = face(self.stickers.model.pack_picture(pack), window, cx);
            packs
                .push(tile(("dock-pack", pack).into(), name.into(), StickerTab::Pack(pack), window, cx).child(picture));
        }
        let scroll = &self.stickers.dock_scroll;
        let packs = div()
            .id("sticker-dock")
            .flex()
            .flex_1()
            .min_w_0()
            .h(pt(DOCK_TILE + 2.0))
            .m(pt(-1.0))
            .p(pt(1.0))
            .gap(pt(4.0))
            .overflow_x_scroll()
            .track_scroll(scroll)
            .children(packs);
        let arrow = |id, name, glyph, step: f32, window: &mut Window, cx: &mut Context<Self>| {
            let scroll = scroll.clone();
            let click = Self::on_click(cx, move |_, window, cx| {
                let to = scroll.offset().x + pt_px(step, window);
                scroll.set_offset(point(to.clamp(-scroll.max_offset().x, px(0.0)), scroll.offset().y));
                cx.notify();
            });
            quiet(id, name, icon(glyph, 14.0), click, window, cx).w(pt(20.0)).h_full()
        };
        let store = tile("dock-store".into(), "Mở Kho Nhãn Dán Zalo".into(), StickerTab::Store, window, cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(4.0))
            .h(pt(45.0))
            .px(pt(9.0))
            .py(pt(5.0))
            .rounded_b(pt(11.0))
            .bg(pal.bg_sidebar)
            .border_t(pt(1.0))
            .border_color(pal.border)
            .child(popular)
            .child(arrow("dock-left", "Cuộn bộ nhãn sang trái", lucide::CHEVRON_LEFT, DOCK_STEP, window, cx))
            .child(packs)
            .child(arrow("dock-right", "Cuộn bộ nhãn sang phải", lucide::CHEVRON_RIGHT, -DOCK_STEP, window, cx))
            .child(store.child(icon(lucide::PLUS, 16.0)))
    }

    /// Stickers that fit the text being typed, over the whole message box.
    pub(super) fn sticker_strip(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        if !self.shows_strip() {
            return None;
        }
        let pal = palette(cx);
        let picked = self.compose.model.composer_sticker_selected;
        let cells: Vec<_> = self
            .stickers
            .suggested
            .iter()
            .enumerate()
            .map(|(place, item)| {
                let (key, url) = sticker_address(item.cate_id, item.sticker_id);
                let stepped = picked == Some(place);
                let face =
                    sticker(fitted(key, &url, 58.0, window, cx), if stepped { 58.0 } else { 54.0 }, 58.0, "suggested");
                let face = face.unwrap_or_else(|| {
                    let name = truncate_chars(&item.label, 8).into_owned();
                    let name = div().role_text(TextRole::Caption).text_color(pal.text_muted).child(name);
                    let waiting = div().size(pt(STRIP_CELL - 12.0)).flex().items_center().justify_center();
                    waiting.rounded(pt(8.0)).bg(pal.bg_elevated).whitespace_nowrap().child(name).into_any_element()
                });
                let item = item.clone();
                let click = Self::on_click(cx, move |view, _, cx| view.send_suggested(&item, cx));
                let ring = div().absolute().inset(pt(-0.65)).rounded(pt(10.65)).border(pt(1.3));
                let ring = if stepped {
                    ring.border_color(pal.primary)
                } else {
                    let ring = ring.border_color(transparent());
                    ring.group_hover("suggested", |style| style.border_color(pal.primary))
                };
                Press::new(("suggested", place), item_name(&self.stickers.suggested[place]))
                    .radius(10.0)
                    .tooltip(Some(SUGGESTED_HINT.into()))
                    .on_click(Some(click))
                    .render(window, cx)
                    .group("suggested")
                    .size(pt(STRIP_CELL))
                    .justify_center()
                    .when(stepped, |el| el.bg(pal.primary.opacity(0.18)))
                    .when(!stepped, |el| el.hover(|style| style.bg(pal.bg_hover)))
                    .child(face)
                    .child(ring)
            })
            .collect();
        let cells = div()
            .id("suggested-stickers")
            .flex()
            .flex_1()
            .items_center()
            .min_w_0()
            .h_full()
            .mx(pt(-1.0))
            .px(pt(1.0))
            .gap(pt(10.0))
            .overflow_x_scroll()
            .track_scroll(&self.stickers.strip_scroll)
            .children(cells);
        let more = Self::on_click(cx, |view, _, cx| view.more_stickers(cx));
        let face = if self.stickers.model.is_suggesting() {
            div().child(spinner("suggesting", STRIP_SPINNER, pal.primary))
        } else {
            icon(lucide::SEARCH, 13.0)
        };
        let more = quiet("suggested-more", "Xem thêm nhãn dán cho từ khóa này", face, more, window, cx);
        let hide = Self::on_click(cx, |view, _, cx| view.hide_strip(cx));
        let hide = quiet("suggested-hide", "Ẩn thanh gợi ý nhãn dán (Esc)", icon(lucide::X, 13.5), hide, window, cx);
        let round = |button: Stateful<Div>| {
            div().flex_none().w(pt(26.0)).flex().justify_center().child(button.size(pt(24.0)).rounded(pt(12.0)))
        };
        let title = div().flex_none().role_text(TextRole::Caption).text_color(pal.text_muted).child("Gợi ý");
        Some(
            div()
                .occlude()
                .left(pt(-1.0))
                .mb(pt(10.0))
                .w(pt(width.max(200.0)))
                .h(pt(STRIP))
                .flex()
                .items_center()
                .gap(pt(8.0))
                .px(pt(13.0))
                .py(pt(5.0))
                .rounded(pt(12.0))
                .bg(pal.bg_elevated)
                .border(pt(1.0))
                .border_color(pal.border)
                .shadow(sticker_shadow(&pal, window))
                .child(title.self_start().mt(pt(4.0)).mr(pt(6.0)))
                .child(cells)
                .child(round(more))
                .child(round(hide)),
        )
    }
}

fn item_name(item: &StickerItem) -> SharedString {
    item.label.clone().into()
}
