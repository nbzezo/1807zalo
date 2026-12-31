//! Messages of the open conversation: the scrolled list, its "scroll down" button and older pages.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    canvas, div, list, px, AnyElement, App, Bounds, Context, Div, FollowMode, InteractiveElement, IntoElement,
    ListAlignment, ListOffset, ListState, ParentElement, Pixels, Styled, Task, Window,
};

use super::message_actions::Actions;
use super::selected_text::{MessageTexts, Texts};
use super::workspace::{Slide, Workspace, WorkspaceEvent};
use crate::account_bind::result_applies;
use crate::account_manager::{account_epoch, AccountStamp};
use crate::app_core::events::LocalHistoryRequest;
use crate::app_core::model::inbox::{is_hidden_locked, locked_threads};
use crate::app_core::model::messages::wants_link_preview;
use crate::app_core::model::threads::{JumpTarget, QuoteJump, SeenReport};
use crate::app_core::textures::thumb_cache_key;
use crate::app_core::worker::{send_command, WorkerCmd, WORKER_TX};
use crate::chat::{ChatMessage, OaRichCard, Thread};
use crate::chat_motion::{
    is_new, progress, Appear, AppearTracker, Follow, Motion, ReactionPops, RowMotion, TypingTail, FOLLOW_SECS,
    JUMP_BUTTON_SECS, READ_SECS,
};
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::poll_card::{PollCard, PollViewer};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::pictures;
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, raised_shadow, soft_tint, through, white};
use crate::history_coverage;
use crate::history_jump::{
    anchor_ids, too_far_message, JumpOutcome, JumpRequest, AMBIGUOUS_MESSAGE, FAILED_MESSAGE, LOOKING,
    LOOKING_AFTER_SECS, MISSING_MESSAGE,
};
use crate::history_sync::should_auto_hydrate_thread;
use crate::history_sync::{AutoOlder, OlderStep, OlderView};
use crate::in_chat_filter::{filter_indices, is_filtering, VisibleRows};
use crate::member_lookup::MemberLookup;
use crate::message_model::DeliveryState;
use crate::message_navigation::{message_reply_reference, render_limit_for_target};
use crate::poll::{PollDetail, PollOption};
use crate::quote_index::{QuoteIndex, QuoteLookup};
use crate::row_layout::{estimate_height, name_rows_apart, RowSpec, OVERSCAN_PT};
use crate::ui_core::appearance::ConversationDensity;
use crate::ui_core::chat_rows::{
    chat_row_specs, is_system_notice_message, message_key, new_below, new_below_label, CHAT_RENDER_STEP,
};
use crate::ui_core::lucide;
use crate::ui_core::markdown::MdOptions;
use crate::ui_core::message_text::LinkCard;
use crate::ui_core::navigation::Page;
use crate::ui_core::poll_card::{poll_places, PollCardAction, PollPlace};
use crate::ui_core::type_scale::{self, TextRole};
use crate::vn_search::VnQuery;
use gpui::accesskit::Role;

/// Room at the sides of the messages, and above and below them.
pub(super) const SIDE: f32 = 18.0;
const EDGE: f32 = 12.0;
/// The first row starts below the space between two strips.
const TOP_EDGE: f32 = EDGE + STRIP_GAP;
/// Space above each strip between the header and the messages.
pub(super) const STRIP_GAP: f32 = 6.0;
/// Farther than this from the end the button that returns there shows.
const FAR: f32 = 180.0;

/// Most frames spent on bringing a message to the middle.
const CENTERING_FRAMES: u8 = 8;

/// What stands above the first message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Top {
    /// The oldest message of the conversation is below.
    Start,
    /// Everything this machine has is below; only the phone or Zalo PC may have more.
    LocalEnd,
    /// Button that loads older messages.
    More { loading: bool },
    /// While the search of the conversation is open: nothing, or a note that names the text when no
    /// message matches.
    Search,
}

/// The list moving to its end.
enum Glide {
    /// New rows are measured first, for this many frames; then it takes this many seconds.
    Waiting(u8, f32),
    Moving(Follow),
}

/// "Đã xem" lighting up under the newest message sent from here.
#[derive(Default)]
struct Receipt {
    /// That message while it was not read yet.
    unread: Option<String>,
    /// When it was read, in the time of [`Chat::time`].
    read: Option<f64>,
}

/// The message list of the open conversation.
pub(super) struct Chat {
    /// Id of the conversation, and how many of its newest messages are drawn.
    pub(super) shown: (String, usize),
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
    /// How many messages match the search, while it narrows the rows.
    pub found: Option<usize>,
    pub latest_outgoing: Option<usize>,
    /// For the first message of a row, the loaded message it answers.
    pub quoted: HashMap<usize, usize>,
    /// Polls of a group, by the place of the message their card stands under.
    pub polls: HashMap<usize, PollPlace>,
    /// Names of the group's members, for its polls.
    names: Rc<HashMap<String, String>>,
    /// The highlighted message after a jump.
    pub jump: Option<JumpTarget>,
    /// The lookup of a message that takes long enough to be told.
    looks_long: Option<JumpRequest>,
    /// Frames left to bring that message to the middle.
    centering: u8,
    /// Draws again when the highlight starts to fade.
    fades: Option<Task<()>>,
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
    glide: Option<Glide>,
    /// Where the glide last put the list.
    drawn: Pixels,
    /// Messages on their way in.
    appear: AppearTracker,
    pub pops: ReactionPops,
    pub(super) typing: TypingTail,
    /// Height the typing bubble was last drawn with.
    typing_height: f32,
    receipt: Receipt,
    /// A message took the place of the typing bubble in this frame.
    replaced: bool,
    /// What the pointer can do to the messages.
    pub actions: Actions,
    pub texts: Texts,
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
            found: None,
            latest_outgoing: None,
            quoted: HashMap::new(),
            polls: HashMap::new(),
            names: Rc::default(),
            jump: None,
            looks_long: None,
            centering: 0,
            fades: None,
            guess: 0.0,
            guessed_at: px(0.0),
            look: (Look::default(), px(0.0)),
            older: AutoOlder::default(),
            seen: None,
            button: Slide::default(),
            glide: None,
            drawn: px(0.0),
            appear: AppearTracker::default(),
            pops: ReactionPops::default(),
            typing: TypingTail::default(),
            typing_height: 0.0,
            receipt: Receipt::default(),
            replaced: false,
            actions: Actions::default(),
            texts: Texts::default(),
            scrolled,
            epoch: now,
        }
    }

    /// The rows are older than the messages, also while something else covers them.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// The messages or something shown with them changed.
    pub fn changed(&mut self) {
        self.stale = true;
    }

    /// Match the rows to the messages of `thread` that `query` finds, keeping the reading position.
    fn sync(
        &mut self,
        (threads, locked): (&[Thread], &HashSet<String>),
        thread: &Thread,
        uin: &str,
        top: Top,
        (query, starred): (&str, bool),
    ) {
        self.stale = false;
        if thread.is_group {
            self.members.ensure(uin, &thread.id, threads, &thread.presentation.members, locked);
        }
        self.latest_outgoing = thread
            .messages
            .iter()
            .rposition(|m| m.is_outgoing && !is_system_notice_message(m) && !m.is_blank_placeholder());
        let found = is_filtering(query, starred)
            .then(|| filter_indices(&thread.messages, &mut VnQuery::new(query.trim()), starred));
        self.found = found.as_ref().map(Vec::len);
        let visible = match &found {
            Some(found) => VisibleRows::Picked(found),
            None => VisibleRows::tail(thread.messages.len(), self.shown.1),
        };
        self.polls = if thread.is_group { poll_places(&thread.messages, visible.iter()) } else { HashMap::new() };
        self.names = if self.polls.is_empty() { Rc::default() } else { Rc::new(self.members.names().clone()) };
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
        if self.top != top || top == Top::Search {
            self.top = top;
            self.list.remeasure_items(0..1);
        }
        self.rows = rows;
        let total: f32 = self.rows.iter().map(|row| estimate_height(row, self.width)).sum();
        self.guess = total / self.rows.len().max(1) as f32;
        self.guessed_at = px(0.0);
    }

    /// The rows at these places may have another height.
    pub fn measure_again(&self, places: impl Iterator<Item = usize>) {
        places.for_each(|place| self.list.remeasure_items(place + 1..place + 2));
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

    /// Distance the reader is from the newest message, none while the list goes there by itself.
    fn below(&self) -> Pixels {
        if self.glide.is_some() {
            px(0.0)
        } else {
            self.distance()
        }
    }

    fn distance(&self) -> Pixels {
        if self.list.is_following_tail() {
            return px(0.0);
        }
        (self.list.max_offset_for_scrollbar().y - self.above()).max(px(0.0))
    }

    /// Where the messages are on screen.
    pub fn view(&self) -> Bounds<Pixels> {
        self.list.viewport_bounds()
    }

    pub fn time(&self, now: Instant) -> f64 {
        now.duration_since(self.epoch).as_secs_f64()
    }

    /// Return to the newest message, over a moment unless animations are off.
    pub fn go_to_end(&mut self, motion: Motion) {
        self.centering = 0;
        if motion.enabled() {
            self.scrolled.set(false);
            self.drawn = self.above();
            self.glide = Some(Glide::Waiting(0, motion.secs(FOLLOW_SECS)));
        } else {
            self.list.set_follow_mode(FollowMode::Tail);
        }
    }

    fn move_glide(&mut self, now: Instant, window: &mut Window) {
        let time = self.time(now);
        if self.glide.is_none() {
            return;
        }
        let unit = pt_px(1.0, window);
        // Wheel steps towards the end, such as the last ones of a turn, change nothing.
        let left = self.scrolled.replace(false) && (self.list.is_following_tail() || self.above() < self.drawn - unit);
        if left || self.list.is_scrollbar_dragging() {
            self.glide = None;
            return;
        }
        let from = self.above() / unit;
        let glide = match &mut self.glide {
            Some(Glide::Waiting(frames @ 1.., _)) => {
                *frames -= 1;
                window.request_animation_frame();
                return;
            }
            Some(Glide::Waiting(_, secs)) => {
                let start = Follow::start(from, time, *secs);
                self.glide = Some(Glide::Moving(start));
                return self.move_glide(now, window);
            }
            Some(Glide::Moving(glide)) => glide,
            None => return,
        };
        let limit = self.list.viewport_bounds().size.height / unit * 0.5;
        let place = glide.offset(self.list.max_offset_for_scrollbar().y / unit, time, limit);
        if glide.done(time) {
            self.glide = None;
            self.list.set_follow_mode(FollowMode::Tail);
        } else {
            self.list.scroll_by(place * unit - self.above());
            self.drawn = self.above();
            window.request_animation_frame();
        }
    }
}

impl Chat {
    /// Announce the messages of `update` that the list will show for the first time.
    pub fn announce(&mut self, open: Option<&Thread>, update: &Thread, now: Instant) {
        let Some(open) = open.filter(|open| open.id == update.id && self.shown.0 == open.id) else { return };
        for message in update.messages.iter().filter(|message| is_new(&open.messages, message)) {
            self.appear.announce_at(message_key(message), Appear::Received, now);
        }
    }

    /// Announce a message sent from here, before it is added to the open conversation.
    pub fn announce_sent(&mut self, open: &Thread, message: &ChatMessage, now: Instant) {
        if self.shown.0 == open.id && is_new(&open.messages, message) {
            self.appear.announce_at(message_key(message), Appear::Sent, now);
        }
    }

    /// Start what was announced. Comes before the rows follow the messages.
    fn begin_motion(&mut self, motion: Motion, now: Instant, window: &mut Window) {
        let time = self.time(now);
        let started = self.appear.begin_frame_at(time, motion, now);
        if self.found.is_none() && (started.sent || (started.received && self.list.is_following_tail())) {
            self.list.pause_following_tail();
            self.scrolled.set(false);
            self.drawn = self.above();
            self.glide = Some(Glide::Waiting(1, motion.secs(FOLLOW_SECS)));
        }
        let pops = self.pops.moving(time, motion);
        if pops || self.appear.active() {
            window.request_animation_frame();
        }
        self.replaced = started.received;
    }

    /// Look of a row on its way in.
    fn entering(&self, row: &RowSpec, messages: &[ChatMessage], time: f64, motion: Motion) -> Option<RowMotion> {
        let covered = if let Some(Glide::Moving(glide)) = &self.glide { glide.gap() } else { 0.0 };
        let mut keys = row.messages.iter().filter_map(|at| messages.get(*at)).map(message_key);
        keys.find_map(|key| self.appear.row(key, time, motion, covered))
    }

    /// Follow whether the newest message sent from here was read.
    fn follow_receipt(&mut self, messages: &[ChatMessage], motion: Motion, now: Instant, window: &mut Window) {
        let time = self.time(now);
        let newest = self.latest_outgoing.and_then(|at| messages.get(at));
        let Some(newest) = newest else { return self.receipt = Receipt::default() };
        let key = message_key(newest);
        if newest.delivery != DeliveryState::Read {
            if self.receipt.unread.as_deref() != Some(key) {
                self.receipt = Receipt { unread: Some(key.to_owned()), read: None };
            }
        } else if let Some(unread) = self.receipt.unread.take() {
            self.receipt.read = (unread == key).then_some(time);
        }
        if self.receipt.read.is_some_and(|read| progress(read, time, motion.secs(READ_SECS)) < 1.0) {
            window.request_animation_frame();
        }
    }

    /// How bright the state of the newest message sent from here is.
    pub fn receipt_strength(&self, motion: Motion, now: Instant) -> f32 {
        let Some(read) = self.receipt.read else { return 1.0 };
        let p = progress(read, self.time(now), motion.secs(READ_SECS));
        let eased = if p < 0.5 { 2.0 * p * p } else { 1.0 - (2.0 - 2.0 * p).powi(2) * 0.5 };
        0.25 + 0.75 * eased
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
    pub(super) fn open_is_locked(&self, cx: &Context<Self>) -> bool {
        self.data.selected().is_some_and(|thread| {
            is_hidden_locked(self.settings.read(cx), &self.unlocked, &thread.id, thread.presentation.hidden)
        })
    }

    /// Distance of the messages from the newest one, in points; how many are drawn, and how many
    /// came below the reader.
    pub fn reading_place(&self, window: &Window) -> (f32, usize, usize) {
        let messages = self.data.selected().map_or(&[][..], |thread| &thread.messages);
        let news = self.chat.seen.as_ref().map_or(0, |seen| new_below(messages, seen));
        (self.chat.distance() / pt_px(1.0, window), self.chat.rows.len(), news)
    }

    /// Column of the open conversation.
    pub(super) fn render_chat(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let link = self.link_state();
        self.wake_chat(&link, cx);
        let column = div().flex().flex_col().flex_1().min_w_0().h_full().bg(through(&pal, pal.bg_chat_canvas));
        let column = column.children(self.link_strip(&link, window, cx)).children(self.download_strip(cx));
        if self.data.selected().is_none() {
            let hint = div().role_text(TextRole::Title).text_color(pal.text_muted);
            let hint = hint.child("Chọn một hội thoại bên trái để bắt đầu trò chuyện");
            return column.items_center().child(hint.mt(pt(120.0)));
        }
        if self.open_is_locked(cx) {
            self.message_menu.update(cx, |menu, cx| menu.forget(cx));
            return column.items_center().child(self.locked_card(cx));
        }
        if let Some(map) = self.map_pane(width, window, cx) {
            return column.child(map);
        }
        self.ask_about_peer();
        if self.settle_library(cx) {
            self.show_open(window, cx);
            let header = self.chat_header(width, window, cx);
            return column.child(header).child(self.render_library(width, window, cx));
        }
        self.follow_thread(width, window, cx);
        column
            .child(self.chat_header(width, window, cx))
            .children(self.friend_strip(width, window, cx))
            .children(self.update_strip(window, cx))
            .children(self.starred_strip(cx))
            .children(self.files_strip(cx))
            .children(self.chat_search_bar(width, window, cx))
            .children(self.stored_hits(window, cx))
            .children(self.return_bar(window, cx))
            .child(self.stream(window, cx))
            .child(self.composer(width, window, cx))
    }

    /// The open conversation is on screen.
    fn show_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.data.selected().map(|thread| thread.id.clone()) else { return };
        if self.chat.shown.0 != id {
            self.open_messages(id, cx);
        }
        self.read_open(window, cx);
    }

    /// Bring the message list up to date with the data and the reader.
    fn follow_thread(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.show_open(window, cx);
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
        let (motion, now) = (self.motion(cx), cx.background_executor().now());
        self.chat.begin_motion(motion, now, window);
        self.follow_jump(cx);
        self.follow_files(cx);
        self.sync_rows(cx);
        self.measure_file_lines();
        self.follow_typing(motion, now, window, cx);
        self.search_stored(cx);
        self.load_polls();
        self.chat.guess_heights(window);
        self.center_target(window, cx);
        self.chat.move_glide(cx.background_executor().now(), window);
        let messages = self.data.selected().map_or(&[][..], |thread| &thread.messages);
        self.chat.follow_receipt(messages, motion, now, window);
        self.count_seen();
        self.reach_older(window, cx);
    }

    /// Open or close the typing bubble below the newest message.
    fn follow_typing(&mut self, motion: Motion, now: Instant, window: &mut Window, cx: &Context<Self>) {
        let shows = self.settings.read(cx).show_typing_indicator && self.chat.found.is_none();
        let peer = self.data.typing.peer(&self.chat.shown.0, now).filter(|_| shows);
        let chat = &mut self.chat;
        let time = chat.time(now);
        chat.typing.update(peer, chat.replaced, time, motion);
        if chat.typing.moving() {
            window.request_animation_frame();
        }
        if chat.typing_height != chat.typing.height() {
            chat.typing_height = chat.typing.height();
            let last = chat.rows.len() + 1;
            chat.list.remeasure_items(last..last + 1);
        }
    }

    /// Ask what the page behind a link says when its card lacks it.
    fn ask_link_preview(&mut self, place: usize, cx: &mut Context<Self>) {
        if self.stored_only {
            return;
        }
        let first = self.chat.rows.get(place).and_then(|row| row.messages.first());
        let message = first.and_then(|at| self.data.selected()?.messages.get(*at));
        let Some((message, card)) = message.and_then(|message| Some((message, LinkCard::of(message)?))) else { return };
        if !self.asked_links.contains(&card.url) && wants_link_preview(message, |thumb| is_loaded(thumb, cx)) {
            self.asked_links.insert(card.url.clone());
            send(WorkerCmd::ParseLinkPreview { origin: self.stamp(), url: card.url });
        }
    }

    fn sync_rows(&mut self, cx: &Context<Self>) {
        let Some(thread) = self.data.threads.get(self.data.selected_thread_index) else { return };
        let top = if self.chat_search.is_open() || self.chat_search.starred_only() {
            Top::Search
        } else if thread.messages.len() <= self.chat.shown.1 && self.data.history_reached_start.contains(&thread.id) {
            Top::Start
        } else if thread.messages.len() <= self.chat.shown.1 && self.data.history_local_end.contains(&thread.id) {
            Top::LocalEnd
        } else {
            let in_memory = thread.messages.len() > self.chat.shown.1;
            Top::More { loading: !in_memory && self.data.hydrating_threads.contains(&thread.id) }
        };
        if self.chat.stale || self.chat.top != top {
            let query = self.chat_search.query(cx);
            let narrowed = (query.as_ref(), self.chat_search.starred_only());
            let threads = &self.data.threads;
            let locked = locked_threads(self.settings.read(cx), &self.unlocked, threads);
            self.chat.sync((threads, &locked), thread, &self.account.uin, top, narrowed);
            self.chat_search.messages_changed(&thread.messages);
        }
    }

    /// Forget what can be read again from this machine. For a window that nobody uses.
    pub fn save_memory(&mut self) {
        let open = self.data.selected().map(|thread| thread.id.clone());
        self.data.compact(open.as_deref());
    }

    /// Start showing the messages of the conversation that was opened.
    fn open_messages(&mut self, id: String, cx: &mut Context<Self>) {
        self.only_starred(false, cx);
        self.info.picks_vanish = false;
        self.data.compact(Some(&id));
        let look = self.chat.look;
        self.chat = Chat { shown: (id, CHAT_RENDER_STEP), look, ..Chat::new(cx.background_executor().now()) };
        if self.stored_only {
            if let Some(request) = self.data.local_history_wanted(&self.account.uin, account_epoch()) {
                self.ask_stored(request.up_to(CHAT_RENDER_STEP));
            }
            return;
        }
        let Some(thread) = self.data.selected() else { return };
        let (known, start) = (self.data.hydrated_threads.contains(&thread.id), &self.data.history_reached_start);
        if should_auto_hydrate_thread(true, thread.messages.len(), known, start.contains(&thread.id)) {
            self.ask_history(false);
        }
    }

    /// Ask for stored messages of the open conversation. Returns whether an answer will come.
    fn ask_stored(&mut self, request: LocalHistoryRequest) -> bool {
        let command = WorkerCmd::LoadLocalHistory(request.clone());
        let asked = send_command(command);
        if asked {
            self.data.local_history_asked(request);
        }
        asked
    }

    /// Ask for messages of the open conversation, stored here or, for groups and "Cloud của tôi", on
    /// the server. `older`: the ones before those in memory, for the user.
    pub(super) fn ask_history(&mut self, older: bool) {
        let Some(thread) = self.data.selected().filter(|thread| !thread.id.is_empty()) else { return };
        let id = thread.id.clone();
        if self.data.hydrating_threads.contains(&id) && !older {
            return;
        }
        let command = WorkerCmd::LoadGroupHistory {
            group_id: id.clone(),
            is_group: thread.is_group,
            have: thread.messages.len(),
            user_initiated: older,
        };
        if send_command(command) {
            self.data.hydrating_threads.insert(id);
        }
    }

    /// Ask for messages before the ones in memory.
    pub(super) fn ask_older(&mut self) {
        if !self.stored_only {
            return self.ask_history(true);
        }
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
        if !window.is_window_active() {
            return;
        }
        if !self.data.stays_unread(&id) {
            self.data.kept_unread = None;
            if self.data.unread_counts.contains_key(&id) || self.data.reaction_unread_counts.contains_key(&id) {
                self.data.mark_read(&id, &self.account.uin);
                self.show_unread(window, cx);
                self.refresh(cx);
            }
            self.take_back_mark(&id);
        }
        if self.page() == Page::Messages {
            self.report_seen(&id, cx);
        }
    }

    /// Tell the server that the new messages of a conversation were read, once for each, so that
    /// the phone stops counting them.
    pub(super) fn report_seen(&mut self, id: &str, cx: &Context<Self>) {
        if self.stored_only || self.settings.read(cx).block_seen {
            return;
        }
        let Some(SeenReport { is_group, targets, newest }) = self.data.seen_report(id) else { return };
        let command = WorkerCmd::SendSeen { origin: self.stamp(), thread_id: id.to_owned(), is_group, targets };
        if send_command(command) {
            self.data.seen_sent.insert(id.to_owned(), newest);
        }
    }

    /// Mark a conversation as read or unread, here and on the server. Reading is reported again even
    /// if this session already did, so that the menu also retries a receipt that had no effect.
    pub(super) fn mark_unread(&mut self, id: &str, unread: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.data.threads.iter().any(|thread| thread.id == id) {
            return;
        }
        if unread {
            self.data.mark_unread(id);
            cx.emit(WorkspaceEvent::Told("Đã đánh dấu chưa đọc".to_owned()));
        } else {
            self.data.mark_read(id, &self.account.uin);
            self.data.seen_sent.remove(id);
            self.data.marked_unread.remove(id);
            self.report_seen(id, cx);
        }
        self.send_unread_mark(id, unread);
        self.show_unread(window, cx);
        self.refresh(cx);
    }

    /// A conversation was read: take back the mark that somebody set on it by hand, here or on
    /// another device, because the receipt does not.
    pub(super) fn take_back_mark(&mut self, id: &str) {
        if self.data.marked_unread.remove(id) {
            self.send_unread_mark(id, false);
        }
    }

    /// Set or take back the mark of a conversation on the server.
    fn send_unread_mark(&self, id: &str, unread: bool) {
        let Some(thread) = self.data.threads.iter().find(|thread| thread.id == id) else { return };
        if let Some(tx) = WORKER_TX.get().filter(|_| !self.stored_only) {
            let (origin, is_group) = (self.stamp(), thread.is_group);
            let _ = tx.send(WorkerCmd::MarkThreadUnread { origin, thread_id: id.to_owned(), is_group, unread });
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
    fn reach_older(&mut self, window: &Window, cx: &Context<Self>) {
        let unit = pt_px(1.0, window);
        let chat = &mut self.chat;
        let viewport = chat.list.viewport_bounds().size.height;
        let Some(thread) = self.data.threads.get(self.data.selected_thread_index) else { return };
        let step = chat.older.step(OlderView {
            thread_id: &thread.id,
            above: chat.above() / unit,
            viewport_h: viewport / unit,
            reading: viewport > px(0.0) && chat.below() > px(1.0) && chat.found.is_none(),
            more_in_memory: thread.messages.len() > chat.shown.1,
            reached_start: self.data.history_reached_start.contains(&thread.id)
                || self.data.history_local_end.contains(&thread.id),
            loading: self.data.hydrating_threads.contains(&thread.id),
            have: thread.messages.len(),
        });
        match step {
            OlderStep::Nothing => return,
            OlderStep::Widen => self.widen(),
            OlderStep::Load => self.ask_older(),
        }
        self.sync_rows(cx);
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
            let stored = "Đang đọc tin nhắn cũ đã lưu trên máy này…";
            if self.stored_only { stored } else { "Đang tải tin nhắn cũ…" }.to_owned()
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

    /// Every stored message of a 1-1 conversation of `uin` was delivered.
    pub fn history_at_local_end(&mut self, uin: &str, thread_id: String, cx: &mut Context<Self>) {
        if uin == self.account.uin {
            self.data.history_local_end.insert(thread_id);
            cx.notify();
        }
    }

    /// The note about the end of the stored messages stands above the conversation.
    pub fn at_local_end(&self) -> bool {
        self.chat.top == Top::LocalEnd
    }

    /// Load the polls on screen that are not known yet or that something happened to.
    fn load_polls(&mut self) {
        let account = self.stamp();
        for place in self.chat.polls.values() {
            if let Some(command) = self.data.poll_wanted(place, &account) {
                send(command);
            }
        }
    }

    pub(super) fn poll_card(&self, place: &PollPlace, words: MessageTexts, cx: &Context<Self>) -> PollCard {
        let state = Rc::new(self.data.polls.get(&place.poll_id).cloned().unwrap_or_default());
        let viewer = PollViewer {
            uid: self.account.uin.clone(),
            names: self.chat.names.clone(),
            now_ms: crate::login::unix_now() * 1000,
        };
        let (view, id) = (cx.weak_entity(), place.poll_id.clone());
        PollCard::new(format!("poll-{id}"), place.question.clone(), state, viewer, move |action, _, cx| {
            let _ = view.update(cx, |view, cx| {
                if action == PollCardAction::End {
                    return view.ask_to_end_poll(&id, cx);
                }
                let account = view.stamp();
                if let Some(command) = view.data.poll_action(id.clone(), action, &account) {
                    send(command);
                }
                cx.notify();
            });
        })
        .texts(move |text| words.written(text))
    }

    pub(super) fn stamp(&self) -> AccountStamp {
        AccountStamp::new(self.account.uin.clone(), account_epoch())
    }

    /// A poll came for `origin`.
    pub fn poll_loaded(
        &mut self,
        origin: &AccountStamp,
        poll_id: String,
        result: Result<PollDetail, String>,
        cx: &mut Context<Self>,
    ) {
        if result_applies(origin, &self.account.uin, account_epoch()) {
            self.data.poll_loaded(poll_id, result);
            cx.notify();
        }
    }

    /// The server answered a vote made for `origin`.
    pub fn poll_voted(
        &mut self,
        origin: &AccountStamp,
        poll_id: String,
        result: Result<Vec<PollOption>, String>,
        cx: &mut Context<Self>,
    ) {
        if result_applies(origin, &self.account.uin, account_epoch()) {
            cx.emit(WorkspaceEvent::Told(self.data.poll_voted(poll_id, result)));
            cx.notify();
        }
    }

    /// The full card of an official account came for the message `msg_id`.
    pub fn oa_card_loaded(&mut self, msg_id: &str, card: &OaRichCard, cx: &mut Context<Self>) {
        pictures::oa_card_came(msg_id, cx);
        for id in self.data.oa_card_loaded(msg_id, card) {
            pictures::oa_card_came(&id, cx);
        }
        self.chat.changed();
        cx.notify();
    }

    /// Goes to the message that `msg` answers.
    pub(super) fn jumps_to(msg: &ChatMessage, cx: &Context<Self>) -> ClickHandler {
        let (reference, from) = (message_reply_reference(msg).unwrap_or_default(), msg.id.clone());
        Self::on_click(cx, move |view, _, cx| view.open_message(&reference, Some(from.clone()), cx))
    }

    /// Scroll to the message `reference` of the open conversation, reading it from the database when
    /// it is not loaded. `from`: the message to come back to.
    pub(super) fn open_message(&mut self, reference: &str, from: Option<String>, cx: &mut Context<Self>) {
        let Some(thread) = self.data.selected() else { return };
        match QuoteIndex::build(&thread.messages).lookup(&thread.messages, reference) {
            QuoteLookup::Unique(_) => self.start_jump(reference.to_owned(), from, cx),
            QuoteLookup::Duplicate => cx.emit(WorkspaceEvent::Told(AMBIGUOUS_MESSAGE.to_owned())),
            QuoteLookup::Missing => {
                let (id, anchors) = (&thread.id, anchor_ids(&thread.messages));
                let (epoch, coverage) = (account_epoch(), history_coverage::generation(id));
                let request = self.jumps.begin(&self.account.uin, id, epoch, coverage, reference, from);
                self.look_up(request, anchors, cx);
            }
        }
        cx.notify();
    }

    fn look_up(&mut self, request: JumpRequest, anchors: Vec<String>, cx: &mut Context<Self>) {
        self.chat.looks_long = None;
        if !send_command(WorkerCmd::LoadAroundMessage { request: request.clone(), anchors }) {
            return self.jumps.not_sent();
        }
        cx.spawn(async move |view, cx| {
            cx.background_executor().timer(Duration::from_secs_f32(LOOKING_AFTER_SECS)).await;
            let _ = view.update(cx, |view, cx| {
                if view.jumps.pending() == Some(&request) {
                    view.chat.looks_long = Some(request);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Whether the messages say that the one a jump leads to is being looked up.
    pub fn says_it_looks(&self) -> bool {
        self.chat.looks_long.is_some()
            && self.jumps.pending() == self.chat.looks_long.as_ref()
            && self.jumps.looks_in(&self.chat.shown.0)
    }

    /// Note over the messages while the message of a jump is looked up in the store.
    fn search_note(&self, cx: &Context<Self>) -> Option<Div> {
        let pal = palette(cx);
        let note = div().px(pt(9.0)).py(pt(4.0)).rounded(pt(12.0)).bg(pal.bg_elevated).border(pt(1.0));
        let note = note.border_color(pal.border).role_text(TextRole::Label).text_color(pal.text_secondary);
        let place = div().absolute().top(pt(10.0)).left_0().right_0().flex().justify_center();
        self.says_it_looks().then(|| place.child(note.child(LOOKING)))
    }

    fn start_jump(&mut self, reference: String, from: Option<String>, cx: &mut Context<Self>) {
        const HIGHLIGHT_SECS: u64 = 3;
        self.end_chat_search(cx);
        self.only_starred(false, cx);
        let Some(id) = self.data.selected().map(|thread| thread.id.as_str()) else { return };
        if let Some(from) = from.filter(|from| *from != reference) {
            self.jumps.set_return_point(id, &from);
        }
        self.data.quote_jump = Some(QuoteJump::new(id, reference, HIGHLIGHT_SECS));
        self.chat.glide = None;
    }

    /// The stored messages around the one looked for came.
    pub fn around_loaded(&mut self, request: &JumpRequest, outcome: JumpOutcome, cx: &mut Context<Self>) {
        let Some(id) = self.data.selected().map(|thread| thread.id.clone()) else { return };
        let coverage = history_coverage::generation(&id);
        let Some(done) = self.jumps.finish(request, &self.account.uin, &id, account_epoch(), coverage) else { return };
        match outcome {
            JumpOutcome::Loaded { thread, .. } => {
                self.data.add_jump_block(*thread);
                self.chat.changed();
                let messages = self.data.selected().map_or(&[][..], |thread| &thread.messages);
                match QuoteIndex::build(messages).lookup(messages, &done.request.reference) {
                    QuoteLookup::Unique(_) => self.start_jump(done.request.reference, done.from, cx),
                    QuoteLookup::Duplicate => cx.emit(WorkspaceEvent::Told(AMBIGUOUS_MESSAGE.to_owned())),
                    QuoteLookup::Missing => cx.emit(WorkspaceEvent::Told(MISSING_MESSAGE.to_owned())),
                }
            }
            JumpOutcome::Missing => cx.emit(WorkspaceEvent::Told(MISSING_MESSAGE.to_owned())),
            JumpOutcome::Ambiguous => cx.emit(WorkspaceEvent::Told(AMBIGUOUS_MESSAGE.to_owned())),
            JumpOutcome::TooFar { target_ts } => cx.emit(WorkspaceEvent::Told(too_far_message(target_ts))),
            JumpOutcome::Failed => cx.emit(WorkspaceEvent::Warned(FAILED_MESSAGE.to_owned())),
        }
        cx.notify();
    }

    pub(super) fn motion(&self, cx: &Context<Self>) -> Motion {
        let settings = self.settings.read(cx);
        Motion::new(settings.animations_enabled, settings.normalized_animation_speed())
    }

    /// Draw the message of a jump, and highlight it until its time is over.
    fn follow_jump(&mut self, cx: &mut Context<Self>) {
        let before = self.chat.jump.take();
        self.chat.jump = self.data.jump_target(self.motion(cx));
        let Some(target) = self.chat.jump else {
            self.chat.fades = None;
            // The reader who ended up at the newest message follows the next ones again.
            if before.is_some() && self.chat.below() <= px(1.0) {
                self.chat.list.set_follow_mode(FollowMode::Tail);
            }
            return;
        };
        if let Some(jump) = self.data.quote_jump.as_mut().filter(|jump| jump.scroll_pending) {
            jump.scroll_pending = false;
            self.chat.centering = CENTERING_FRAMES;
        }
        let count = self.data.selected().map_or(0, |thread| thread.messages.len());
        let drawn = render_limit_for_target(self.chat.shown.1, count, target.index);
        if drawn != self.chat.shown.1 {
            self.chat.shown.1 = drawn;
            self.chat.changed();
        }
        let wait = Duration::from_secs_f32(target.changes_in.max(0.016));
        self.chat.fades = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(wait).await;
            let _ = view.update(cx, |_, cx| cx.notify());
        }));
    }

    /// Bring the message of a jump to the middle. The height of the rows around it is only known
    /// once they were drawn, so this takes a few frames.
    fn center_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chat = &mut self.chat;
        let Some(target) = chat.jump.filter(|_| chat.centering > 0) else { return };
        let first = chat.centering == CENTERING_FRAMES;
        if (chat.scrolled.replace(false) && !first) || chat.list.is_scrollbar_dragging() {
            chat.centering = 0;
            return;
        }
        let Some(item) = chat.rows.iter().position(|row| row.messages.contains(&target.index)).map(|row| row + 1)
        else {
            chat.centering = 0;
            return;
        };
        chat.centering -= 1;
        if first {
            chat.list.scroll_to(ListOffset { item_ix: item, offset_in_item: px(0.0) });
        } else {
            let view = chat.list.viewport_bounds();
            let off = chat.list.bounds_for_item(item).map(|row| row.center().y - view.center().y);
            match off {
                Some(off) if off.abs() < px(1.0) => chat.centering = 0,
                Some(off) => chat.list.scroll_by(off),
                None => {}
            }
        }
        if chat.centering > 0 {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
    }

    /// Bar that leads back to where the reader was before a jump.
    fn return_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        const HINT: &str = "Về lại tin nhắn trước khi nhảy tới tin gốc";
        self.jumps.return_point(&self.chat.shown.0)?;
        let pal = palette(cx);
        let back = Self::on_click(cx, |view, _, cx| {
            if let Some(point) = view.jumps.take_return_point() {
                view.open_message(&point.reference, None, cx);
            }
        });
        let back = Press::new("jump-back", "Quay lại chỗ đang đọc")
            .tooltip(Some(HINT.into()))
            .on_click(Some(back))
            .render(window, cx)
            .px(pt(7.0))
            .py(pt(3.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .role_text(TextRole::Label)
            .text_color(pal.text_secondary)
            .child("↩ Quay lại chỗ đang đọc");
        let hide = Self::on_click(cx, |view, _, cx| {
            view.jumps.take_return_point();
            cx.notify();
        });
        let hide = Press::new("jump-hide", "Ẩn")
            .tooltip(Some("Ẩn".into()))
            .on_click(Some(hide))
            .render(window, cx)
            .px(pt(4.0))
            .text_color(pal.text_muted)
            .child(icon(lucide::X, type_scale::size(TextRole::Label)));
        let bar = div().flex().flex_none().items_center().justify_between().w_full().px(pt(SIDE)).py(pt(6.0));
        let bar = bar.mt(pt(STRIP_GAP)).bg(pal.bg_sidebar).border(pt(1.0)).border_color(pal.border);
        Some(bar.child(back).child(hide))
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
        let area = area.child(messages.size_full()).child(check.absolute().size_0());
        let area = self.with_actions(area, window, cx).child(scrolling::bar(&state, window, cx));
        area.children(self.jump_button(window, cx)).children(self.search_note(cx))
    }

    fn stream_item(&mut self, place: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let item = div().w_full().pl(pt(SIDE)).pr(pt(SIDE + BAR_ROOM));
        if place == 0 {
            return item.pt(pt(TOP_EDGE)).child(self.stream_top(window, cx)).into_any_element();
        }
        if place > self.chat.rows.len() {
            let height = self.chat.typing_height;
            let typing = div().w_full().h(pt(height)).overflow_hidden().children(self.typing_bubble(cx));
            return item.h(pt(EDGE + 1.0 + height)).child(typing).into_any_element();
        }
        self.ask_link_preview(place - 1, cx);
        self.ask_about_card(place - 1);
        let (motion, time) = (self.motion(cx), self.chat.time(cx.background_executor().now()));
        let row = self.message_row(place - 1, self.chat.width, window, cx);
        let messages = self.data.selected().map_or(&[][..], |thread| &thread.messages);
        let spec = self.chat.rows.get(place - 1);
        let look = spec.and_then(|spec| self.chat.entering(spec, messages, time, motion));
        let row = row.map(|row| match look {
            Some(look) => row.relative().top(pt(look.rise)).opacity(look.opacity),
            None => row,
        });
        // Without an id of the row, its buttons share their state with those of the other rows, and only
        // the first on screen gets its clicks.
        item.id(("row", place)).children(row).into_any_element()
    }

    fn stream_top(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let line = div().w_full().flex().justify_center();
        if self.chat.rows.is_empty() && self.data.selected().is_none_or(|thread| thread.messages.is_empty()) {
            let text = line.pt(pt(60.0)).role_text(TextRole::Body).text_color(pal.text_muted);
            return text.child("Chưa có tin nhắn trong cuộc trò chuyện này.");
        }
        match self.chat.top {
            Top::Search if self.chat.found == Some(0) && !self.chat_search.query(cx).trim().is_empty() => {
                let query = self.chat_search.query(cx);
                let text = line.pt(pt(56.0)).role_text(TextRole::Body).text_color(pal.text_muted);
                text.child(format!("Không tìm thấy tin nhắn nào khớp từ khóa \"{}\".", query.trim()))
            }
            Top::Search => line,
            Top::Start => {
                let text = line.py(pt(8.0)).role_text(TextRole::Caption).text_color(pal.text_muted);
                text.child(if self.stored_only {
                    "— Đây là tin nhắn cũ nhất đã lưu trên máy này —"
                } else {
                    "— Đây là tin nhắn đầu tiên của cuộc trò chuyện —"
                })
            }
            Top::LocalEnd => {
                const LINK: &str = "Lấy tin cũ hơn từ điện thoại hoặc Zalo PC";
                let link = Press::new("chat-older-elsewhere", LINK)
                    .role(Role::Link)
                    .on_click(Some(Self::on_click(cx, |_, _, cx| cx.emit(WorkspaceEvent::SyncSettings))))
                    .render(window, cx)
                    .text_color(pal.text_primary)
                    .hover(|link| link.underline())
                    .child(LINK);
                let note = div().text_color(pal.text_muted).child("— Đã hết tin nhắn lưu trên máy —");
                let both = line.flex_col().items_center().py(pt(8.0));
                both.role_text(TextRole::Caption).child(note).child(link)
            }
            Top::More { loading } => {
                let text = if loading { "Đang tải tin nhắn cũ…" } else { "Tải thêm tin nhắn cũ" };
                let hint = if self.stored_only {
                    "Xem thêm tin nhắn cũ đã lưu trên máy này"
                } else {
                    "Hiện thêm tin cũ đã lưu trên máy; hết thì tải từ Zalo"
                };
                let button = Press::new("chat-older", text)
                    .radius(12.0)
                    .tooltip(Some(hint.into()))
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
        let motion = self.motion(cx);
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
        let click = Self::on_click(cx, move |view, _, cx| {
            view.chat.go_to_end(motion);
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
        Some(div().absolute().right(pt(BAR_ROOM + 22.0)).bottom(pt(16.0)).occlude().opacity(strength).child(button))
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
                view.after_pin = None;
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

/// Whether the preview picture of a link is there or may still come.
fn is_loaded(thumb: &str, cx: &mut App) -> bool {
    !matches!(pictures::picture(thumb_cache_key(thumb), thumb, cx), pictures::Shown::Missing)
}

/// Whether the preview picture of a link is there.
pub(super) fn is_shown(thumb: &str, cx: &mut App) -> bool {
    matches!(pictures::picture(thumb_cache_key(thumb), thumb, cx), pictures::Shown::Ready(..))
}

pub(super) fn send(command: WorkerCmd) {
    send_command(command);
}
