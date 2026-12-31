//! Main screen of a signed-in account: navigation, conversation list and the page beside them.

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, AppContext, Context, DragMoveEvent, Empty, Entity, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, Render, RenderImage, StatefulInteractiveElement, Styled, Subscription, Task, Window,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::VirtualListScrollHandle;

use crate::account_manager::{account_epoch, AccountStamp};
use crate::account_reset::BEING_WIPED;
use crate::app_core::events::{GuiEvent, GuiTx};
use crate::app_core::model::arrivals::{
    publish_known_threads, watch_new_conversation, watch_vanishing, DeleteMarks, Turn,
};
use crate::app_core::model::calls::Callee;
use crate::app_core::model::contact_cards::ContactCards;
use crate::app_core::model::document_previews::DocumentPreviews;
use crate::app_core::model::feed::is_on;
use crate::app_core::model::friendship;
use crate::app_core::model::group_invite::GroupInvite;
use crate::app_core::model::hidden_pin::{show_all, PinTask};
use crate::app_core::model::inbox::{
    is_hidden, is_hidden_locked, is_phone_query, startup_selected_thread_index, Inbox, Labels, ThreadFilter,
};
use crate::app_core::model::phone_book::PhoneBook;
use crate::app_core::model::phone_lookup::{new_conversation, stored_vanish};
use crate::app_core::model::print_work::PrintAsk;
use crate::app_core::model::profile_sheet::{chat_opened, new_chat};
use crate::app_core::model::stored_list::{apply_settings, friend_ids, Account, StoredList};
use crate::app_core::model::threads::ThreadDataState;
use crate::app_core::model::translations::Translations;
use crate::app_core::model::updates::Updates;
use crate::app_core::settings::AppSettings;
use crate::app_core::worker::WorkerCmd;
use crate::chat::PhoneLookupResult;
use crate::chat::{
    cloud_thread_position, resolve_split_priority_inbox_for_uin, ArchivedMembershipState, SidebarMember,
    SplitPriorityOptimisticState, Thread, VanishSetting,
};
use crate::chat_motion::RowFill;
use crate::gpui_ui::components::context_menu::MenuState;
use crate::gpui_ui::components::detail_pane::Floor;
use crate::gpui_ui::components::press::ClickHandler;
use crate::gpui_ui::files::Files;
use crate::gpui_ui::main_window;
use crate::gpui_ui::pictures;
use crate::gpui_ui::recordings::{Recordings, RecordingsEvent};
use crate::gpui_ui::theme::{palette, pt, pt_px, sheet, view_size};
use crate::gpui_ui::toasts::ToastAction;
use crate::history_jump::JumpState;
use crate::labels::LabelSet;
use crate::login::unix_now;
use crate::message_search::{search_store, DEBOUNCE_SECS};
use crate::native_notifications::AuthorizationState;
use crate::persist_queue::PersistLedger;
use crate::thread_draft::LoadedDrafts;
use crate::ui_core::document_viewer::{Document, DocumentView};
use crate::ui_core::navigation::{
    animated_left_nav_width, bare_arrow_steps_allowed, next_conversation, thread_steps_allowed, Direction, Page,
};
use crate::ui_core::photo_viewer::GalleryPhoto;
use crate::ui_core::thread_row::window_title;
use crate::ui_core::toast::ToastKind;
use crate::ui_core::workspace_layout::{
    conversation_sidebar_widths, sheet_gap, workspace_breakpoints, WorkspaceBreakpoints,
};
use crate::unread::{reconcile_muted_threads_with_threads, unread_counts_from_read_points};

use super::backup_work::BackupWork;
use super::chat::{send, Chat};
use super::chat_search::ChatSearch;
use super::chat_tools::ToolDesk;
use super::cloud_library::LibraryPage;
use super::composer::ComposeBox;
use super::contacts::ContactsPage;
use super::corner_popup::CornerPopup;
use super::drive_work::DriveWork;
use super::google_open::GoogleWork;
use super::feed::FeedPage;
use super::group_admin::GroupAdminState;
use super::group_workspace::GroupWork;
use super::inbox::ListContent;
use super::incoming::{Alert, Changed, Seat};
use super::info_panel::{InfoPanel, Placed};
use super::label_manager::LabelWork;
use super::map_pane::PlaceMap;
use super::message_ops::{MessageAsk, MessageOps};
use super::notes_page::NotesPage;
use super::planned::PlannedWork;
use super::selected_text::SelectsText;
use super::stickers::StickerBox;
use super::sync_work::SyncWork;
use super::tasks_page::TasksPage;
use super::thread_removal::{Removals, ThreadAsk};
use super::thread_scripts::ScriptWork;
use crate::app_core::model::saved::SavedBox;

/// Which conversations are in "Khác" and whether the server told, handed from one main screen to the
/// next.
pub struct InboxSplit(ArchivedMembershipState, SplitPriorityOptimisticState, bool);

/// Time the navigation takes to open at normal animation speed.
const NAV_SLIDE_SECS: f32 = 0.16;
/// Window size that leaves the narrow layout.
const ROOMY_WINDOW: (f32, f32) = (1000.0, 640.0);
/// What only works after signing in again.
pub(super) const LOGIN_ENDED: &str = "Phiên đăng nhập đã hết hạn. Vui lòng đăng nhập lại.";
/// Width of the edge that resizes the list.
const GRIP: f32 = 8.0;

pub enum WorkspaceEvent {
    /// Call somebody, and what the window of the call says first.
    Call(Callee, &'static str),
    /// The button of the settings was clicked.
    Settings,
    /// The button of the sync was clicked.
    SyncMenu,
    /// The settings about reading messages over.
    SyncSettings,
    /// The settings about backups and files on Drive.
    BackupSettings,
    /// The settings about who can find the account and add it.
    PrivacySettings,
    /// Close the app and start it again, to put a restored backup in place.
    StartAgain,
    /// Put the new release in place, after its download unless it is here already.
    InstallUpdate,
    /// The menu of the account was asked for.
    AccountMenu,
    /// Find an account by its phone number: the one in the search box at once if `ask`.
    LookUp { ask: bool },
    /// Something the user did, in words for them.
    Told(String),
    /// Something that may surprise the user.
    Warned(String),
    /// Something that did not work.
    Failed(String),
    /// The same with a button that does something about it.
    Offered { text: String, kind: ToastKind, action: ToastAction },
    /// Something came that the user should notice.
    Alert(Alert),
    /// The conversation with this id opens only with the PIN of hidden ones.
    AskPin(String),
    /// The same before it is no longer hidden.
    AskPinToShow(String),
    /// Manage the labels, starting with a new one if `create`.
    ManageLabels { create: bool },
    /// Manage the folders of the list.
    ManageFolders,
    /// A folder of "Kho" needs a name, or its deletion a confirmation.
    AskFolder,
    /// A dialog about a message is wanted.
    AskMessage(MessageAsk),
    /// A dialog about a conversation is wanted.
    AskThread(ThreadAsk),
    /// Photos to look at, and the place of the one to start with.
    ShowPhoto(Rc<[GalleryPhoto]>, usize),
    /// A photo to print.
    Print(PrintAsk),
    /// A document to look at, and how it was looked at last.
    ShowDocument(Arc<Document>, DocumentView),
    /// The box that adds a task from anywhere.
    CaptureTask,
    /// A task was made from one line, which can be undone.
    TaskMade { text: String, account: String, id: i64, revision: i64 },
}

/// Something opening or closing over time, such as the navigation.
#[derive(Default)]
pub(super) struct Slide {
    /// Whether it opens, how far it was when it started, and when that was.
    turn: Option<(bool, f32, Instant)>,
}

impl Slide {
    /// How far it is open now, from 0 to 1, on its way to `open`. `lasts` is the time of a full turn.
    pub fn progress(&mut self, open: bool, lasts: f32, now: Instant) -> f32 {
        let end = if open { 1.0 } else { 0.0 };
        let Some((opens, from, since)) = self.turn else {
            self.turn = Some((open, end, now));
            return end;
        };
        let moved = if lasts > 0.0 { now.duration_since(since).as_secs_f32() / lasts } else { 1.0 };
        let at = if opens { (from + moved).min(1.0) } else { (from - moved).max(0.0) };
        if opens != open {
            self.turn = Some((open, at, now));
        }
        at
    }
}

/// Dragged edge of the conversation list.
struct ListEdge;

impl Render for ListEdge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// Measures of the columns in the frame being drawn.
#[derive(Clone, Copy)]
pub(super) struct Columns {
    pub breakpoints: WorkspaceBreakpoints,
    /// The navigation shows labels.
    pub nav_wide: bool,
    pub nav_width: f32,
    pub list_width: f32,
    /// Height below the title bar.
    pub height: f32,
    /// Room the depth style leaves right of and below the contents. A page with a list of its own
    /// beside its contents places the sheet itself.
    pub gap: f32,
}

pub struct Workspace {
    pub(super) settings: Entity<AppSettings>,
    pub(super) files: Entity<Files>,
    pub(super) recordings: Entity<Recordings>,
    pub(super) corner: Entity<CornerPopup>,
    pub(super) account: Account,
    pub(super) data: ThreadDataState,
    pub(super) labels: Option<LabelSet>,
    pub(super) label_work: LabelWork,
    /// Labels the list is narrowed to.
    pub(super) picked_labels: Vec<i64>,
    /// The message box, and the drafts of the other conversations.
    pub(super) compose: ComposeBox,
    pub(super) stickers: StickerBox,
    /// Where the message box and the small bars of a note and a task start.
    pub(super) floor: Floor,
    /// Drafts of this account from the screen before this one, newer than the stored ones.
    pub(super) kept_drafts: Option<LoadedDrafts>,
    pub(super) friend_ids: HashSet<String>,
    pub(super) archived: ArchivedMembershipState,
    /// Whether the list is split into "Ưu tiên" and "Khác", as the server knows it.
    pub(super) split_priority: SplitPriorityOptimisticState,
    /// Messages deleted here, which must not come back with a later batch.
    /// Another account is being opened.
    pub(super) switching: bool,
    /// Reading messages over from elsewhere.
    pub(super) sync: SyncWork,
    pub(super) backup: BackupWork,
    pub(super) drive: DriveWork,
    pub(super) google: GoogleWork,
    /// Newer releases, which every account shares.
    pub(super) updates: Entity<Updates>,
    /// Whether macOS lets the app show notifications, once asked.
    pub(in crate::gpui_ui) notification_access: Entity<AuthorizationState>,
    /// Where work in the background tells its results.
    pub(super) events: GuiTx,
    pub(super) delete_marks: DeleteMarks,
    /// What of the conversations was already written.
    pub(super) ledger: PersistLedger,
    /// Writes everything again after a failed write.
    pub(super) save_again: Option<gpui::Task<()>>,
    /// Conversations whose data is being deleted.
    pub(super) removals: Removals,
    /// The open "Thêm thành viên" dialog.
    pub(super) invite: Option<GroupInvite>,
    pub(super) group_admin: GroupAdminState,
    /// Polls, shared reminders and what else windows of their own ask of Zalo.
    pub(super) desk: ToolDesk,
    /// The panel with the details of the open conversation.
    pub(super) info: InfoPanel,
    /// Account turn that is shown. A login under way starts the next one before this screen closes.
    turn: u64,
    /// The stored list is shown.
    pub(super) loaded: bool,
    /// The login of the account ended: only what is stored on this machine can be read.
    pub(super) stored_only: bool,
    /// The settings window is over this one.
    pub(super) settings_open: bool,
    pub(super) sync_open: bool,
    /// What came before it, to apply afterwards: saving earlier would put a partial list in the
    /// place of the stored one.
    pub(super) early: Vec<(GuiEvent, Seat)>,
    /// Redraws the chat when it changes by itself.
    pub(super) chat_wakes: Option<Task<()>>,
    /// The next step of the typing dots is on its way.
    pub(super) hopping: Cell<bool>,
    /// Links whose page was asked for what their card shows.
    pub(super) asked_links: HashSet<String>,
    /// Who the contact cards are about.
    pub(super) cards: ContactCards,
    /// Redraws when nobody is typing any more.
    pub(super) typing_ends: Option<Task<()>>,
    /// Hidden conversations opened with the PIN in this session.
    pub(super) unlocked: HashSet<String>,
    /// The message to show once the PIN opened its conversation, which comes first.
    pub(super) after_pin: Option<(String, String)>,
    /// Last text checked against that PIN, and the answer.
    pub(super) pin_checked: (String, bool),
    pub(super) filter: ThreadFilter,
    pub(super) page: Page,
    pub(super) contacts: ContactsPage,
    /// The address book the user imported for this account.
    pub(super) phone_book: PhoneBook,
    pub(super) feed: FeedPage,
    pub(super) library: LibraryPage,
    pub(super) tasks: TasksPage,
    pub(super) notes: NotesPage,
    /// The page last drawn, which an open note or task was on.
    pub(super) drawn_page: Page,
    /// The open task lies over the open note.
    pub(super) task_in_front: bool,
    /// Width of the navigation when last drawn.
    nav_width: f32,
    /// The stored messages are being deleted: nothing may be written meanwhile.
    pub(super) wiping: bool,
    /// Something was not written because of that.
    pub(super) unsaved: bool,
    /// The dialog that finds an account by its phone number is open.
    pub(super) looking_up: bool,
    pub(super) search: Entity<InputState>,
    /// Text the list was last narrowed to.
    typed: String,
    /// Typing paused long enough to look into messages.
    pub(super) search_settled: bool,
    /// See [`Self::end_search`].
    search_ends: bool,
    search_task: Option<Task<()>>,
    /// What the list shows.
    pub(super) list: ListContent,
    pub(super) list_scroll: VirtualListScrollHandle,
    /// Moves when another conversation opens.
    pub(super) row_fill: RowFill,
    list_collapsed: bool,
    /// Width of the whole list when last drawn, which it keeps while the window has room for it.
    list_width: Option<f32>,
    nav_slide: Slide,
    pub(super) chat: Chat,
    pub(super) chat_search: ChatSearch,
    /// The large map over the conversation.
    pub(super) map: Option<PlaceMap>,
    /// Jumps to a message that is being read, and the way back.
    pub(super) jumps: JumpState,
    pub(super) translations: Translations,
    pub(super) previews: DocumentPreviews<Arc<RenderImage>>,
    pub(super) ops: MessageOps,
    pub(super) planned: PlannedWork,
    pub(super) saved: SavedBox,
    /// Notes about groups and the words watched for in them.
    pub(super) group_work: GroupWork,
    pub(super) script_work: ScriptWork,
    /// Right-click menu of a message.
    pub(super) message_menu: Entity<MenuState>,
    _subscriptions: [Subscription; 10],
}

/// What the main screens of all accounts share.
pub(in crate::gpui_ui) type Shared = (Entity<CornerPopup>, Entity<Updates>, Entity<AuthorizationState>, GuiTx);

impl EventEmitter<WorkspaceEvent> for Workspace {}

impl Workspace {
    /// Empty until [`Self::load`].
    pub(in crate::gpui_ui) fn new(
        account: Account,
        settings: Entity<AppSettings>,
        files: Entity<Files>,
        (corner, updates, notification_access, events): Shared,
        stored_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        settings.update(cx, |settings, _| {
            settings.split_priority_inbox =
                resolve_split_priority_inbox_for_uin(Some(&account.uin), &settings.split_priority_inbox_by_uin);
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Tìm kiếm"));
        // Text set by the program raises no change event, so the text itself is compared.
        let typed = cx.observe(&search, |view, _, cx| {
            let query = view.query(cx);
            if view.typed != query {
                view.typed = query;
                view.query_changed(cx);
            }
        });
        let entered = cx.subscribe(&search, |view, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) && is_phone_query(&view.query(cx)) {
                cx.emit(WorkspaceEvent::LookUp { ask: true });
            }
        });
        let chat_search = ChatSearch::new(window, cx);
        let info = InfoPanel::new(settings.read(cx).info_drawer_open, window, cx);
        let searched = cx.observe(chat_search.field(), |view, _, cx| view.chat_search_typed(cx));
        let changed = cx.observe(&settings, |view, _, cx| view.refresh(cx));
        let saved = cx.observe(&files, |_, _, cx| cx.notify());
        let recordings = cx.new(|_| Recordings::new(&account.uin));
        let heard = cx.observe(&recordings, |_, _, cx| cx.notify());
        let recorded = cx.subscribe(&recordings, |view, _, event, cx| match event {
            RecordingsEvent::Listed => view.chat.measure_again(0..view.chat.rows.len()),
            RecordingsEvent::Failed(why) => cx.emit(WorkspaceEvent::Failed(why.clone())),
        });
        let released = cx.observe(&updates, |_, _, cx| cx.notify());
        let message_menu = cx.new(|cx| MenuState::new(window, cx));
        let menu = cx.observe(&message_menu, |_, _, cx| cx.notify());
        let popup_turned = cx.observe(&corner, |view, _, cx| view.follow_reminder(cx));
        window.set_window_title(&window_title(0));
        main_window::show_unread(0, window, cx);
        Self {
            settings,
            files,
            recordings,
            corner,
            account,
            data: ThreadDataState::default(),
            labels: None,
            label_work: LabelWork::default(),
            picked_labels: Vec::new(),
            compose: ComposeBox::new(window, cx),
            stickers: StickerBox::new(window, cx),
            floor: Floor::default(),
            kept_drafts: None,
            friend_ids: HashSet::new(),
            archived: ArchivedMembershipState::default(),
            split_priority: SplitPriorityOptimisticState::default(),
            sync: SyncWork::default(),
            backup: BackupWork::default(),
            drive: DriveWork::default(),
            google: GoogleWork::default(),
            updates,
            notification_access,
            events,
            switching: false,
            delete_marks: DeleteMarks::default(),
            ledger: PersistLedger::default(),
            save_again: None,
            removals: Removals::default(),
            invite: None,
            group_admin: GroupAdminState::default(),
            desk: ToolDesk::default(),
            info,
            turn: account_epoch(),
            loaded: false,
            stored_only,
            settings_open: false,
            sync_open: false,
            early: Vec::new(),
            chat_wakes: None,
            hopping: Cell::new(false),
            asked_links: HashSet::new(),
            cards: ContactCards::default(),
            typing_ends: None,
            unlocked: HashSet::new(),
            after_pin: None,
            pin_checked: Default::default(),
            filter: ThreadFilter::All,
            page: Page::Messages,
            contacts: ContactsPage::new(window, cx),
            phone_book: PhoneBook::default(),
            feed: FeedPage::new(window, cx),
            library: LibraryPage::new(window, cx),
            tasks: TasksPage::new(window, cx),
            notes: NotesPage::new(window, cx),
            drawn_page: Page::Messages,
            task_in_front: false,
            nav_width: 0.0,
            wiping: false,
            unsaved: false,
            looking_up: false,
            search,
            typed: String::new(),
            search_settled: false,
            search_ends: false,
            search_task: None,
            list: ListContent::default(),
            list_scroll: VirtualListScrollHandle::new(),
            row_fill: RowFill::default(),
            list_collapsed: false,
            list_width: None,
            nav_slide: Slide::default(),
            chat: Chat::new(cx.background_executor().now()),
            chat_search,
            map: None,
            jumps: JumpState::default(),
            translations: Translations::default(),
            previews: DocumentPreviews::default(),
            ops: MessageOps::default(),
            planned: PlannedWork::default(),
            saved: SavedBox::default(),
            group_work: GroupWork::default(),
            script_work: ScriptWork::default(),
            message_menu,
            _subscriptions: [typed, entered, searched, changed, menu, saved, popup_turned, released, heard, recorded],
        }
    }

    /// Show the stored conversations of this account.
    pub fn load(&mut self, stored: StoredList, window: &mut Window, cx: &mut Context<Self>) {
        let StoredList { account, epoch, mut threads, labels, drafts, friends } = stored;
        self.turn = epoch;
        let now = unix_now();
        self.settings.update(cx, |settings, _| {
            reconcile_muted_threads_with_threads(&mut settings.muted_threads, &threads, now);
            apply_settings(&mut threads, settings, &account.uin, now);
        });
        let hidden = &self.settings.read(cx).hidden_threads;
        self.data.selected_thread_index = startup_selected_thread_index(&threads, hidden).unwrap_or(0);
        self.data.unread_counts = unread_counts_from_read_points(&threads);
        self.data.marked_unread.clear();
        self.friend_ids = if friends.is_empty() { friend_ids(&threads) } else { friends };
        self.data.threads = threads;
        self.account = account;
        self.labels = labels;
        let kept = self.kept_drafts.take();
        self.take_drafts(kept.unwrap_or(drafts));
        self.ledger.reset();
        let turn = Turn::new(&self.account.uin, account_epoch(), false);
        if !self.stored_only {
            publish_known_threads(&turn, &self.data.threads);
        }
        watch_vanishing(&turn, &self.data.threads);
        self.show_unread(window, cx);
        self.refresh(cx);
        self.loaded = true;
        self.withhold_hidden_items(cx);
        self.follow_stickies(cx);
        self.read_planned(cx);
        self.read_phone_book(cx);
        self.recordings.update(cx, |recordings, cx| recordings.look(cx));
        for (event, seat) in std::mem::take(&mut self.early) {
            self.receive(event, seat, window, cx);
        }
    }

    /// Tell in the window title and at the tray icon how much is unread.
    pub(super) fn show_unread(&self, window: &mut Window, cx: &mut App) {
        window.set_window_title(&window_title(self.data.total_unread()));
        main_window::show_unread(self.data.total_unread(), window, cx);
    }

    pub fn settings(&self) -> &Entity<AppSettings> {
        &self.settings
    }

    /// How far down the list is, in pixels.
    pub fn scrolled(&self) -> f32 {
        -f32::from(self.list_scroll.offset().y)
    }

    /// Whether a conversation is listed under exactly this id.
    pub fn lists(&self, id: &str) -> bool {
        self.data.threads.iter().any(|thread| thread.id == id)
    }

    /// Whether `origin` is the account and turn shown.
    pub fn is_shown(&self, origin: &AccountStamp) -> bool {
        self.awaits(&origin.uin) || *origin == AccountStamp::new(self.account.uin.clone(), self.turn)
    }

    /// The stored list of `uin` has still to come.
    pub fn awaits(&self, uin: &str) -> bool {
        !self.loaded && self.account.uin == uin
    }

    /// The login of the account ended, and only what is stored here is shown.
    pub fn is_stored_only(&self) -> bool {
        self.stored_only
    }

    /// Give the list back, to be read without a login.
    pub fn take_list(&mut self, cx: &App) -> StoredList {
        let drafts = self.put_drafts_aside(cx).unwrap_or_default();
        StoredList {
            account: self.account.clone(),
            epoch: account_epoch(),
            threads: std::mem::take(&mut self.data.threads),
            labels: self.labels.take(),
            drafts,
            friends: std::mem::take(&mut self.friend_ids),
        }
    }

    /// Show these drafts instead of the stored ones, which may be older.
    pub fn keep_drafts(&mut self, drafts: LoadedDrafts) {
        self.kept_drafts = Some(drafts);
    }

    /// The server told the present name and picture of the account.
    pub fn renamed(&mut self, name: String, avatar: Option<String>, cx: &mut Context<Self>) {
        if !name.is_empty() {
            self.account.name = name;
        }
        if avatar.is_some() {
            self.account.avatar = avatar;
        }
        cx.notify();
    }

    pub fn account(&self) -> &Account {
        &self.account
    }

    /// Names of the listed conversations, in order.
    pub fn listed(&self) -> impl Iterator<Item = &str> {
        self.list.rows.iter().filter_map(|index| self.data.threads.get(*index)).map(|thread| thread.name.as_str())
    }

    /// Name of the open conversation.
    pub fn selected(&self) -> Option<&str> {
        self.data.selected().map(|thread| thread.name.as_str())
    }

    pub fn thread(&self, id: &str) -> Option<&Thread> {
        self.data.threads.iter().find(|thread| thread.id == id)
    }

    /// How many messages of all conversations are unread.
    pub fn unread(&self) -> usize {
        self.data.total_unread()
    }

    pub fn filter(&self) -> ThreadFilter {
        self.filter
    }

    /// Everything the list depends on.
    pub(super) fn inbox<'a>(&'a self, settings: &'a AppSettings) -> Inbox<'a> {
        static NO_LABELS: std::sync::LazyLock<LabelSet> = std::sync::LazyLock::new(LabelSet::default);
        let labels = self.labels.as_ref().unwrap_or(&NO_LABELS);
        Inbox {
            threads: &self.data.threads,
            selected: self.data.selected_thread_index,
            unread: &self.data.unread_counts,
            settings,
            archived: &self.archived,
            labels: Labels {
                ready: self.labels.is_some(),
                threads: &labels.threads,
                folders: &labels.folders,
                selected: &self.picked_labels,
            },
            friend_ids: &self.friend_ids,
            send2me_id: &self.account.send2me_id,
            own_uin: &self.account.uin,
            unlocked: &self.unlocked,
            filter: self.filter,
            book: &self.phone_book.book,
        }
    }

    /// The text of the search box.
    pub(super) fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_owned()
    }

    fn query_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        let looks_into_messages = query.chars().count() >= 2;
        self.data.message_search.settle(if looks_into_messages { &query } else { "" }, 0.0);
        self.search_settled = false;
        self.search_task = looks_into_messages.then(|| {
            cx.spawn(async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs_f64(DEBOUNCE_SECS)).await;
                let Ok(Some((uin, query))) = view.update(cx, |view, cx| {
                    view.search_settled = view.data.message_search.settle(&query, DEBOUNCE_SECS);
                    view.refresh(cx);
                    view.data.message_search.take_request().map(|query| (view.account.uin.clone(), query))
                }) else {
                    return;
                };
                let asked = query.clone();
                let hits = cx.background_spawn(async move { search_store(&uin, &asked) }).await;
                let _ = view.update(cx, |view, cx| {
                    let search = &mut view.data.message_search;
                    match hits {
                        Ok(hits) => search.accept(query, hits),
                        Err(e) => {
                            crate::logger::log_error("gpui::message_search", &e);
                            search.fail(query)
                        }
                    };
                    view.refresh(cx);
                });
            })
        });
        self.refresh(cx);
    }

    /// Empty the search box. Returns `false` when nothing was typed or the page keeps the key.
    pub fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !thread_steps_allowed(self.page) || self.search.read(cx).value().is_empty() {
            return false;
        }
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        true
    }

    /// Something was sent to the open conversation: the list shows every conversation again.
    pub(super) fn end_search(&mut self, cx: &mut Context<Self>) {
        self.search_ends = true;
        cx.notify();
    }

    /// Empty the search box if [`Self::end_search`] asked for it, and keep the open conversation in view.
    pub(super) fn settle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.search_ends) && self.clear_search(window, cx) {
            self.refresh(cx);
            self.reveal_selected();
        }
    }

    pub(super) fn set_filter(&mut self, filter: ThreadFilter, cx: &mut Context<Self>) {
        self.filter = filter;
        if filter == ThreadFilter::Groups {
            if let Some(group) = self.inbox(self.settings.read(cx)).first_group() {
                self.switch_chat(group, cx);
            }
        }
        self.refresh(cx);
    }

    /// Open a conversation.
    pub(super) fn open_thread(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(thread) = self.data.threads.get(index) else { return };
        let (id, marked_hidden) = (thread.id.clone(), thread.presentation.hidden);
        self.after_pin = None;
        let settings = self.settings.read(cx);
        if self.list.pin_entered && is_hidden(settings, &id, marked_hidden) {
            self.unlocked.insert(id.clone());
        }
        if is_hidden_locked(settings, &self.unlocked, &id, marked_hidden) {
            return cx.emit(WorkspaceEvent::AskPin(id));
        }
        self.switch_chat(index, cx);
        self.refresh(cx);
    }

    /// Open a conversation by id from anywhere and scroll to it. Whether it is open now: a hidden one
    /// asks for its PIN first.
    pub fn open_by_id(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if let Some(index) = self.data.threads.iter().position(|thread| thread.id == id) {
            self.leave_tasks(cx);
            self.page = Page::Messages;
            self.open_thread(index, cx);
            self.reveal_selected();
        }
        self.data.selected().is_some_and(|open| open.id == id) && !self.open_is_locked(cx)
    }

    /// Open a conversation at one of its messages, after its PIN if it is hidden. Whether it is open now.
    pub(super) fn open_at_message(&mut self, id: &str, message: &str, cx: &mut Context<Self>) -> bool {
        let is_open = self.open_by_id(id, cx);
        if is_open {
            self.open_message(message, None, cx);
        } else {
            self.after_pin = Some((id.to_owned(), message.to_owned()));
        }
        is_open
    }

    pub fn nav_width(&self) -> f32 {
        self.nav_width
    }

    /// Text of the search box above the list.
    pub fn search_text(&self, cx: &App) -> String {
        self.query(cx)
    }

    /// The stored messages are being deleted, or that did not work.
    pub fn set_wiping(&mut self, wiping: bool) {
        self.wiping = wiping;
        if !wiping {
            self.ledger.reset();
        }
        if !wiping && std::mem::take(&mut self.unsaved) {
            self.save(Changed::All);
        }
        if !wiping {
            self.save_stars();
            self.group_work.flags.drop_pending_reads();
        }
    }

    /// The dialog that finds an account by its phone number was opened or closed.
    pub fn set_looking_up(&mut self, open: bool, cx: &mut Context<Self>) {
        self.looking_up = open;
        cx.notify();
    }

    /// Whether `origin` is this account and nothing about the login changed since.
    pub fn is_current(&self, origin: &AccountStamp) -> bool {
        *origin == self.stamp()
    }

    pub fn is_wiping(&self) -> bool {
        self.wiping
    }

    /// The screen to show after the stored messages were deleted: the account without conversations.
    pub fn emptied(&mut self) -> (StoredList, InboxSplit) {
        let friends = std::mem::take(&mut self.friend_ids);
        let list = StoredList {
            account: self.account.clone(),
            epoch: self.turn,
            labels: self.labels.take(),
            friends,
            ..StoredList::default()
        };
        let known = self.drive.files.are_tabs_known();
        (list, InboxSplit(std::mem::take(&mut self.archived), std::mem::take(&mut self.split_priority), known))
    }

    /// Keep which conversations are in "Khác", which only the server knows.
    pub fn keep_split(&mut self, split: InboxSplit) {
        let InboxSplit(archived, split_priority, known) = split;
        (self.archived, self.split_priority) = (archived, split_priority);
        self.drive.files.tabs_known(known);
    }

    /// Open the conversation with the account found by its phone number.
    pub fn write_to(&mut self, found: PhoneLookupResult, window: &mut Window, cx: &mut Context<Self>) {
        if !self.wiping {
            self.search.update(cx, |search, cx| search.set_value("", window, cx));
        }
        let (id, name) = (found.user_id.clone(), found.display_name.clone());
        self.open_chat_of(id, &name, move |vanish| new_conversation(found, vanish), cx);
    }

    /// Open the conversation with `member` alone, a new one if there is none.
    pub fn chat_with(&mut self, member: &SidebarMember, cx: &mut Context<Self>) {
        let person = member.clone();
        self.open_chat_of(member.id.clone(), &member.name, move |vanish| new_chat(&person, vanish), cx);
    }

    /// Open the conversation with the account `id`, called `name`. `create` makes one that is not
    /// listed, once it is known when its messages delete themselves.
    fn open_chat_of(
        &mut self,
        id: String,
        name: &str,
        create: impl FnOnce(Option<VanishSetting>) -> Thread + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.wiping {
            return cx.emit(WorkspaceEvent::Told(BEING_WIPED.to_owned()));
        }
        let told = WorkspaceEvent::Told(chat_opened(name));
        if self.data.threads.iter().any(|thread| thread.id == id) {
            if self.open_by_id(&id, cx) {
                cx.emit(told);
            }
            return;
        }
        let origin = self.stamp();
        let (uin, user_id) = (origin.uin.clone(), id.clone());
        let vanish = cx.background_spawn(async move { stored_vanish(&uin, &user_id) });
        cx.spawn(async move |view, cx| {
            let vanish = vanish.await;
            let _ = view.update(cx, |view, cx| {
                if view.stamp() != origin || view.wiping {
                    return;
                }
                if !view.data.threads.iter().any(|thread| thread.id == id) {
                    let opened = create(vanish);
                    watch_new_conversation(&origin, &opened);
                    view.data.add_first(opened);
                    view.show_own_names(cx);
                    view.save(Changed::One(id.clone()));
                    view.refresh(cx);
                }
                if view.open_by_id(&id, cx) {
                    cx.emit(told);
                }
            });
        })
        .detach();
    }

    /// Ask the account found by its phone number to be friends.
    pub fn befriend(&mut self, found: &PhoneLookupResult, cx: &mut Context<Self>) {
        if self.stored_only {
            return cx.emit(WorkspaceEvent::Told(LOGIN_ENDED.to_owned()));
        }
        let (user_id, user_name) = (found.user_id.clone(), found.display_name.clone());
        cx.emit(WorkspaceEvent::Told(friendship::asking(&user_name)));
        send(WorkerCmd::AddFriend { origin: self.stamp(), user_id, user_name });
    }

    /// Whether the account found by its phone number is a friend is known now.
    pub fn phone_found(&mut self, found: &PhoneLookupResult, cx: &mut Context<Self>) {
        self.data.friend_status_map.insert(found.user_id.clone(), found.friendship);
        cx.notify();
    }

    /// The PIN of the hidden conversations was given.
    pub fn has_unlocked(&self) -> bool {
        !self.unlocked.is_empty()
    }

    pub fn show_settings_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.settings_open = open;
        cx.notify();
    }

    pub fn show_sync_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.sync_open = open;
        cx.notify();
    }

    /// Something is locked: what shows a place closes, no video on its way is played, and a
    /// recording falls silent.
    fn cover_media(&mut self, cx: &mut Context<Self>) {
        self.drop_map(cx);
        self.files.update(cx, |files, _| files.stop_videos());
        self.silence_recordings(cx);
    }

    /// Lock the hidden conversations again and leave one that is open.
    pub fn lock_hidden(&mut self, cx: &mut Context<Self>) {
        self.unlocked.clear();
        self.withhold_hidden_items(cx);
        self.cover_media(cx);
        self.list.pin_entered = false;
        let settings = self.settings.read(cx);
        let hidden = |thread: &Thread| is_hidden(settings, &thread.id, thread.presentation.hidden);
        let threads = &self.data.threads;
        if threads.get(self.data.selected_thread_index).is_some_and(hidden) {
            if let Some(next) = threads.iter().position(|thread| !hidden(thread)) {
                self.switch_chat(next, cx);
            }
        }
        self.refresh(cx);
    }

    /// The PIN of the hidden conversations was set, changed or taken away.
    pub fn pin_changed(&mut self, task: PinTask, cx: &mut Context<Self>) {
        self.unlocked.clear();
        self.withhold_hidden_items(cx);
        self.cover_media(cx);
        self.pin_checked = Default::default();
        self.list.pin_entered = false;
        if task == PinTask::Forget {
            let shown = self.change_settings(cx, |settings, threads| show_all(settings, threads));
            self.save(Changed::All);
            for (thread_id, is_group) in shown.into_iter().filter(|_| !self.stored_only) {
                send(WorkerCmd::HideThread { origin: self.stamp(), thread_id, is_group, hide: false });
            }
        }
        self.refresh(cx);
    }

    /// Ask again for the pages that links lead to.
    pub fn ask_links_again(&mut self, cx: &mut Context<Self>) {
        self.asked_links.clear();
        cx.notify();
    }

    /// The page of friends' posts was switched off.
    pub fn leave_feed(&mut self, cx: &mut Context<Self>) {
        self.clear_feed(cx);
        self.refresh(cx);
    }

    /// Open a hidden conversation whose PIN was given.
    pub fn unlock_thread(&mut self, id: String, cx: &mut Context<Self>) {
        self.unlocked.insert(id.clone());
        let after = self.after_pin.take().filter(|(thread, _)| *thread == id);
        if self.open_by_id(&id, cx) {
            if let Some((_, message)) = after {
                self.planned.model.looked_at(&id, &message);
                self.open_message(&message, None, cx);
            }
        }
    }

    /// Open the conversation above or below the open one.
    pub fn step(&mut self, direction: Direction, unread_only: bool, cx: &mut Context<Self>) {
        if !thread_steps_allowed(self.page) {
            return;
        }
        let rows = &self.list.rows;
        let current = rows.iter().position(|index| *index == self.data.selected_thread_index);
        let unread = |place: usize| {
            let thread = rows.get(place).and_then(|index| self.data.threads.get(*index));
            thread.is_some_and(|t| self.data.unread_counts.get(&t.id).is_some_and(|count| *count > 0))
        };
        let place = next_conversation(rows.len(), current, direction, unread_only, unread);
        if let Some(index) = place.and_then(|place| rows.get(place).copied()) {
            self.open_thread(index, cx);
            self.reveal_selected();
        }
    }

    /// An arrow key in the search box of the list, which has one line, goes through what it found.
    pub(super) fn step_from_search(&mut self, direction: Direction, cx: &mut Context<Self>) {
        if bare_arrow_steps_allowed(self.page(), false, true, true) {
            cx.stop_propagation();
            self.step(direction, false, cx);
        }
    }

    pub fn floor(&self) -> &Floor {
        &self.floor
    }

    /// The page on screen. "Cloud của tôi" counts only while its conversation is open.
    pub fn page(&self) -> Page {
        if self.page == Page::Cloud && self.cloud() != Some(self.data.selected_thread_index) {
            return Page::Messages;
        }
        self.page
    }

    fn cloud(&self) -> Option<usize> {
        cloud_thread_position(&self.data.threads, &self.account.send2me_id)
    }

    pub(super) fn shows_feed(&self, cx: &App) -> bool {
        is_on(self.settings.read(cx), &self.account.uin)
    }

    /// Show `page`, whatever is open on the one before.
    pub(super) fn go_to_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.refresh(cx);
    }

    pub fn open_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.take_marked_text(cx);
        self.take_marked_tasks(cx);
        if self.note_waits() {
            return self.after_saving_note(Box::new(move |view, cx| view.open_page(page, cx)), cx);
        }
        self.leave_tasks(cx);
        if page != Page::Notes {
            self.drop_note_import();
        }
        match page {
            Page::Messages => self.filter = ThreadFilter::All,
            Page::Cloud => {
                let Some(cloud) = self.cloud() else {
                    self.page = Page::Messages;
                    return self.refresh(cx);
                };
                self.switch_chat(cloud, cx);
            }
            Page::Feed if !self.shows_feed(cx) => return,
            _ => {}
        }
        self.page = page;
        self.refresh(cx);
        self.list_contacts(cx);
        if page == Page::Feed {
            self.load_posts(cx);
        } else if page == Page::Notes {
            self.reload_notes(cx);
        }
    }

    /// Show "Công việc", whatever is open there.
    pub(super) fn show_tasks_page(&mut self, cx: &mut Context<Self>) {
        self.page = Page::Tasks;
        cx.notify();
    }

    /// Show the conversations again, narrowed as before.
    pub(super) fn back_to_messages(&mut self, cx: &mut Context<Self>) {
        self.page = Page::Messages;
        cx.notify();
    }

    /// The app is being locked: hidden conversations need their PIN again.
    pub fn lock(&mut self, cx: &mut Context<Self>) {
        self.unlocked.clear();
        self.backup.page.forget_secrets();
        self.flush_group_notes(cx);
        self.cover_media(cx);
        self.ops.stop_picking();
        self.pin_checked = Default::default();
        self.message_menu.update(cx, |menu, cx| menu.forget(cx));
        self.compose.paste_menu.update(cx, |menu, cx| menu.forget(cx));
        self.deselect_text(cx);
        self.end_chat_search(cx);
        self.info.picks_vanish = false;
        self.clear_feed(cx);
        self.leave_library(cx);
        self.pause_tasks(cx);
        self.lock_notes(cx);
        self.withhold_hidden_items(cx);
        if self.page == Page::Contacts {
            self.page = Page::Messages;
        }
        self.refresh(cx);
    }

    pub(super) fn collapse_nav(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, cx| {
            settings.nav_collapsed = collapsed;
            settings.save();
            cx.notify();
        });
    }

    pub(super) fn collapse_list(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        self.list_collapsed = collapsed;
        cx.notify();
    }

    /// Show the whole list again; a narrow window has to grow for that.
    pub(super) fn expand_list(&mut self, narrow: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.collapse_list(false, cx);
        if narrow {
            let (width, height) = view_size(window);
            let grow = |now: f32, least: f32| pt_px((least - now).max(0.0), window);
            let mut size = window.viewport_size();
            size.width += grow(width, ROOMY_WINDOW.0);
            size.height += grow(height, ROOMY_WINDOW.1);
            main_window::grow(size, window, cx);
        }
    }

    pub(super) fn click(handler: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> ClickHandler {
        Rc::new(handler)
    }

    pub(super) fn on_click(
        cx: &Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> ClickHandler {
        Rc::new(cx.listener(move |view, _, window, cx| action(view, window, cx)))
    }

    fn columns(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Columns {
        let settings = self.settings.read(cx);
        let (width, height) = view_size(window);
        let breakpoints = workspace_breakpoints(width, self.list_collapsed, settings.nav_collapsed);
        let lasts =
            if settings.animations_enabled { NAV_SLIDE_SECS / settings.normalized_animation_speed() } else { 0.0 };
        let open = breakpoints.wide_target;
        let progress = self.nav_slide.progress(open, lasts, cx.background_executor().now());
        if progress != if open { 1.0 } else { 0.0 } {
            window.request_animation_frame();
        }
        let nav_width = animated_left_nav_width(progress, breakpoints.is_narrow_w);
        let gap = sheet_gap(palette(cx).is_deep, breakpoints);
        self.floor.set_gap(gap);
        let widths = conversation_sidebar_widths(width - gap, breakpoints.sidebar_is_rail, nav_width);
        let wanted = self.list_width.filter(|_| !breakpoints.sidebar_is_rail).unwrap_or(widths.default_w);
        let list_width = wanted.min(widths.max_w).max(widths.min_w);
        if !breakpoints.sidebar_is_rail {
            self.list_width = Some(list_width);
        }
        Columns {
            breakpoints,
            nav_wide: progress >= 0.5,
            nav_width,
            list_width,
            height: height - crate::ui_core::title_bar::HEIGHT,
            gap,
        }
    }

    /// Edge between the list and the chat; dragging it resizes the list.
    fn list_edge(&self, columns: Columns, cx: &Context<Self>) -> impl IntoElement {
        let ink = palette(cx).text_primary;
        let drag = cx.listener(move |view, event: &DragMoveEvent<ListEdge>, window, cx| {
            let from = event.bounds.left() + pt_px(columns.nav_width, window);
            view.list_width = Some((event.event.position.x - from) / pt_px(1.0, window));
            cx.notify();
        });
        let grip = div()
            .id("list-edge")
            .group("list-edge")
            .absolute()
            .top_0()
            .bottom_0()
            .left(pt(columns.nav_width + columns.list_width - 0.5 * GRIP))
            .w(pt(GRIP))
            .cursor_col_resize()
            .on_drag(ListEdge, |_, _, _, cx| cx.new(|_| ListEdge))
            .child(div().size_full().ml(pt(0.5 * GRIP - 1.0)).w(pt(1.0)).group_hover("list-edge", |line| line.bg(ink)));
        div().absolute().inset_0().on_drag_move(drag).child(grip)
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        pictures::start_frame(cx);
        self.chat.texts.clear_drawn();
        self.floor.clear();
        self.group_work.frame += 1;
        self.withhold_hidden_items(cx);
        self.follow_tasks(cx);
        let view = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            let _ = view.update(cx, |view, cx| {
                view.settle_texts(window, cx);
                view.settle_search(window, cx);
            });
        });
        let columns = self.columns(window, cx);
        self.nav_width = columns.nav_width;
        self.carry_panes(window, cx);
        let mut note = self.draw_note(columns, window, cx);
        let mut task = self.away_task(columns, &note, window, cx);
        let with_list = matches!(self.page, Page::Messages | Page::Cloud);
        let info = with_list.then(|| self.place_info(columns, window, cx)).flatten();
        let page = match self.page {
            Page::Messages | Page::Cloud => {
                let taken = info.map_or(0.0, Placed::taken) + note.taken() + task.taken();
                let width = view_size(window).0 - columns.nav_width - columns.list_width - columns.gap - taken;
                self.render_chat(width, window, cx).into_any_element()
            }
            Page::Contacts => self.render_contacts(columns, window, cx),
            Page::Feed => self.render_feed(columns, window, cx),
            Page::Tasks => self.render_tasks(columns, &note, window, cx),
            Page::Notes => self.render_notes(columns, &mut note, window, cx),
        };
        let info_docks = info.is_some_and(|placed| placed.taken() > 0.0);
        let info = info.map(|placed| self.render_info(placed, window, cx)).unwrap_or_default();
        let (docked, over) = if info_docks { (info, Vec::new()) } else { (Vec::new(), info) };
        let row = div().flex().flex_1().min_w_0().h_full().child(page).children(docked);
        let row = row.children(note.take_column()).children(task.take_column());
        let page = if with_list { sheet(row, columns.gap, &palette(cx)) } else { row };
        let size = (view_size(window).0, columns.height);
        let drop_places = self.drop_places(size, cx);
        self.takes_files(div(), columns.height, window, cx)
            .relative()
            .flex()
            .size_full()
            .child(self.render_nav(columns, window, cx))
            .when(with_list, |el| el.child(self.render_list(columns, window, cx)))
            .child(page)
            .children(over)
            .when(with_list && !columns.breakpoints.sidebar_is_rail, |el| el.child(self.list_edge(columns, cx)))
            .children(drop_places)
            .children(self.note_layers(note, task, columns, window, cx))
            .children(self.due_notice(cx))
            .children(self.store_question(window, cx))
            .children(self.google_question(window, cx))
    }
}
