//! Search of the open conversation: the bar under its header, which narrows the messages, and the
//! hits stored on this machine that are not loaded.

use std::time::{Duration, Instant};

use gpui::{
    div, App, AppContext, Context, Div, Entity, InteractiveElement, ParentElement, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Task, Window,
};
use gpui_component::input::{Input, InputState};

use super::chat::{SIDE, STRIP_GAP};
use super::workspace::Workspace;
use crate::account_manager::account_epoch;
use crate::app_core::model::inbox::is_hidden_locked;
use crate::chat::ChatMessage;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::fonts;
use crate::gpui_ui::scrolling;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, soft_stroke, soft_tint};
use crate::in_chat_db_search::{self, DbSearchRequest, InChatDbSearch, SearchKey};
use crate::ui_core::lucide;
use crate::ui_core::navigation::Page;
use crate::ui_core::type_scale::{self, TextRole};

const HINT: &str = "Tìm tin nhắn trong hội thoại này...";
/// Most height the stored hits take.
const HITS_HEIGHT: f32 = 180.0;

/// The search stays open, with its text, when another conversation opens.
pub(super) struct ChatSearch {
    field: Entity<InputState>,
    open: bool,
    /// Only messages with a star are shown.
    starred: bool,
    /// Text the messages were last narrowed to.
    typed: SharedString,
    stored: InChatDbSearch,
    hits_scroll: ScrollHandle,
    /// Grows whenever the loaded messages change.
    version: u64,
    /// Draws again when typing paused long enough to look into the database.
    pause: Option<Task<()>>,
    /// Start of the clock of [`Self::stored`].
    epoch: Instant,
}

impl ChatSearch {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        Self {
            field: cx.new(|cx| InputState::new(window, cx).placeholder(HINT)),
            open: false,
            starred: false,
            typed: SharedString::default(),
            stored: InChatDbSearch::default(),
            hits_scroll: ScrollHandle::new(),
            version: 0,
            pause: None,
            epoch: cx.background_executor().now(),
        }
    }

    pub fn field(&self) -> &Entity<InputState> {
        &self.field
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn starred_only(&self) -> bool {
        self.starred
    }

    /// Changes whenever the loaded messages do.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Text the messages are narrowed to.
    pub fn query(&self, cx: &App) -> SharedString {
        if self.open {
            self.field.read(cx).value()
        } else {
            SharedString::default()
        }
    }

    /// Leave out the stored hits that are among the loaded `messages`.
    pub fn messages_changed(&mut self, messages: &[ChatMessage]) {
        self.version += 1;
        self.stored.outside_ram(self.version, messages);
    }
}

impl Workspace {
    /// Text in the search of the conversation while it is open, and how many messages match.
    pub fn chat_search_state(&self, cx: &App) -> Option<(SharedString, usize)> {
        let search = &self.chat_search;
        let found = self.chat.found.unwrap_or(0) + search.stored.outside().len();
        search.open.then(|| (search.query(cx), found))
    }

    pub(super) fn chat_search_typed(&mut self, cx: &mut Context<Self>) {
        let query = self.chat_search.field.read(cx).value();
        if self.chat_search.typed != query {
            self.chat_search.typed = query;
            self.chat.changed();
            cx.notify();
        }
    }

    /// The messages of a conversation are on screen.
    pub(super) fn shows_messages(&self, cx: &Context<Self>) -> bool {
        let locked = |id: &str, marked| is_hidden_locked(self.settings.read(cx), &self.unlocked, id, marked);
        matches!(self.page(), Page::Messages | Page::Cloud)
            && !self.shows_map()
            && self.data.selected().is_some_and(|thread| !locked(&thread.id, thread.presentation.hidden))
    }

    /// Open the search of the conversation, or close it.
    pub fn toggle_chat_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shows_library(cx) && self.shows_messages(cx) {
            self.focus_library_search(window, cx);
        } else if !self.close_chat_search(cx) && self.shows_messages(cx) {
            self.open_chat_search("", window, cx);
        }
    }

    fn open_chat_search(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_search.open = true;
        self.chat_search.field.update(cx, |field, cx| {
            field.set_value(query.to_owned(), window, cx);
            field.focus(window, cx);
        });
        self.chat.changed();
        cx.notify();
    }

    /// Close the search of the conversation. Returns `false` when it is not on screen.
    pub fn close_chat_search(&mut self, cx: &mut Context<Self>) -> bool {
        let shown = self.chat_search.open && self.shows_messages(cx);
        if shown {
            self.end_chat_search(cx);
        }
        shown
    }

    /// Show all messages again, now or when they come back on screen. The field is emptied when it
    /// opens the next time.
    pub(super) fn end_chat_search(&mut self, cx: &mut Context<Self>) {
        let search = &mut self.chat_search;
        search.open = false;
        search.stored = InChatDbSearch::default();
        search.pause = None;
        self.chat.changed();
        cx.notify();
    }

    /// Open the message found by the search of the list, or search its conversation when the message
    /// has no id.
    pub(super) fn open_hit(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hit) = self.list.hits.get(index) else { return };
        let (id, message) = (hit.thread_id.clone(), hit.msg_id.clone());
        let Some(place) = self.data.threads.iter().position(|thread| thread.id == id) else { return };
        let query = self.query(cx);
        self.open_thread(place, cx);
        if self.data.selected().is_none_or(|thread| thread.id != id) {
            return;
        }
        if message.is_empty() {
            self.open_chat_search(&query, window, cx);
        } else {
            self.open_message(&message, None, cx);
        }
    }

    /// Look into the stored messages once typing pauses.
    pub(super) fn search_stored(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = self.data.selected() else { return };
        let key =
            SearchKey::filtering(&self.account.uin, &thread.id, &self.chat_search.query(cx), self.chat_search.starred);
        let search = &mut self.chat_search;
        let searching = key.is_some();
        let now = cx.background_executor().now().duration_since(search.epoch).as_secs_f64();
        if let Some(request) = search.stored.observe(key, account_epoch(), now) {
            search.pause = None;
            self.scan_stored(request, cx);
            return;
        }
        let wait = search.stored.wait_left(now);
        search.pause = (searching && wait > 0.0).then(|| {
            cx.spawn(async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs_f64(wait)).await;
                let _ = view.update(cx, |_, cx| cx.notify());
            })
        });
    }

    fn scan_stored(&self, request: DbSearchRequest, cx: &mut Context<Self>) {
        let asked = request.clone();
        let batch = cx.background_spawn(async move { in_chat_db_search::run(&asked) });
        let show = cx.spawn(async move |view, cx| {
            let batch = batch.await;
            let _ = view.update(cx, |view, cx| {
                if view.chat_search.stored.accept(&request, batch) {
                    let messages = view.data.selected().map_or(&[][..], |thread| &thread.messages);
                    view.chat_search.messages_changed(messages);
                    cx.notify();
                }
            });
        });
        show.detach();
    }

    /// Show only the messages with a star, or all again.
    pub fn only_starred(&mut self, starred: bool, cx: &mut Context<Self>) {
        self.chat_search.starred = starred;
        self.chat.changed();
        cx.notify();
    }

    /// Strip that says that only messages with a star are shown.
    pub(super) fn starred_strip(&self, cx: &mut Context<Self>) -> Option<Div> {
        let pal = palette(cx);
        self.chat_search.starred.then(|| {
            let all = FormButton::raised("starred-all", "Xem tất cả ✕").small().radius(8.0);
            let all = all.on_click(cx.listener(|view, _, _, cx| view.only_starred(false, cx)));
            let words = div().flex().items_center().gap(pt(4.0)).role_text(TextRole::Label).text_color(pal.warning);
            let words = words.child(icon(lucide::STAR, type_scale::size(TextRole::Label)));
            let words = words.child("Đang lọc tin nhắn đã đánh dấu sao");
            let strip = div().flex().flex_none().items_center().justify_between().w_full().px(pt(13.0)).py(pt(7.5));
            let strip = strip.mt(pt(STRIP_GAP)).bg(soft_tint(&pal, pal.warning)).border(pt(1.0));
            strip.border_color(soft_stroke(&pal, pal.warning)).child(words).child(all)
        })
    }

    /// Bar with the text to look for and the number of messages that match.
    pub(super) fn chat_search_bar(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let (query, found) = self.chat_search_state(cx)?;
        let pal = palette(cx);
        let field = &self.chat_search.field;
        let (narrowed, room) = (!query.trim().is_empty(), width - 2.0 * SIDE);
        let field_width = (room - if narrowed { 174.0 } else { 86.0 }).max(140.0);
        let line = type_scale::size(TextRole::Body) * fonts::line_ratio();
        let input = Input::new(field).appearance(false).aria_label(HINT);
        let input = Styled::h(input, pt(line)).p(pt(0.0)).role_text(TextRole::Body);
        let clear = (!query.is_empty()).then(|| {
            let click = Self::on_click(cx, |view, window, cx| {
                view.chat_search.field.update(cx, |field, cx| {
                    field.set_value("", window, cx);
                    field.focus(window, cx);
                });
            });
            Press::new("chat-search-clear", "Xóa từ khóa")
                .tooltip(Some("Xóa từ khóa".into()))
                .radius(8.0)
                .on_click(Some(click))
                .render(window, cx)
                .size(pt(16.0))
                .justify_center()
                .text_color(pal.text_muted)
                .hover(|style| style.bg(pal.bg_hover))
                .child(icon(lucide::X, 11.5))
        });
        let field = div()
            .id("chat-search-field")
            .flex()
            .flex_none()
            .w(pt(field_width))
            .items_center()
            .gap(pt(6.0))
            .h(pt(30.0))
            .px(pt(9.0))
            .rounded(pt(8.0))
            .bg(pal.bg_input)
            .border(pt(1.0))
            .border_color(pal.primary.opacity(0.65))
            .text_color(pal.text_primary)
            .child(icon(lucide::SEARCH, 13.5).flex_none().text_color(pal.primary_hover))
            .child(div().flex_1().min_w_0().child(input))
            .children(clear);
        let badge = narrowed.then(|| {
            let (accent, ink) =
                if found > 0 { (pal.accent_online, pal.accent_online) } else { (pal.danger, pal.danger_text) };
            div()
                .flex_none()
                .px(pt(7.0))
                .py(pt(3.0))
                .rounded(pt(6.0))
                .bg(soft_tint(&pal, accent))
                .border(pt(1.0))
                .border_color(soft_stroke(&pal, accent))
                .role_text(TextRole::Label)
                .text_color(ink)
                .child(format!("{found} kết quả"))
        });
        let close = Self::on_click(cx, |view, _, cx| view.end_chat_search(cx));
        let close = Press::new("chat-search-close", "Đóng")
            .tooltip(Some("Đóng thanh tìm kiếm (Esc)".into()))
            .on_click(Some(close))
            .render(window, cx)
            .justify_center()
            .gap(pt(4.0))
            .min_w(pt(66.0))
            .h(pt(28.0))
            .px(pt(9.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .role_text(TextRole::Label)
            .text_color(pal.text_secondary)
            .child(icon(lucide::X, type_scale::size(TextRole::Label)))
            .child("Đóng");
        let bar = div().flex().flex_none().items_center().gap(pt(8.0)).w_full().px(pt(SIDE - 1.0)).py(pt(7.0));
        let bar = bar.mt(pt(STRIP_GAP)).bg(pal.bg_sidebar).border(pt(1.0)).border_color(pal.border);
        Some(bar.child(field).children(badge).child(div().flex_1()).child(close))
    }

    /// Hits in the database that are not among the loaded messages, and how far the search got.
    pub(super) fn stored_hits(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        const HINT: &str = "Mở tin nhắn này trong khung chat";
        let stored = &self.chat_search.stored;
        let status = stored.status(self.chat.found.unwrap_or(0))?;
        let pal = palette(cx);
        let more = stored.can_continue().then(|| {
            FormButton::raised("chat-search-more", "Tìm tiếp tin cũ hơn")
                .role(TextRole::Label)
                .ink(pal.text_secondary)
                .radius(6.0)
                .on_click(cx.listener(|view, _, _, cx| {
                    if let Some(request) = view.chat_search.stored.more() {
                        view.scan_stored(request, cx);
                        cx.notify();
                    }
                }))
        });
        let rows = stored.outside().iter().enumerate().map(|(place, hit)| {
            let (text, id) = (SharedString::from(hit.line()), hit.msg_id.clone());
            let open = Self::on_click(cx, move |view, _, cx| view.open_message(&id, None, cx));
            Press::new(("chat-search-hit", place), text.clone())
                .tooltip(Some(HINT.into()))
                .on_click(Some(open))
                .render(window, cx)
                .max_w_full()
                .role_text(TextRole::Body)
                .text_color(pal.text_primary)
                .child(div().min_w_0().truncate().child(text))
        });
        let rows: Vec<_> = rows.collect();
        let scroll = &self.chat_search.hits_scroll;
        let list = (!rows.is_empty()).then(|| {
            let list = div()
                .id("chat-search-hits")
                .flex()
                .flex_col()
                .items_start()
                .gap(pt(6.0))
                .pr(pt(scrolling::BAR_ROOM))
                .max_h(pt(HITS_HEIGHT))
                .overflow_y_scroll()
                .track_scroll(scroll)
                .children(rows);
            div().relative().w_full().mt(pt(6.0)).child(list).child(scrolling::bar(scroll, window, cx))
        });
        let status = div().flex().items_center().h(pt(18.0)).child(status);
        let head = div().flex().items_start().gap(pt(8.0)).min_h(pt(18.0)).role_text(TextRole::Label);
        let head = head.text_color(pal.text_secondary).child(status).children(more);
        let strip = div().flex().flex_col().flex_none().w_full().px(pt(SIDE - 1.0)).py(pt(5.0));
        Some(
            strip
                .mt(pt(STRIP_GAP))
                .bg(pal.bg_sidebar)
                .border(pt(1.0))
                .border_color(pal.border)
                .child(head)
                .children(list),
        )
    }
}
