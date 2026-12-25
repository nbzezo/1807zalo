//! Messages of the open conversation: the scrolled list, its "scroll down" button and older pages.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    canvas, div, list, px, AnyElement, Context, Div, FollowMode, InteractiveElement, IntoElement, ListAlignment,
    ListOffset, ListState, ParentElement, Pixels, Styled, Window,
};

use super::workspace::{Slide, Workspace, WorkspaceEvent};
use crate::account_manager::account_epoch;
use crate::app_core::events::LocalHistoryRequest;
use crate::app_core::model::delivery::{Delivery, Reader};
use crate::app_core::model::inbox::is_hidden_locked;
use crate::app_core::model::threads::save_read_point;
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::chat::{ChatMessage, Thread};
use crate::chat_motion::{Follow, Motion, FOLLOW_SECS, JUMP_BUTTON_SECS};
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, raised_shadow, soft_tint, white};
use crate::history_sync::{AutoOlder, OlderStep, OlderView};
use crate::in_chat_filter::VisibleRows;
use crate::mem_compact::trim_inactive_threads;
use crate::member_lookup::MemberLookup;
use crate::quote_index::QuoteIndex;
use crate::row_layout::{estimate_height, name_rows_apart, RowSpec, OVERSCAN_PT};
use crate::ui_core::appearance::ConversationDensity;
use crate::ui_core::chat_rows::{
    chat_row_specs, is_system_notice_message, message_key, new_below, new_below_label, CHAT_RENDER_STEP,
};
use crate::ui_core::lucide;
use crate::ui_core::markdown::MdOptions;
use crate::ui_core::type_scale::{self, TextRole};

/// Room at the sides of the messages, and above and below them.
const SIDE: f32 = 18.0;
const EDGE: f32 = 12.0;
/// The first row starts below the space egui leaves between two widgets.
const TOP_EDGE: f32 = EDGE + 6.0;
/// Farther than this from the end the button that returns there shows.
const FAR: f32 = 180.0;
/// Messages kept in memory for a conversation that is not open.
const KEPT_MESSAGES: usize = 80;
/// Height the message field will take.
const COMPOSER_HEIGHT: f32 = 118.0;

/// What stands above the first message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Top {
    /// The oldest message of the conversation is below.
    Start,
    /// Button that loads older messages.
    More { loading: bool },
}

/// The message list of the open conversation.
pub(super) struct Chat {
    /// Id of the conversation, and how many of its newest messages are drawn.
    shown: (String, usize),
    /// One per bubble or notice, oldest first. The list has an item before and one after them.
    pub rows: Vec<RowSpec>,
    top: Top,
    /// Width of a row in points. The list itself cannot be asked while it lays out its rows.
    width: f32,
    list: ListState,
    /// The rows no longer match the messages.
    stale: bool,
    /// Names and pictures of the group's members.
    pub members: MemberLookup,
    pub latest_outgoing: Option<usize>,
    /// For the first message of a row, the loaded message it answers.
    pub quoted: HashMap<usize, usize>,
    /// Height assumed for a row not drawn yet, and the list width that was assumed for.
    guess: f32,
    guessed_at: Pixels,
    /// Everything besides the messages that the height of a row depends on.
    look: (Look, Pixels),
    older: AutoOlder,
    /// Newest message the reader has seen.
    seen: Option<String>,
    button: Slide,
    /// The list moving to its end.
    glide: Option<Follow>,
    /// The reader scrolled since the last frame.
    scrolled: Rc<Cell<bool>>,
    /// Start of the clock of [`Self::glide`].
    epoch: Instant,
}

/// What changes the height of every row.
#[derive(Clone, Copy, Default, PartialEq)]
struct Look {
    density: ConversationDensity,
    markdown: MdOptions,
    vanishes: bool,
}

/// The message each row answers, by the place of the first message in the row.
fn quoted_messages(rows: &[RowSpec], messages: &[ChatMessage]) -> HashMap<usize, usize> {
    let answers = |row: &RowSpec| {
        let first = *row.messages.first()?;
        Some((first, messages.get(first)?.reply_to_id.as_deref()?))
    };
    let answers: Vec<_> = rows.iter().filter_map(answers).collect();
    if answers.is_empty() {
        return HashMap::new();
    }
    let mut index = QuoteIndex::build(messages);
    let found = answers.into_iter().filter_map(|(row, id)| Some((row, index.lookup(messages, id).unique()?)));
    found.collect()
}

impl Chat {
    pub fn new(now: Instant) -> Self {
        let scrolled = Rc::new(Cell::new(false));
        let list = ListState::new(0, ListAlignment::Top, px(OVERSCAN_PT));
        let flag = scrolled.clone();
        list.set_scroll_handler(move |_, _, _| flag.set(true));
        Self {
            shown: Default::default(),
            rows: Vec::new(),
            top: Top::Start,
            width: 0.0,
            list,
            stale: true,
            members: MemberLookup::default(),
            latest_outgoing: None,
            quoted: HashMap::new(),
            guess: 0.0,
            guessed_at: px(0.0),
            look: (Look::default(), px(0.0)),
            older: AutoOlder::default(),
            seen: None,
            button: Slide::default(),
            glide: None,
            scrolled,
            epoch: now,
        }
    }

    /// The messages or something shown with them changed.
    pub fn changed(&mut self) {
        self.stale = true;
    }

    /// Match the rows to the messages of `thread`, keeping the reading position.
    fn sync(&mut self, threads: &[Thread], thread: &Thread, uin: &str, top: Top) {
        self.stale = false;
        if thread.is_group {
            self.members.ensure(uin, &thread.id, threads, &thread.presentation.members);
        }
        self.latest_outgoing = thread
            .messages
            .iter()
            .rposition(|m| m.is_outgoing && !is_system_notice_message(m) && !m.is_blank_placeholder());
        let visible = VisibleRows::tail(thread.messages.len(), self.shown.1);
        let mut rows = chat_row_specs(&thread.messages, visible, thread.is_group);
        rows.retain(|row| {
            let first = row.messages.first().and_then(|index| thread.messages.get(*index));
            first.is_some_and(|message| !message.is_blank_placeholder())
        });
        name_rows_apart(&mut rows);
        self.quoted = quoted_messages(&rows, &thread.messages);
        if self.list.item_count() == 0 {
            self.list.reset(rows.len() + 2);
            self.list.set_follow_mode(FollowMode::Tail);
        } else {
            self.splice(&rows, &thread.messages);
        }
        if self.top != top {
            self.top = top;
            self.list.remeasure_items(0..1);
        }
        self.rows = rows;
        let total: f32 = self.rows.iter().map(|row| estimate_height(row, self.width)).sum();
        self.guess = total / self.rows.len().max(1) as f32;
        self.guessed_at = px(0.0);
    }

    /// Tell the list which rows came, went or changed.
    fn splice(&mut self, rows: &[RowSpec], messages: &[ChatMessage]) {
        let reading = self.reading_row();
        let edits = row_edits(&self.rows, rows);
        // From the end, so that the places of the earlier ones stay right.
        for edit in edits.iter().rev() {
            match edit {
                RowEdit::Replace(old, count) => self.list.splice(old.start + 1..old.end + 1, *count),
                RowEdit::Changed(place) => self.list.remeasure_items(place + 1..place + 2),
            }
        }
        let Some((key, offset_in_item)) = reading else { return };
        // Photos that came before an album name its row anew, so look for the message as well.
        let holds = |row: &RowSpec| row.messages.iter().any(|at| messages.get(*at).map(message_key) == Some(&key));
        let place = rows.iter().position(|row| row.key == key).or_else(|| rows.iter().position(holds));
        if let Some(item_ix) = place.map(|place| place + 1) {
            let top = self.list.logical_scroll_top().item_ix;
            // The button above the first message stays in view while nothing came below it.
            if top != item_ix && (top, item_ix) != (0, 1) {
                self.list.scroll_to(ListOffset { item_ix, offset_in_item });
            }
        }
    }

    /// Key of the first row in view and how much of it is above, unless the list follows its end.
    fn reading_row(&self) -> Option<(String, Pixels)> {
        if self.list.is_following_tail() {
            return None;
        }
        let top = self.list.logical_scroll_top();
        let row = self.rows.get(top.item_ix.saturating_sub(1))?;
        Some((row.key.clone(), if top.item_ix == 0 { px(0.0) } else { top.offset_in_item }))
    }

    /// Give rows that were not drawn yet an assumed height, for the scroll bar.
    fn guess_heights(&mut self, window: &Window) {
        let (width, rem) = (self.list.viewport_bounds().size.width, window.rem_size());
        if self.look.1 != rem {
            self.look.1 = rem;
            self.list.remeasure();
        }
        if width > px(0.0) && self.guessed_at != width {
            self.guessed_at = width;
            let _ = self.list.clone().with_uniform_item_height(pt_px(self.guess, window));
        }
    }

    fn above(&self) -> Pixels {
        -self.list.scroll_px_offset_for_scrollbar().y
    }

    fn below(&self) -> Pixels {
        if self.list.is_following_tail() {
            return px(0.0);
        }
        (self.list.max_offset_for_scrollbar().y - self.above()).max(px(0.0))
    }

    fn time(&self, now: Instant) -> f64 {
        now.duration_since(self.epoch).as_secs_f64()
    }

    /// Return to the newest message, over a moment unless animations are off.
    fn go_to_end(&mut self, motion: Motion, now: Instant, window: &Window) {
        if motion.enabled() {
            let from = self.above() / pt_px(1.0, window);
            self.scrolled.set(false);
            self.glide = Some(Follow::start(from, self.time(now), motion.secs(FOLLOW_SECS)));
        } else {
            self.list.set_follow_mode(FollowMode::Tail);
        }
    }

    fn move_glide(&mut self, now: Instant, window: &mut Window) {
        let time = self.time(now);
        let Some(glide) = &mut self.glide else { return };
        if self.scrolled.replace(false) || self.list.is_scrollbar_dragging() {
            self.glide = None;
            return;
        }
        let unit = pt_px(1.0, window);
        let limit = self.list.viewport_bounds().size.height / unit * 0.5;
        let place = glide.offset(self.list.max_offset_for_scrollbar().y / unit, time, limit);
        if glide.done(time) {
            self.glide = None;
            self.list.set_follow_mode(FollowMode::Tail);
        } else {
            self.list.scroll_by(place * unit - self.above());
            window.request_animation_frame();
        }
    }
}

/// How the rows of a list became others.
#[derive(Debug, PartialEq)]
enum RowEdit {
    /// These old rows gave way to this many new ones.
    Replace(Range<usize>, usize),
    /// The old row at this place is still there but may have another height.
    Changed(usize),
}

/// Changes from `old` to `new` in order, by the keys of the rows.
fn row_edits(old: &[RowSpec], new: &[RowSpec]) -> Vec<RowEdit> {
    let places: HashMap<&str, usize> = old.iter().enumerate().map(|(place, row)| (row.key.as_str(), place)).collect();
    let mut edits = Vec::new();
    let (mut old_from, mut added) = (0, 0);
    for row in new {
        let Some(place) = places.get(row.key.as_str()).copied().filter(|place| *place >= old_from) else {
            added += 1;
            continue;
        };
        if place > old_from || added > 0 {
            edits.push(RowEdit::Replace(old_from..place, added));
        }
        if old.get(place).is_some_and(|old| old.signature != row.signature) {
            edits.push(RowEdit::Changed(place));
        }
        (old_from, added) = (place + 1, 0);
    }
    if old_from < old.len() || added > 0 {
        edits.push(RowEdit::Replace(old_from..old.len(), added));
    }
    edits
}

impl Workspace {
    /// Whether the open conversation is hidden and still needs its PIN.
    fn open_is_locked(&self, cx: &Context<Self>) -> bool {
        self.data.selected().is_some_and(|thread| {
            is_hidden_locked(self.settings.read(cx), &self.unlocked, &thread.id, thread.presentation.hidden)
        })
    }

    /// Distance of the messages from the newest one, in points; how many are drawn, and how many
    /// came below the reader.
    pub fn reading_place(&self, window: &Window) -> (f32, usize, usize) {
        let messages = self.data.selected().map_or(&[][..], |thread| &thread.messages);
        let news = self.chat.seen.as_ref().map_or(0, |seen| new_below(messages, seen));
        (self.chat.below() / pt_px(1.0, window), self.chat.rows.len(), news)
    }

    /// Column of the open conversation.
    pub(super) fn render_chat(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let column = div().flex().flex_col().flex_1().min_w_0().h_full().bg(pal.bg_chat_canvas);
        if self.data.selected().is_none() {
            let hint = div().role_text(TextRole::Title).text_color(pal.text_muted);
            let hint = hint.child("Chọn một hội thoại bên trái để bắt đầu trò chuyện");
            return column.items_center().child(hint.mt(pt(120.0)));
        }
        if self.open_is_locked(cx) {
            return column.items_center().child(self.locked_card(cx));
        }
        self.follow_thread(width, window, cx);
        column.child(self.chat_header(width, window, cx)).child(self.stream(window, cx)).child(composer_place(cx))
    }

    /// Bring the message list up to date with the data and the reader.
    fn follow_thread(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.data.selected().map(|thread| thread.id.clone()) else { return };
        if self.chat.shown.0 != id {
            self.open_messages(id, cx);
        }
        self.read_open(window, cx);
        let settings = self.settings.read(cx);
        let look = Look {
            density: settings.conversation_density,
            markdown: MdOptions { enabled: settings.render_markdown, zalo_bold: settings.zalo_single_star_bold },
            vanishes: self.data.selected().is_some_and(|thread| thread.vanish.is_some()),
        };
        if self.chat.look.0 != look {
            self.chat.look.0 = look;
            self.chat.list.remeasure();
        }
        self.chat.width = width - BAR_ROOM - 2.0 * SIDE;
        self.sync_rows();
        self.chat.guess_heights(window);
        self.chat.move_glide(cx.background_executor().now(), window);
        self.count_seen();
        self.reach_older(window);
    }

    fn sync_rows(&mut self) {
        let Some(thread) = self.data.threads.get(self.data.selected_thread_index) else { return };
        let top = if thread.messages.len() <= self.chat.shown.1 && self.data.history_reached_start.contains(&thread.id)
        {
            Top::Start
        } else {
            let in_memory = thread.messages.len() > self.chat.shown.1;
            Top::More { loading: !in_memory && self.data.hydrating_threads.contains(&thread.id) }
        };
        if self.chat.stale || self.chat.top != top {
            self.chat.sync(&self.data.threads, thread, &self.account.uin, top);
        }
    }

    /// Start showing the messages of the conversation that was opened.
    fn open_messages(&mut self, id: String, cx: &Context<Self>) {
        for trimmed in trim_inactive_threads(&mut self.data.threads, Some(&id), KEPT_MESSAGES) {
            self.data.history_reached_start.remove(&trimmed);
        }
        let look = self.chat.look;
        self.chat = Chat { shown: (id, CHAT_RENDER_STEP), look, ..Chat::new(cx.background_executor().now()) };
        if let Some(request) = self.data.local_history_wanted(&self.account.uin, account_epoch()) {
            self.ask_stored(request.up_to(CHAT_RENDER_STEP));
        }
    }

    /// Ask for stored messages of the open conversation. Returns whether an answer will come.
    fn ask_stored(&mut self, request: LocalHistoryRequest) -> bool {
        let command = WorkerCmd::LoadLocalHistory(request.clone());
        let asked = WORKER_TX.get().is_some_and(|tx| tx.send(command).is_ok());
        if asked {
            self.data.local_history_asked(request);
        }
        asked
    }

    /// Ask for stored messages before the ones in memory.
    fn ask_older(&mut self) {
        let Some(request) = self.data.older_local_history(&self.account.uin, account_epoch(), CHAT_RENDER_STEP) else {
            return;
        };
        let thread_id = request.thread_id().to_owned();
        if self.ask_stored(request) {
            self.data.hydrating_threads.insert(thread_id);
        }
    }

    /// The conversation is on screen in the active window, so nothing in it is unread.
    fn read_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.data.selected().map(|thread| thread.id.clone()) else { return };
        let unread = self.data.unread_counts.contains_key(&id) || self.data.reaction_unread_counts.contains_key(&id);
        if unread && window.is_window_active() {
            self.data.mark_read(&id, &self.account.uin);
            self.show_unread(window);
            self.refresh(cx);
        }
    }

    /// Keep which message was the newest while the reader is at the end.
    fn count_seen(&mut self) {
        let newest = self.data.selected().and_then(|thread| thread.messages.last()).map(message_key);
        if self.chat.seen.is_none() || self.chat.below() <= px(1.0) {
            if let Some(newest) = newest.filter(|newest| self.chat.seen.as_deref() != Some(*newest)) {
                self.chat.seen = Some(newest.to_owned());
            }
        }
    }

    /// Draw or load older messages before the reader gets to the first one.
    fn reach_older(&mut self, window: &Window) {
        let unit = pt_px(1.0, window);
        let chat = &mut self.chat;
        let viewport = chat.list.viewport_bounds().size.height;
        let Some(thread) = self.data.threads.get(self.data.selected_thread_index) else { return };
        let step = chat.older.step(OlderView {
            thread_id: &thread.id,
            above: chat.above() / unit,
            viewport_h: viewport / unit,
            reading: viewport > px(0.0) && chat.below() > px(1.0),
            more_in_memory: thread.messages.len() > chat.shown.1,
            reached_start: self.data.history_reached_start.contains(&thread.id),
            loading: self.data.hydrating_threads.contains(&thread.id),
            have: thread.messages.len(),
        });
        match step {
            OlderStep::Nothing => return,
            OlderStep::Widen => self.widen(),
            OlderStep::Load => self.ask_older(),
        }
        self.sync_rows();
        self.chat.guess_heights(window);
    }

    fn widen(&mut self) {
        self.chat.shown.1 += CHAT_RENDER_STEP;
        self.chat.changed();
    }

    /// "Tải thêm tin nhắn cũ" was clicked.
    fn more_clicked(&mut self, cx: &mut Context<Self>) {
        let have = self.data.selected().map_or(0, |thread| thread.messages.len());
        let told = if have > self.chat.shown.1 {
            self.widen();
            format!("Đã hiển thị thêm tin nhắn cũ ({}/{have})", self.chat.shown.1.min(have))
        } else {
            self.ask_older();
            "Đang đọc tin nhắn cũ đã lưu trên máy này…".to_owned()
        };
        cx.emit(WorkspaceEvent::Told(told));
        cx.notify();
    }

    /// Stored messages of the open conversation came. `complete`: nothing older is stored.
    /// Returns `false` when they could not be read.
    pub fn local_history(
        &mut self,
        request: &LocalHistoryRequest,
        page: Option<Thread>,
        complete: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let older = self.data.hydrating_threads.remove(request.thread_id());
        cx.notify();
        if !self.data.take_local_history(request, page, &self.account.uin, account_epoch()) {
            return true;
        }
        if older && complete {
            self.data.history_reached_start.insert(request.thread_id().to_owned());
            cx.emit(WorkspaceEvent::Told("Đã đọc hết tin nhắn cũ lưu trên máy này".to_owned()));
        }
        self.refresh(cx);
        !self.data.local_history_failed
    }

    /// Older messages came for the account `uin`. `focused`: the user has the window in front of
    /// them, unlocked.
    pub fn history_loaded(
        &mut self,
        uin: &str,
        epoch: u64,
        threads: Vec<Thread>,
        how: Delivery,
        focused: bool,
        cx: &mut Context<Self>,
    ) {
        if uin != self.account.uin || epoch != account_epoch() {
            return;
        }
        let reader = Reader {
            uin,
            settings: self.settings.read(cx),
            unlocked_hidden: &self.unlocked,
            focused,
            parked: false,
            masked: false,
        };
        let merged = self.data.merge_batch(threads, how, &reader, &mut self.chat.shown, &mut |_, _| false);
        if let Some((thread_id, message_id)) = merged.read_point {
            save_read_point(uin, &thread_id, message_id);
        }
        self.refresh(cx);
    }

    /// A request for older messages of a conversation of `uin` ended. `completed`: it need not be
    /// made again.
    pub fn history_finished(&mut self, uin: &str, thread_id: String, completed: bool, cx: &mut Context<Self>) {
        if uin == self.account.uin {
            self.data.hydrating_threads.remove(&thread_id);
            if completed {
                self.data.hydrated_threads.insert(thread_id);
            }
            cx.notify();
        }
    }

    /// Nothing is older than what is known of a conversation of `uin`. Returns whether it is ours.
    pub fn history_at_start(&mut self, uin: &str, thread_id: String, cx: &mut Context<Self>) -> bool {
        let ours = uin == self.account.uin;
        if ours {
            self.data.history_reached_start.insert(thread_id);
            cx.notify();
        }
        ours
    }

    fn stream(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let area = div().relative().flex_1().min_h_0();
        let state = self.chat.list.clone();
        let (seen, view) = (state.clone(), cx.entity());
        // The list forgets the assumed heights whenever its width changes.
        let guessed_at = self.chat.guessed_at;
        let check = canvas(
            move |_, window, cx| {
                if seen.viewport_bounds().size.width != guessed_at {
                    window.defer(cx, move |_, cx| view.update(cx, |_, cx| cx.notify()));
                }
            },
            |_, (), _, _| {},
        );
        let messages = list(state.clone(), cx.processor(Self::stream_item));
        area.child(messages.size_full())
            .child(check.absolute().size_0())
            .child(scrolling::bar(&state, window, cx))
            .children(self.jump_button(window, cx))
    }

    fn stream_item(&mut self, place: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let item = div().w_full().pl(pt(SIDE)).pr(pt(SIDE + BAR_ROOM));
        if place == 0 {
            return item.pt(pt(TOP_EDGE)).child(self.stream_top(window, cx)).into_any_element();
        }
        if place > self.chat.rows.len() {
            return item.h(pt(EDGE + 1.0)).into_any_element();
        }
        item.children(self.message_row(place - 1, self.chat.width, window, cx)).into_any_element()
    }

    fn stream_top(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let line = div().w_full().flex().justify_center();
        if self.chat.rows.is_empty() && self.data.selected().is_none_or(|thread| thread.messages.is_empty()) {
            let text = line.pt(pt(60.0)).role_text(TextRole::Body).text_color(pal.text_muted);
            return text.child("Chưa có tin nhắn trong cuộc trò chuyện này.");
        }
        match self.chat.top {
            Top::Start => {
                let text = line.py(pt(8.0)).role_text(TextRole::Caption).text_color(pal.text_muted);
                text.child("— Đây là tin nhắn cũ nhất đã lưu trên máy này —")
            }
            Top::More { loading } => {
                let text = if loading { "Đang tải tin nhắn cũ…" } else { "Tải thêm tin nhắn cũ" };
                let button = Press::new("chat-older", text)
                    .radius(12.0)
                    .tooltip(Some("Xem thêm tin nhắn cũ đã lưu trên máy này".into()))
                    .on_click(Some(Self::on_click(cx, |view, _, cx| view.more_clicked(cx))))
                    .render(window, cx)
                    .gap(pt(4.0))
                    .px(pt(9.0))
                    .py(pt(5.0))
                    .bg(pal.bg_elevated)
                    .border(pt(1.0))
                    .border_color(pal.border)
                    .role_text(TextRole::Label)
                    .text_color(pal.text_secondary)
                    .child(icon(lucide::REFRESH, type_scale::size(TextRole::Label)))
                    .child(text);
                line.pb(pt(6.0)).child(button)
            }
        }
    }

    /// Button that returns to the newest message, with the number of messages that came since.
    fn jump_button(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        const SIZE: f32 = 36.0;
        let unit = pt_px(1.0, window);
        let settings = self.settings.read(cx);
        let motion = Motion::new(settings.animations_enabled, settings.normalized_animation_speed());
        let wanted = self.chat.below() / unit > FAR;
        let lasts = motion.secs(JUMP_BUTTON_SECS);
        let strength = self.chat.button.progress(wanted, lasts, cx.background_executor().now());
        if strength != if wanted { 1.0 } else { 0.0 } {
            window.request_animation_frame();
        }
        if strength <= 0.0 {
            return None;
        }
        let messages = self.data.selected().map_or(&[][..], |thread| &thread.messages);
        let news = self.chat.seen.as_ref().map_or(0, |seen| new_below(messages, seen));
        let hint = if news > 0 {
            "Có tin nhắn mới — cuộn xuống tin nhắn mới nhất"
        } else {
            "Cuộn xuống tin nhắn mới nhất"
        };
        let pal = palette(cx);
        let click = Self::on_click(cx, move |view, window, cx| {
            view.chat.go_to_end(motion, cx.background_executor().now(), window);
            cx.notify();
        });
        let badge = (news > 0).then(|| {
            let label = new_below_label(news);
            let width = 9.0 + 6.0 * label.len() as f32;
            div()
                .absolute()
                .top(pt(-5.0))
                .right(pt(3.0 - width * 0.5))
                .flex()
                .items_center()
                .justify_center()
                .w(pt(width))
                .h(pt(16.0))
                .rounded(pt(8.0))
                .bg(pal.danger)
                .role_text(TextRole::Caption)
                .text_color(white())
                .child(label)
        });
        let button = Press::new("chat-to-end", hint)
            .radius(SIZE * 0.5)
            .enabled(wanted)
            .tooltip(Some(hint.into()))
            .on_click(Some(click))
            .render(window, cx)
            .group("chat-to-end")
            .size(pt(SIZE))
            .justify_center()
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .shadow(raised_shadow(&pal, window))
            .text_color(pal.text_primary)
            .hover(|style| style.bg(pal.bg_hover).text_color(pal.primary_hover))
            .child(icon(lucide::CHEVRON_DOWN, 16.0))
            .children(badge);
        Some(div().absolute().right(pt(BAR_ROOM + 22.0)).bottom(pt(16.0)).opacity(strength).child(button))
    }

    /// Stands for a hidden conversation until its PIN is given.
    fn locked_card(&self, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let badge = div()
            .flex()
            .items_center()
            .justify_center()
            .size(pt(40.0))
            .rounded(pt(20.0))
            .bg(soft_tint(&pal, pal.primary))
            .text_color(pal.primary_hover)
            .child(icon(lucide::LOCK, 18.0));
        let unlock = FormButton::primary("chat-unlock", "Mở khoá bằng mã PIN", true)
            .role(TextRole::Label)
            .radius(7.0)
            .width(170.0)
            .height(32.0)
            .on_click(cx.listener(|view, _, _, cx| {
                if let Some(thread) = view.data.selected() {
                    cx.emit(WorkspaceEvent::AskPin(thread.id.clone()));
                }
            }));
        div()
            .mt(pt(110.0))
            .flex()
            .flex_col()
            .items_center()
            .px(pt(24.0))
            .py(pt(20.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .child(badge)
            .child(
                div()
                    .mt(pt(10.0))
                    .role_text(TextRole::Title)
                    .text_color(pal.text_primary)
                    .child("Cuộc trò chuyện này đã được ẩn"),
            )
            .child(
                div()
                    .mt(pt(4.0))
                    .mb(pt(14.0))
                    .role_text(TextRole::Label)
                    .text_color(pal.text_secondary)
                    .child("Nhập mã PIN 4 số để mở khoá và xem nội dung."),
            )
            .child(unlock)
    }
}

/// Stands where the message field will be.
fn composer_place(cx: &Context<Workspace>) -> impl IntoElement {
    let pal = palette(cx);
    div()
        .id("chat-composer")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(pt(8.0))
        .h(pt(COMPOSER_HEIGHT))
        .px(pt(SIDE))
        .bg(pal.bg_sidebar)
        .border_t(pt(1.0))
        .border_color(pal.border)
        .role_text(TextRole::Label)
        .text_color(pal.text_muted)
        .child(icon(lucide::INFO, 14.0))
        .child(
            div()
                .min_w_0()
                .child("Chưa soạn tin được trên giao diện mới. Mở lại 1807zalo không kèm --gpui để gửi tin."),
        )
}
