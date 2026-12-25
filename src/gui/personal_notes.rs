use super::*;
use crate::note_draft::NoteDraft;
use crate::note_jobs::{CardSaveToast, NoteJob, NoteJobDone};
use crate::note_filter::{KeyStep, NoteFilter, NoteFlag};
use crate::personal_notes::{
    ChecklistItem, NoteAttachment, NoteColor, NoteView, PersonalNote, PersonalNotes,
};

#[derive(Default)]
pub(super) struct NotesUi {
    account: String,
    pub(super) loaded: bool,
    notes: Vec<PersonalNote>,
    view: Option<NoteView>,
    query: String,
    labels: Vec<i64>,
    list: bool,
    page: usize,
    // Keep failed drafts under their original owner even after forced session expiry.
    pub(super) drafts: HashMap<String, NoteDraft>,
    pub(super) editor_open: bool,
    focus_editor: bool,
    menu_open: bool,
    editor_nonce: u64,
    pub(super) image_work: crate::note_image_work::ImageWork,
    return_focus: Option<Id>,
    error: String,
    confirm_delete: bool,
    confirm_discard: bool,
    picking: Option<(String, u64)>,
    previews: HashMap<String, TextureHandle>,
    cleanup_pending: Vec<NoteDraft>,
    /// Notes with a card change, undo or delete queued and not back yet. Another write or the
    /// editor on the same note waits, so none starts from the revision about to change.
    notes_in_flight: std::collections::HashSet<i64>,
    file_error: String,
    preview_error: String,
    previews_requested: bool,
    previews_loading: bool,
    image_loading: Option<String>,
    file_loading: Option<String>,
    image_opener: Option<Id>,
    image_view: Option<(String, Id)>,
    message_import: Option<NoteImportUi>,
    import_recovery: crate::note_message::ImportRecovery,
    import_nonce: u64,
    file_chooser: Option<NoteFileChooserUi>,
    history_work: crate::note_history::HistoryWork,
    reminder_form: Option<(u64, String, crate::personal_notes::NoteRepeat, String)>,
    reminder_statuses: HashMap<i64, crate::note_reminders::ReminderStatus>,
    reminder_work: crate::note_reminder_work::ReminderWork,
    reminder_identity: Option<(String, u64)>,
    reminder_popup: Option<NoteReminderPopup>,
    reminder_error: String,
    reminder_suspended: bool,
    /// Put the cursor in the body (not the title) of the note just opened.
    focus_body: bool,
    /// Reminders put off with "Để sau …": shown again at the stored time while the app runs.
    snoozed: Vec<(i64, crate::note_reminder_work::ReminderPreview)>,
    board_delete: Option<PersonalNote>,
    /// Relative path of the image open in the viewer, for ←/→ stepping.
    image_current: Option<String>,
    focus_check: Option<usize>,
    /// Block to put the cursor in once the note just opened is drawn ("Tìm trong mọi trang").
    focus_block: Option<usize>,
    /// Ctrl+P "Tìm trong mọi trang": the query and the highlighted result.
    page_search: Option<(String, usize)>,
    /// Editor nonce whose pasted or dropped images go into the text as image blocks.
    image_blocks_for: Option<u64>,
    /// Focus and "/" menu of the block editor.
    blocks_ui: super::note_block_editor::BlockEditorUi,
    /// The open note fills the page next to the page tree ("Toàn trang").
    full_page: bool,
    /// Pages folded in that tree.
    tree_folded: std::collections::HashSet<i64>,
    /// Toggles of the "Lọc" popover.
    filter: NoteFilter,
    /// Card being dragged to a new place on the board.
    dragging: Option<i64>,
    /// The open note was started with Ctrl+Shift+N away from the board: its window floats
    /// over whatever screen is showing.
    pub(super) floating: bool,
    /// Text of the "+ Thêm nhãn" field in the editor's label popover.
    new_label: String,
    /// Name typed there and confirmed with Enter; created (or reused) on the next frame.
    pending_label: Option<String>,
    /// Notes pinned to the desktop as their own windows.
    pub(super) stickies: super::note_stickies::StickiesUi,
}

/// What a "Ghi chú mới" control asked for.
enum NewNote {
    Capture { checklist: bool },
    WithImage,
}

/// A card button on the board (the whole card opens the note).
#[derive(Clone, Copy, PartialEq, Eq)]
enum CardAction {
    Open,
    Restore,
    Unarchive,
    Delete,
    Pin,
    Archive,
    /// Move to the trash; undone from the toast.
    Trash,
    Color(NoteColor),
    /// Alt+arrow reorder within the card's group.
    Move(KeyStep),
    /// Make the note a subpage of another one (`None`: a top page), from the page tree.
    Reparent(Option<i64>),
    /// Tick or untick the to-do block at this index.
    Check(usize),
}

/// Context-data key: a note is open in the editor, so message menus offer "Trích vào ghi chú
/// đang mở".
pub(super) const NOTE_OPEN_FLAG: &str = "personal_note_open";
/// Notes listed under "Gần đây" and "Có nhắc lịch" in the page tree.
const TREE_SHORTCUT_ROWS: usize = 5;
/// Emoji per row of the page icon picker.
const PAGE_ICON_COLUMNS: usize = 8;
/// Most results "Tìm trong mọi trang" lists.
const PAGE_SEARCH_LIMIT: usize = 30;
/// Blocks shown on a board card before the rest is left to the editor.
const CARD_PREVIEW_BLOCKS: usize = 8;
/// Narrowest screen that shows the "Trên trang này" outline next to a full page.
const TOC_MIN_SCREEN: f32 = 1320.0;
/// Width of that outline.
const TOC_WIDTH: f32 = 200.0;
/// Width of the page tree left of a full page.
const NOTE_TREE_WIDTH: f32 = 260.0;
/// Indent of each level of the page tree.
const TREE_INDENT: f32 = 14.0;

/// What the page tree asked for.
enum TreeAction {
    Open(Box<PersonalNote>),
    NewPage,
    /// "Ghi nhanh": a new note with the cursor in its body.
    Quick,
    NewChild(i64),
    Back,
    /// A page was dropped on another page (or on "Trang của tôi" for the top level).
    Reparent(i64, Option<i64>),
}

/// What a page dragged in the tree carries.
struct PageDrag(i64);

/// True when `id` is `target` or one of its ancestors: dropping it there would make a cycle.
fn is_ancestor(notes: &[PersonalNote], id: i64, target: i64) -> bool {
    let mut next = Some(target);
    for _ in 0..32 {
        let Some(at) = next else { return false; };
        if at == id {
            return true;
        }
        next = notes.iter().find(|note| note.id == Some(at)).and_then(|note| note.parent_id);
    }
    true
}

/// What every row of the page tree reads and writes.
struct TreeEnv<'a> {
    notes: &'a [PersonalNote],
    current: Option<i64>,
    folded: &'a mut std::collections::HashSet<i64>,
    action: Option<TreeAction>,
}

/// One page of the tree and, unless folded, its subpages below it.
fn tree_rows(ui: &mut egui::Ui, pal: &ThemePalette, env: &mut TreeEnv, note: &PersonalNote, depth: usize) {
    let (notes, current) = (env.notes, env.current);
    let folded = &mut *env.folded;
    let Some(id) = note.id else { return; };
    let children: Vec<&PersonalNote> = notes.iter().filter(|child| child.parent_id == Some(id)).collect();
    let open = !folded.contains(&id);
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_space(depth as f32 * TREE_INDENT);
        if children.is_empty() {
            ui.add_space(20.0);
        } else {
            let (icon, tip) = if open { (lucide::CHEVRON_DOWN, "Thu gọn") } else { (lucide::CHEVRON_RIGHT, "Mở rộng") };
            if card_tool(ui, icon, tip, pal.text_muted).clicked() {
                if open { folded.insert(id); } else { folded.remove(&id); }
            }
        }
        let item = controls::NavItem { mark: page_mark(note, lucide::FILE_TEXT), text: &page_name(note), count: (!children.is_empty()).then_some(children.len()), alert: false };
        controls::nav_item(ui, pal, &item, Some(id) == current)
    });
    let response = row.inner;
    let grab = ui.interact(response.rect, response.id.with("page_drag"), Sense::drag());
    grab.dnd_set_drag_payload(PageDrag(id));
    if grab.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    if let Some(drag) = egui::DragAndDrop::payload::<PageDrag>(ui.ctx()) {
        let allowed = drag.0 != id && !is_ancestor(notes, drag.0, id) && note.id != notes.iter().find(|page| page.id == Some(drag.0)).and_then(|page| page.parent_id);
        if allowed && ui.rect_contains_pointer(response.rect) {
            ui.painter().rect_stroke(response.rect, CornerRadius::same(6), Stroke::new(1.5_f32, pal.primary), egui::StrokeKind::Middle);
            if ui.input(|input| input.pointer.any_released()) {
                env.action = Some(TreeAction::Reparent(drag.0, Some(id)));
                egui::DragAndDrop::clear_payload(ui.ctx());
            }
        }
    }
    if response.clicked() {
        env.action = Some(TreeAction::Open(Box::new(note.clone())));
    }
    response.context_menu(|ui| {
        if controls::menu_item(ui, pal, Some(lucide::PLUS), "Thêm trang con", None, true, false).clicked() {
            env.action = Some(TreeAction::NewChild(id));
            ui.close();
        }
    });
    if open && depth < 8 {
        for child in children {
            tree_rows(ui, pal, env, child, depth + 1);
        }
    }
}

/// The page's emoji icon as a nav mark, else `fallback`.
fn page_mark<'a>(note: &'a PersonalNote, fallback: &'a str) -> controls::NavMark<'a> {
    crate::personal_notes::page_icon(&note.title).map_or(controls::NavMark::Icon(fallback), controls::NavMark::Emoji)
}

/// The page's name in the tree: its title without the icon, or "Ghi chú không tiêu đề".
fn page_name(note: &PersonalNote) -> String {
    let title = crate::personal_notes::title_without_icon(&note.title).trim();
    if title.is_empty() { "Ghi chú không tiêu đề".to_owned() } else { title.to_owned() }
}

/// "Biểu tượng trang" above the title: the icon (or "Thêm biểu tượng") opens a grid of emoji.
fn page_icon_picker(ui: &mut egui::Ui, pal: &ThemePalette, title: &mut String) {
    let current = crate::personal_notes::page_icon(title).map(str::to_owned);
    let popup = ui.make_persistent_id("note_page_icon");
    let response = match &current {
        Some(icon) => ui.add(egui::Button::new(RichText::new(icon).font(role_font_weighted(TextRole::Heading, Weight::Regular))).frame(false)).on_hover_text("Đổi biểu tượng trang"),
        None => controls::text_button(ui, pal, Some(lucide::SMILE), "Thêm biểu tượng", true),
    };
    if response.clicked() {
        egui::Popup::toggle_id(ui.ctx(), popup);
    }
    controls::popup_below_widget(ui, popup, &response, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
        ui.set_width(PAGE_ICON_COLUMNS as f32 * 30.0);
        egui::Grid::new("note_page_icons").spacing(Vec2::splat(2.0)).show(ui, |ui| {
            for (at, icon) in crate::personal_notes::PAGE_ICONS.iter().enumerate() {
                if ui.add(egui::Button::new(RichText::new(*icon).font(role_font_weighted(TextRole::Title, Weight::Regular))).frame(false).min_size(Vec2::splat(28.0))).clicked() {
                    *title = crate::personal_notes::with_page_icon(title, Some(icon));
                    egui::Popup::close_all(ui.ctx());
                }
                if (at + 1) % PAGE_ICON_COLUMNS == 0 {
                    ui.end_row();
                }
            }
        });
        if current.is_some() && controls::text_button(ui, pal, Some(lucide::X), "Gỡ biểu tượng", true).clicked() {
            *title = crate::personal_notes::with_page_icon(title, None);
            egui::Popup::close_all(ui.ctx());
        }
    });
}

/// "Ghi chú không tiêu đề" for a note without a title.
fn note_title_or_untitled(note: &PersonalNote) -> String {
    let title = note.title.trim();
    if title.is_empty() { "Ghi chú không tiêu đề".to_owned() } else { title.to_owned() }
}

/// The open note's place among the loaded notes: its parent chain (nearest first) and its
/// subpages.
struct NoteFamily {
    ancestors: Vec<PersonalNote>,
    children: Vec<PersonalNote>,
}

impl NoteFamily {
    fn of(notes: &[PersonalNote], id: Option<i64>, parent: Option<i64>) -> Self {
        let mut ancestors: Vec<PersonalNote> = Vec::new();
        let mut next = parent;
        while let Some(at) = next {
            if ancestors.len() >= 16 || Some(at) == id {
                break;
            }
            let Some(found) = notes.iter().find(|note| note.id == Some(at)) else { break; };
            next = found.parent_id;
            ancestors.push(found.clone());
        }
        let children = id.map(|id| notes.iter().filter(|note| note.parent_id == Some(id)).cloned().collect()).unwrap_or_default();
        Self { ancestors, children }
    }
}

struct NoteReminderPopup {
    request: crate::note_reminder_work::ReminderRequest,
    preview: crate::note_reminder_work::ReminderPreview,
    created_at: f64,
}

struct NoteFileChooserUi {
    task: bool,
    threads: Vec<(String, String)>,
    history: Option<crate::note_history::HistoryPage>,
    loading: bool,
    retry: Option<crate::note_history::HistoryJob>,
    account: String,
    nonce: u64,
    thread: Option<String>,
    thread_query: String,
    file_query: String,
    page: usize,
    error: String,
    focus: bool,
    opener: Id,
    /// Index of the file row picked in the current page; "Đính kèm" attaches it.
    selected: Option<usize>,
}

struct NoteImportUi {
    import: crate::note_message::MessageImport,
    notes: Vec<PersonalNote>,
    query: String,
    error: String,
    focus: bool,
    opener: Option<Id>,
    previous_editor_open: bool,
    previous_page: Page,
    initial_text: String,
    confirm_cancel: bool,
}

fn ui_now_ms(ctx: &egui::Context) -> u64 {
    (ctx.input(|i| i.time).max(0.0) * 1000.0) as u64
}

impl ZaloGuiApp {
    fn note_reminder_request_current(&self, request: &crate::note_reminder_work::ReminderRequest) -> bool {
        request.matches(&self.user_uin, self.active_account_epoch, self.is_logged_in, self.account_switch_in_flight)
            && request.matches(&crate::account_manager::active_uin(), crate::account_manager::account_epoch(), true, false)
    }

    pub(super) fn invalidate_note_reminder_reads(&mut self) {
        self.notes_ui.reminder_work.invalidate();
        self.notes_ui.reminder_popup = None;
    }

    fn send_note_reminder_job(&self, request: crate::note_reminder_work::ReminderRequest, job: crate::note_reminder_work::ReminderJob) -> bool {
        self.note_reminder_request_current(&request) && WORKER_TX.get()
            .is_some_and(|tx| tx.send(WorkerCmd::NoteReminder { request, job }).is_ok())
    }

    pub(super) fn poll_note_reminders(&mut self, account: &str, epoch: u64) {
        if !cfg!(windows) || self.lock.locked || !self.settings.enable_notifications
            || self.settings.tray_bubble_mode == super::TrayBubbleMode::Off { return; }
        if !self.note_reminder_request_current(&self.notes_ui.reminder_work.request(account, epoch)) { return; }
        let identity = (account.to_owned(), epoch);
        if self.notes_ui.reminder_identity.as_ref() != Some(&identity) {
            self.notes_ui.reminder_work.reset();
            self.notes_ui.reminder_popup = None;
            self.notes_ui.reminder_identity = Some(identity);
        }
        let request = self.notes_ui.reminder_work.request(account, epoch);
        if !self.note_reminder_request_current(&request) || self.notes_ui.reminder_work.polling { return; }
        self.notes_ui.reminder_work.polling = self.send_note_reminder_job(request, crate::note_reminder_work::ReminderJob::Poll);
    }

    fn acknowledge_note_popup(&mut self, request: crate::note_reminder_work::ReminderRequest, claim: &crate::note_reminders::NoteReminderClaim) {
        if self.notes_ui.reminder_work.begin_ack(claim)
            && !self.send_note_reminder_job(request, crate::note_reminder_work::ReminderJob::Acknowledge(claim.clone())) {
            self.notes_ui.reminder_work.finish_ack(claim);
        }
    }

    pub(super) fn accept_note_reminder(&mut self, ctx: &egui::Context,
        request: crate::note_reminder_work::ReminderRequest, job: crate::note_reminder_work::ReminderJob,
        result: Result<crate::note_reminder_work::ReminderReply, String>) {
        use crate::note_reminder_work::{ReminderJob, ReminderReply};
        if !self.note_reminder_request_current(&request) || self.lock.locked { return; }
        match &job {
            ReminderJob::Poll => self.notes_ui.reminder_work.polling = false,
            ReminderJob::Open(_) | ReminderJob::OpenTask(_) => {
                self.notes_ui.reminder_work.opening = false;
                if let Some(popup) = self.notes_ui.reminder_popup.as_mut() { popup.created_at = ctx.input(|i| i.time); }
            }
            ReminderJob::Acknowledge(claim) => self.notes_ui.reminder_work.finish_ack(claim),
        }
        let reply = match result {
            Ok(reply) => reply,
            Err(error) => { self.notes_ui.reminder_error = error; return; }
        };
        if matches!(job, ReminderJob::Open(_) | ReminderJob::OpenTask(_)) || self.notes_ui.reminder_work.activation(&request).is_none() {
            self.notes_ui.reminder_error.clear();
        }
        match reply {
            ReminderReply::Pending(pending) => {
                for preview in pending {
                    let status = crate::note_reminders::ReminderStatus::Pending(preview.claim.claimed_at_ms);
                    if preview.claim.target == crate::note_reminders::ReminderTarget::Note && self.notes_ui.notes.iter().any(|note| note.id == Some(preview.claim.item_id))
                        && self.notes_ui.reminder_statuses.insert(preview.claim.item_id, status) != Some(status) {
                        self.notes_ui.loaded = false;
                    }
                    if !self.notes_ui.reminder_work.needs_display(&preview.claim) {
                        self.acknowledge_note_popup(request.clone(), &preview.claim);
                    } else if self.notes_ui.reminder_popup.is_none() && self.notes_ui.reminder_work.activation(&request).is_none()
                        && self.settings.enable_notifications && self.settings.tray_bubble_mode != super::TrayBubbleMode::Off {
                        self.notes_ui.reminder_popup = Some(NoteReminderPopup { request: request.clone(), preview, created_at: ctx.input(|i| i.time) });
                    }
                }
            }
            ReminderReply::Acknowledged(claim, _changed) => {
                if claim.target == crate::note_reminders::ReminderTarget::Note {
                    self.notes_ui.reminder_statuses.remove(&claim.item_id);
                    self.notes_ui.loaded = false;
                }
            }
            ReminderReply::Opened(Some(note)) => {
                if self.notes_ui.reminder_work.activation(&request).filter(|c| c.target == crate::note_reminders::ReminderTarget::Note).map(|c| c.item_id) != note.id { return; }
                if self.notes_ui.picking.is_some() || self.notes_ui.image_view.is_some() {
                    self.notes_ui.reminder_error = "Hãy hoàn tất thao tác tệp hoặc đóng ảnh rồi bấm Mở ghi chú để thử lại.".into();
                    return;
                }
                if !self.flush_personal_note() {
                    self.notes_ui.reminder_error = "Bản nháp được giữ lại. Hãy lưu hoặc hoàn tất nội dung đang thêm, rồi bấm Mở ghi chú để thử lại.".into();
                    return;
                }
                if !self.note_reminder_request_current(&request) {
                    self.notes_ui.reminder_error = "Đã lưu bản nháp. Bấm Mở ghi chú để đọc lại nội dung mới nhất.".into();
                    return;
                }
                let opened = if self.notes_ui.drafts.get(&self.user_uin).is_some_and(|d| d.note.id == note.id) {
                    self.nav_open_notes();
                    self.notes_ui.editor_open = true;
                    true
                } else {
                    let opened = self.edit_personal_note(ctx, note);
                    if opened { self.nav_open_notes(); }
                    opened
                };
                if opened {
                    self.notes_ui.message_import = None;
                    self.notes_ui.history_work.cancel();
                    self.notes_ui.file_chooser = None;
                    self.notes_ui.reminder_work.cancel_activation();
                    self.notes_ui.reminder_popup = None;
                } else {
                    self.notes_ui.reminder_error = "Bản nháp được giữ lại. Hãy lưu hoặc hoàn tất nội dung đang thêm, rồi bấm Mở ghi chú để thử lại.".into();
                }
            }
            ReminderReply::OpenedTask(Some(task)) => {
                if self.notes_ui.reminder_work.activation(&request).filter(|claim| claim.target == crate::note_reminders::ReminderTarget::Task).map(|claim| claim.item_id) != task.id { return; }
                if self.notes_ui.picking.is_some() || self.notes_ui.image_view.is_some() || self.task_history_open() {
                    self.notes_ui.reminder_error = "Hãy hoàn tất thao tác tệp hoặc đóng ảnh rồi bấm Mở công việc để thử lại.".into();
                    return;
                }
                if !self.flush_personal_note() {
                    self.notes_ui.reminder_error = "Bản nháp được giữ lại. Hãy lưu hoặc bỏ thay đổi rồi bấm Mở công việc để thử lại.".into();
                    return;
                }
                if !self.note_reminder_request_current(&request) {
                    self.notes_ui.reminder_error = "Đã lưu bản nháp. Bấm Mở công việc để đọc lại nội dung mới nhất.".into();
                    return;
                }
                self.open_reminded_task(task);
                self.notes_ui.message_import = None;
                self.notes_ui.history_work.cancel();
                self.notes_ui.file_chooser = None;
                self.notes_ui.reminder_work.cancel_activation();
                self.notes_ui.reminder_popup = None;
            }
            ReminderReply::OpenedTask(None) => {
                self.notes_ui.reminder_work.cancel_activation();
                self.notes_ui.reminder_popup = None;
                self.show_toast("Công việc không còn khả dụng.");
            }
            ReminderReply::Opened(None) => {
                self.notes_ui.reminder_work.cancel_activation();
                self.notes_ui.reminder_popup = None;
                self.show_toast("Ghi chú không còn khả dụng hoặc đã vào thùng rác.");
            }
        }
    }

    pub(super) fn render_note_reminder_popup(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let request = self.notes_ui.reminder_work.request(&self.user_uin, self.active_account_epoch);
        let activation = self.notes_ui.reminder_work.activation(&request).cloned();
        if self.notes_ui.reminder_popup.is_none() && self.note_reminder_request_current(&request) {
            if let Some(claim) = activation.clone() {
                self.notes_ui.reminder_popup = Some(NoteReminderPopup {
                    request,
                    preview: crate::note_reminder_work::ReminderPreview { title: if claim.target == crate::note_reminders::ReminderTarget::Task { "Mở công việc đã nhắc".into() } else { "Mở ghi chú đã nhắc".into() }, claim, body: String::new(), due_at_ms: None },
                    created_at: ctx.input(|i| i.time),
                });
            }
        }
        let Some(mut popup) = self.notes_ui.reminder_popup.take() else { return; };
        if !self.note_reminder_request_current(&popup.request) || self.lock.locked
            || !self.settings.enable_notifications || self.settings.tray_bubble_mode == super::TrayBubbleMode::Off
            || (activation.is_none() && !self.notes_ui.reminder_work.opening && ctx.input(|i| i.time) - popup.created_at >= 6.5) { return; }
        if !self.is_parked_in_windows_tray() && self.acct.thread_data.incoming_popup.is_some() {
            popup.created_at = ctx.input(|i| i.time);
            self.notes_ui.reminder_popup = Some(popup);
            return;
        }
        let is_task = popup.preview.claim.target == crate::note_reminders::ReminderTarget::Task;
        let open_label = if is_task { "Mở công việc" } else { "Mở ghi chú" };
        let simple = self.settings.tray_bubble_mode == super::TrayBubbleMode::Simple;
        let title = if simple { if is_task { "Bạn có công việc đến hạn" } else { "Bạn có ghi chú đến hạn" } }
            else if popup.preview.title.trim().is_empty() { "Ghi chú không có tiêu đề" } else { &popup.preview.title };
        let work_area = {
            #[cfg(windows)]
            { super::win32_frameless::active_window_work_area() }
            #[cfg(not(windows))]
            { None::<super::WinRect> }
        };
        let scale = ctx.pixels_per_point().max(1.0);
        let position = work_area.map(|r| Pos2::new((r.right as f32 / scale - 390.0).max(r.left as f32 / scale),
            (r.bottom as f32 / scale - 190.0).max(r.top as f32 / scale)))
            .unwrap_or_else(|| ctx.content_rect().right_bottom() - Vec2::new(390.0, 190.0));
        const TITLE: &str = "1807zalo — Nhắc lịch";
        let builder = egui::ViewportBuilder::default().with_title(TITLE).with_decorations(false)
            .with_always_on_top().with_taskbar(false).with_resizable(false).with_active(false)
            .with_position(position).with_inner_size([376.0, 204.0]);
        let mut rendered = false;
        let mut close = false;
        let mut open = false;
        let mut snooze: Option<super::task_board::Snooze> = None;
        let now = ctx.input(|i| i.time);
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("note_reminder_popup"), builder, |vp_ui, class| {
            let vp_ctx = &vp_ui.ctx().clone();
            #[cfg(windows)]
            let _ = super::win32_frameless::sync_frameless_window_by_title(TITLE, true);
            pal.apply_to_ctx_with_anim(vp_ctx, self.settings.animations_enabled, self.settings.normalized_animation_speed());
            egui::CentralPanel::default().frame(egui::Frame::new().fill(pal.bg_elevated)
                .stroke(Stroke::new(1.0_f32, pal.border)).inner_margin(Margin::same(12)).stroke_inside()).show(vp_ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                ui.label(RichText::new(if is_task { "Bạn có công việc đến hạn" } else { "Bạn có ghi chú đến hạn" }).role(TextRole::Label).color(pal.text_secondary));
                egui::ScrollArea::vertical().max_height(72.0).show(ui, |ui| {
                    if !self.notes_ui.reminder_error.is_empty() {
                        ui.label(RichText::new(&self.notes_ui.reminder_error).role(TextRole::Label).color(pal.danger_text));
                    }
                    if !simple || !is_task {
                        ui.label(RichText::new(title).role(TextRole::Body).strong());
                    }
                    if let Some(line) = popup.preview.due_at_ms.and_then(|due| reminder_due_line(is_task, due)) {
                        ui.label(RichText::new(line).role(TextRole::Label).color(pal.text_secondary));
                    }
                    if !simple && !popup.preview.body.trim().is_empty() { ui.label(RichText::new(&popup.preview.body).role(TextRole::Label).color(pal.text_muted)); }
                });
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    let opening = self.notes_ui.reminder_work.opening;
                    ui.horizontal(|ui| {
                        open = controls::primary_button(ui, pal, if opening { "Đang mở…" } else { open_label }, !opening).clicked();
                        close = controls::secondary_button(ui, pal, "Đóng", true).clicked();
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(RichText::new("Để sau:").role(TextRole::Label).color(pal.text_secondary));
                        for (choice, name) in super::task_board::Snooze::ALL {
                            if controls::text_button(ui, pal, None, name, !opening).clicked() {
                                snooze = Some(choice);
                            }
                        }
                    });
                });
                rendered = class == egui::ViewportClass::Immediate && !vp_ctx.will_discard();
                #[cfg(windows)]
                { rendered &= super::win32_frameless::popup_window_visible(TITLE); }
            });
            if vp_ctx.input(|i| i.pointer.has_pointer()) { popup.created_at = now; }
            close |= vp_ctx.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape));
            vp_ctx.request_repaint_after(Duration::from_millis(100));
        });
        if rendered && self.notes_ui.reminder_work.needs_display(&popup.preview.claim) {
            self.notes_ui.reminder_work.displayed(&popup.preview.claim);
            self.acknowledge_note_popup(popup.request.clone(), &popup.preview.claim);
            if self.settings.play_notification_sound { crate::media::play_notification_chime(); }
        }
        if open && !self.notes_ui.reminder_work.opening
            && self.notes_ui.reminder_work.begin_activation(&popup.request, &popup.preview.claim) {
            popup.preview.title = format!("{open_label} đã nhắc");
            popup.preview.body.clear();
            if self.flush_personal_note() {
                let request = self.notes_ui.reminder_work.request(&self.user_uin, self.active_account_epoch);
                popup.request = request.clone();
                self.notes_ui.reminder_work.opening = self.send_note_reminder_job(request, if is_task { crate::note_reminder_work::ReminderJob::OpenTask(popup.preview.claim.item_id) } else { crate::note_reminder_work::ReminderJob::Open(popup.preview.claim.item_id) });
                if !self.notes_ui.reminder_work.opening { self.notes_ui.reminder_error = format!("Chưa gửi được yêu cầu. Bấm {open_label} để thử lại."); }
            } else {
                self.notes_ui.reminder_error = format!("Bản nháp được giữ lại. Hãy lưu hoặc hoàn tất nội dung đang thêm, rồi bấm {open_label} để thử lại.");
            }
            #[cfg(windows)]
            self.restore_windows_tray(ctx);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if let Some(choice) = snooze.filter(|_| !open) {
            use chrono::TimeZone;
            let now_local = chrono::Local::now().naive_local();
            let until = choice.until(now_local);
            let at = chrono::Local.from_local_datetime(&until).earliest().map_or_else(
                || chrono::Utc::now().timestamp_millis().saturating_add(15 * 60 * 1000),
                |moment| moment.timestamp_millis(),
            );
            self.notes_ui.snoozed.push((at, popup.preview.clone()));
            self.notes_ui.reminder_work.cancel_activation();
            self.invalidate_note_reminder_reads();
            let day = if until.date() == now_local.date() { String::new() } else { format!(" {}", super::date_pick::day_word(until.date(), now_local.date()).to_lowercase()) };
            self.show_toast(format!("Sẽ nhắc lại lúc {}{day} khi ứng dụng còn chạy.", until.format("%H:%M")));
        } else if close {
            self.notes_ui.reminder_work.cancel_activation();
            self.invalidate_note_reminder_reads();
        } else if !popup.request.permit.is_cancelled() { self.notes_ui.reminder_popup = Some(popup); }
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    pub(super) fn accept_resolved_local_note(&mut self, account: String, nonce: u64, relative: String, result: Result<std::path::PathBuf, String>) {
        if !self.is_logged_in || self.lock.locked || self.account_switch_in_flight || account != self.user_uin
            || !self.notes_ui.editor_open || nonce != self.notes_ui.editor_nonce
            || account != crate::account_manager::active_uin() || self.active_account_epoch != crate::account_manager::account_epoch()
            || self.notes_ui.file_loading.as_deref() != Some(relative.as_str()) { return; }
        self.notes_ui.file_loading = None;
        if !self.notes_ui.drafts.get(&account).is_some_and(|draft| draft.note.deleted_at_ms.is_none() && draft.note.attachments.iter().any(|file| matches!(file, NoteAttachment::LocalCopy { relative_path, .. } if relative_path == &relative))) { return; }
        if let Err(error) = result.and_then(|path| crate::app_core::desktop::open_external_url(&path.to_string_lossy()).map_err(|_| "Chưa mở được bản sao tệp. Hãy thử lại.".to_owned())) { self.notes_ui.file_error = error; }
    }

    pub(super) fn accept_note_image(
        &mut self,
        ctx: &egui::Context,
        account: String,
        nonce: u64,
        relative: String,
        image: Option<image::RgbaImage>,
    ) {
        if !self.is_logged_in
            || self.account_switch_in_flight
            || self.user_uin != account
            || !self.notes_ui.editor_open
            || self.notes_ui.editor_nonce != nonce
            || self.notes_ui.image_loading.as_deref() != Some(relative.as_str())
        {
            return;
        }
        self.notes_ui.image_loading = None;
        let Some(title) = self.notes_ui.drafts.get(&account).and_then(|draft| {
            if draft.note.deleted_at_ms.is_some() {
                return None;
            }
            draft
                .note
                .attachments
                .iter()
                .find_map(|attachment| match attachment {
                    NoteAttachment::LocalCopy {
                        relative_path,
                        display_name,
                        is_image: true,
                    } if relative_path == &relative => Some(display_name.clone()),
                    _ => None,
                })
        }) else {
            return;
        };
        let Some(image) = image else {
            self.notes_ui.file_error = "Không mở được ảnh. Tệp có thể bị thiếu, hỏng hoặc vượt giới hạn 32 MB / bộ nhớ giải mã 64 MB. Hãy kiểm tra rồi thử mở lại.".into();
            return;
        };
        let key = format!("note-view-{account}-{nonce}");
        let stepping = self.acct.dialogs.image_viewer.as_ref().is_some_and(|viewer| viewer.tex_key == key);
        if self.acct.dialogs.image_viewer.is_some() && !stepping {
            return;
        }
        let images: Vec<String> = self.notes_ui.drafts.get(&account).map(|draft| draft.note.attachments.iter().filter_map(|attachment| match attachment {
            NoteAttachment::LocalCopy { relative_path, is_image: true, .. } => Some(relative_path.clone()),
            _ => None,
        }).collect()).unwrap_or_default();
        let position = images.iter().position(|path| path == &relative).map_or(1, |index| index + 1);
        let place = if images.len() > 1 { format!("{position} / {} · ←/→ để chuyển ảnh", images.len()) } else { String::new() };
        self.notes_ui.image_current = Some(relative.clone());
        self.sticker_textures.insert(
            key.clone(),
            ctx.load_texture(&key, egui_image(&image), TextureOptions::LINEAR),
        );
        let focus = self
            .notes_ui
            .image_opener
            .take()
            .unwrap_or_else(|| Id::unique(("note_title", &account, nonce)));
        self.notes_ui.image_view = Some((key.clone(), focus));
        self.acct.dialogs.image_viewer = Some(ImageViewerModal {
            tex_key: key.clone(),
            hd_tex_key: None,
            full_url: String::new(),
            title: title.clone(),
            sender: place.clone(),
            time: String::new(),
            zoom: 1.0,
            pan: Vec2::ZERO,
            gallery: vec![GalleryPhoto {
                tex_key: key,
                thumb_url: String::new(),
                full_url: String::new(),
                title,
                sender: place,
                time: String::new(),
            }],
            gallery_index: 0,
        });
    }

    /// ←/→ in the note image viewer: load the previous or next image of the open note.
    fn step_note_image(&mut self, step: isize) {
        let account = self.user_uin.clone();
        let nonce = self.notes_ui.editor_nonce;
        let Some(current) = self.notes_ui.image_current.clone() else { return; };
        let images: Vec<String> = self.notes_ui.drafts.get(&account).map(|draft| draft.note.attachments.iter().filter_map(|attachment| match attachment {
            NoteAttachment::LocalCopy { relative_path, is_image: true, .. } => Some(relative_path.clone()),
            _ => None,
        }).collect()).unwrap_or_default();
        let Some(index) = images.iter().position(|path| path == &current) else { return; };
        let Some(next) = index.checked_add_signed(step).and_then(|next| images.get(next)).cloned() else { return; };
        let permit = self.notes_ui.image_work.permit();
        if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::LoadNoteImage { task: false, permit, account, nonce, relative: next.clone() }).is_ok()) {
            self.notes_ui.image_loading = Some(next);
            self.notes_ui.image_opener = self.notes_ui.image_view.as_ref().map(|(_, focus)| *focus);
        }
    }

    fn clear_note_image(&mut self) {
        self.notes_ui.image_loading = None;
        self.notes_ui.image_opener = None;
        if let Some((key, _)) = self.notes_ui.image_view.take() {
            if self
                .acct.dialogs.image_viewer
                .as_ref()
                .is_some_and(|viewer| viewer.tex_key == key)
            {
                self.acct.dialogs.image_viewer = None;
            }
            self.sticker_textures.remove(&key);
            self.texture_lru.remove(&key);
        }
    }

    pub(super) fn accept_note_previews(
        &mut self,
        ctx: &egui::Context,
        account: String,
        nonce: u64,
        images: Vec<(String, image::RgbaImage)>,
        failed: bool,
    ) {
        if !self.is_logged_in
            || self.account_switch_in_flight
            || self.user_uin != account
            || !self.notes_ui.editor_open
            || self.notes_ui.editor_nonce != nonce
        {
            return;
        }
        let Some(draft) = self.notes_ui.drafts.get(&account) else {
            return;
        };
        self.notes_ui.previews_loading = false;
        for (relative, image) in images {
            if self.notes_ui.previews.len() >= crate::note_image::MAX_PREVIEWS {
                break;
            }
            if draft.note.attachments.iter().any(|attachment| matches!(attachment,
                NoteAttachment::LocalCopy { relative_path, is_image: true, .. } if relative_path == &relative)) {
                self.notes_ui.previews.insert(relative.clone(), ctx.load_texture(
                    format!("note-file-{account}-{nonce}-{relative}"), egui_image(&image), TextureOptions::LINEAR));
            }
        }
        self.notes_ui.preview_error = if failed {
            "Chưa tải được một số ảnh xem trước. Hãy kiểm tra bản sao tệp rồi thử tải lại.".into()
        } else {
            String::new()
        };
    }

    pub(super) fn accept_note_attachments(
        &mut self,
        ctx: &egui::Context,
        account: String,
        nonce: u64,
        items: Vec<(NoteAttachment, Option<image::RgbaImage>)>,
        errors: Vec<String>,
    ) {
        if self.notes_ui.picking.as_ref() == Some(&(account.clone(), nonce)) {
            self.notes_ui.picking = None;
        }
        let active = self.is_logged_in
            && !self.account_switch_in_flight
            && self.user_uin == account
            && self.notes_ui.editor_open
            && self.notes_ui.editor_nonce == nonce
            && self
                .notes_ui
                .drafts
                .get(&account)
                .is_some_and(|draft| draft.note.deleted_at_ms.is_none());
        let as_blocks = std::mem::take(&mut self.notes_ui.image_blocks_for) == Some(nonce);
        if active {
            if let Some(draft) = self.notes_ui.drafts.get_mut(&account) {
                let images: Vec<String> = items
                    .iter()
                    .filter_map(|(attachment, _)| match attachment {
                        NoteAttachment::LocalCopy { relative_path, is_image: true, .. } if as_blocks => Some(relative_path.clone()),
                        _ => None,
                    })
                    .collect();
                for (attachment, preview) in items {
                    if let (NoteAttachment::LocalCopy { relative_path, .. }, Some(image)) =
                        (&attachment, preview)
                    {
                        if self.notes_ui.previews.len() < crate::note_image::MAX_PREVIEWS {
                            let texture = ctx.load_texture(
                                format!("note-file-{account}-{nonce}-{relative_path}"),
                                egui_image(&image),
                                TextureOptions::LINEAR,
                            );
                            self.notes_ui
                                .previews
                                .insert(relative_path.clone(), texture);
                        }
                    }
                    draft.add_attachment(attachment, ui_now_ms(ctx));
                }
                if !images.is_empty() {
                    let mut blocks = draft.note.content_blocks();
                    if let Some(last) = crate::note_blocks::insert_images(&mut blocks, self.notes_ui.blocks_ui.current, images) {
                        if blocks.get(last + 1).is_none() {
                            blocks.push(crate::note_blocks::NoteBlock::default());
                        }
                        draft.note.set_blocks(blocks);
                        self.notes_ui.blocks_ui.focus = Some((last + 1, Some(0)));
                        self.notes_ui.blocks_ui.scroll_to = Some(last);
                    }
                }
                self.notes_ui.file_error = errors.join("\n");
            }
        } else if let Ok(note) = PersonalNote::new(&account) {
            let mut abandoned = NoteDraft::new(note);
            for (attachment, _) in items {
                abandoned.add_attachment(attachment, 0);
            }
            abandoned.note.attachments.clear();
            abandoned.dirty = false;
            // Stale results belong only to this completed request, never a live draft.
            self.queue_note_job(account, NoteJob::Cleanup { draft: Box::new(abandoned), closed_chooser: true });
        }
    }

    pub(super) fn note_live_files(&self, account: &str) -> Vec<NoteAttachment> {
        self.notes_ui.drafts.get(account).map(|draft| draft.note.attachments.clone()).unwrap_or_default()
    }

    fn discard_note_files(&mut self, account: &str) -> bool {
        let result = crate::store::MessageStore::open(&crate::store::db_path_for_account(account));
        let Ok(store) = result else {
            self.notes_ui.file_error = "Chưa mở được dữ liệu để bỏ bản nháp. Hãy thử lại.".into();
            return false;
        };
        let Ok(notes) = PersonalNotes::new(&store.conn, account) else {
            self.notes_ui.file_error = "Chưa mở được dữ liệu để bỏ bản nháp. Hãy thử lại.".into();
            return false;
        };
        if let Some(mut draft) = self.notes_ui.drafts.remove(account) {
            draft.discard_files(&notes, &crate::account_manager::accounts_dir());
            if draft.cleanup_warning.is_some() {
                self.notes_ui.cleanup_pending.push(draft);
            }
        }
        true
    }

    pub(super) fn close_notes_for_identity_change(&mut self) {
        self.notes_ui.image_work.reset();
        self.notes_ui.file_loading = None;
        self.close_tasks_for_identity_change();
        self.notes_ui.reminder_work.reset();
        self.notes_ui.reminder_popup = None;
        self.notes_ui.reminder_identity = None;
        self.notes_ui.reminder_error.clear();
        self.notes_ui.history_work.cancel();
        self.notes_ui.file_chooser = None;
        if let Some(pending) = self.notes_ui.message_import.take() {
            self.notes_ui.import_recovery.retain(pending.import, pending.initial_text);
        }
        self.clear_note_image();
        self.leave_page(Page::Notes);
        self.notes_ui.editor_open = false;
        self.notes_ui.notes.clear();
        self.notes_ui.reminder_form = None;
        self.notes_ui.reminder_statuses.clear();
        self.notes_ui.loaded = false;
        self.notes_ui.query.clear();
        self.notes_ui.page = 0;
        self.notes_ui.labels.clear();
        self.notes_ui.error.clear();
        self.notes_ui.return_focus = None;
        self.notes_ui.account.clear();
        self.notes_ui.previews.clear();
        self.notes_ui.previews_requested = false;
        self.notes_ui.previews_loading = false;
        self.notes_ui.preview_error.clear();
        self.notes_ui.file_error.clear();
    }

    pub(super) fn invalidate_notes(&mut self) {
        self.invalidate_tasks();
        self.invalidate_note_reminder_reads();
        self.notes_ui.loaded = false;
        if self.acct.profile.shared_labels.ready {
            self.notes_ui
                .labels
                .retain(|id| self.acct.profile.shared_labels.catalog.iter().any(|l| l.id == *id));
        }
    }

    pub(super) fn flush_personal_note(&mut self) -> bool {
        if self.guard_pending_note_import() { return false; }
        if !self.guard_task_editor(false) { return false; }
        let account = self.user_uin.clone();
        if self.notes_ui.drafts.get(&account).is_some_and(|draft| draft.dirty) {
            self.invalidate_note_reminder_reads();
        }
        let Some(draft) = self.notes_ui.drafts.get_mut(&account) else {
            return true;
        };
        let result = (|| -> anyhow::Result<()> {
            let store =
                crate::store::MessageStore::open(&crate::store::db_path_for_account(&account))?;
            draft.flush_with_files(
                &account,
                &PersonalNotes::new(&store.conn, &account)?,
                &crate::account_manager::accounts_dir(),
                chrono::Utc::now().timestamp_millis(),
            )
        })();
        match result {
            Ok(()) => {
                self.notes_ui.loaded = false;
                true
            }
            Err(error) => {
                if let Some(draft) = self.notes_ui.drafts.get_mut(&account) {
                    draft.error = Some(format!("Chưa lưu được ghi chú: {error}"));
                }
                self.page = Page::Notes;
                self.notes_ui.editor_open = true;
                self.show_error_toast("Chưa lưu được ghi chú. Nội dung vẫn giữ trong ngăn soạn.", Some(super::RetryAction::NoteDraft));
                false
            }
        }
    }

    pub(super) fn flush_all_personal_notes(&mut self) -> bool {
        if self.guard_pending_note_import() { return false; }
        if !self.guard_task_editor(true) { return false; }
        if self.notes_ui.import_recovery.has_pending() {
            self.show_toast("Còn nội dung thêm vào ghi chú chưa lưu. Hãy đăng nhập lại đúng tài khoản để lưu hoặc bỏ thay đổi trước khi thoát.");
            return false;
        }
        if self.notes_ui.picking.is_some() {
            self.show_toast("Hãy hoàn tất hoặc hủy hộp chọn tệp trước khi thoát.");
            return false;
        }
        let mut success = true;
        for (account, draft) in &mut self.notes_ui.drafts {
            let result = (|| -> anyhow::Result<()> {
                let store =
                    crate::store::MessageStore::open(&crate::store::db_path_for_account(account))?;
                draft.flush_with_files(
                    account,
                    &PersonalNotes::new(&store.conn, account)?,
                    &crate::account_manager::accounts_dir(),
                    chrono::Utc::now().timestamp_millis(),
                )
            })();
            if let Err(error) = result {
                draft.error = Some(format!("Chưa lưu được ghi chú: {error}"));
                success = false;
            }
        }
        if !success {
            self.show_toast(
                "Chưa thể thoát vì còn ghi chú chưa lưu. Đăng nhập đúng tài khoản và thử lưu lại.",
            );
        }
        success
    }

    pub(super) fn tick_personal_notes(&mut self, ctx: &egui::Context) {
        let now = ui_now_ms(ctx);
        let suspended = !self.is_logged_in || self.account_switch_in_flight || self.lock.locked
            || !self.settings.enable_notifications || self.settings.tray_bubble_mode == super::TrayBubbleMode::Off;
        if suspended && !self.notes_ui.reminder_suspended {
            self.notes_ui.reminder_work.cancel_activation();
            self.invalidate_note_reminder_reads();
        }
        self.notes_ui.reminder_suspended = suspended;
        if (self.lock.locked || self.account_switch_in_flight || !self.is_logged_in)
            && (self.notes_ui.image_loading.is_some() || self.notes_ui.file_loading.is_some() || self.notes_ui.previews_loading || self.notes_ui.image_view.is_some()) {
            self.cancel_note_media();
        }
        if self.lock.locked && self.notes_ui.file_chooser.as_ref().is_some_and(|chooser| chooser.loading) {
            self.notes_ui.history_work.cancel();
            if let Some(chooser) = self.notes_ui.file_chooser.as_mut() {
                chooser.loading = false;
                chooser.error = "Đã dừng đọc lịch sử khi khóa ứng dụng. Hãy mở khóa rồi thử lại.".into();
            }
        }
        if self.account_switch_in_flight {
            self.notes_ui.history_work.cancel();
            if let Some(chooser) = self.notes_ui.file_chooser.as_mut() {
                if chooser.loading {
                    chooser.loading = false;
                    chooser.error = "Đã dừng tìm tệp khi chuyển tài khoản. Hãy thử lại nếu còn ở tài khoản này.".into();
                }
            }
            return;
        }
        if self.is_logged_in && self.notes_ui.message_import.is_none() {
            if let Some((import, initial_text)) = self.notes_ui.import_recovery.take(&self.user_uin) {
                self.begin_note_import(ctx, import, initial_text);
            }
        }
        if !self.notes_ui.snoozed.is_empty() && !suspended && self.notes_ui.reminder_popup.is_none() {
            let wall = chrono::Utc::now().timestamp_millis();
            let account = self.user_uin.clone();
            self.notes_ui.snoozed.retain(|(_, preview)| preview.claim.account_id == account);
            if let Some(index) = self.notes_ui.snoozed.iter().position(|(at, _)| *at <= wall) {
                let (_, preview) = self.notes_ui.snoozed.remove(index);
                let request = self.notes_ui.reminder_work.request(&self.user_uin, self.active_account_epoch);
                self.notes_ui.reminder_popup = Some(NoteReminderPopup { request, preview, created_at: ctx.input(|i| i.time) });
            }
            ctx.request_repaint_after(Duration::from_secs(30));
        }
        if self.notes_ui.message_import.is_some() || self.tasks_ui.editor.is_some() { return; }
        if let Some(draft) = self.notes_ui.drafts.get(&self.user_uin) {
            if draft.due(now) {
                self.flush_personal_note();
            } else if draft.dirty && draft.error.is_none() {
                ctx.request_repaint_after(Duration::from_millis(
                    crate::note_draft::AUTOSAVE_DELAY_MS,
                ));
            }
        }
    }

    pub(super) fn cancel_note_media(&mut self) {
        self.notes_ui.image_work.reset();
        self.clear_note_image();
        self.notes_ui.file_loading = None;
        self.notes_ui.previews_requested = false;
        self.notes_ui.previews_loading = false;
    }

    pub(super) fn suspend_note_editor_for_task(&mut self) {
        self.cancel_note_media();
        self.notes_ui.previews.clear();
        self.notes_ui.previews_requested = false;
        self.notes_ui.previews_loading = false;
        self.notes_ui.preview_error.clear();
        self.notes_ui.history_work.cancel();
        self.notes_ui.file_chooser = None;
        self.notes_ui.editor_open = false;
    }

    pub(super) fn nav_open_notes(&mut self) {
        if !self.guard_task_editor(false) { return; }
        self.page = Page::Notes;
        self.notes_ui.loaded = false;
    }

    fn load_personal_notes(&mut self) {
        if self.notes_ui.account != self.user_uin {
            self.notes_ui.image_work.reset();
            self.notes_ui.file_loading = None;
            self.notes_ui.account = self.user_uin.clone();
            self.notes_ui.notes.clear();
            self.notes_ui.loaded = false;
            self.notes_ui.query.clear();
            self.notes_ui.page = 0;
            self.notes_ui.labels.clear();
            self.notes_ui.view = None;
            self.notes_ui.error.clear();
            self.notes_ui.confirm_delete = false;
            self.notes_ui.confirm_discard = false;
            self.notes_ui.editor_open = self.notes_ui.drafts.contains_key(&self.user_uin);
            self.notes_ui.focus_editor = self.notes_ui.editor_open;
            self.notes_ui.editor_nonce = self.notes_ui.editor_nonce.wrapping_add(1);
        }
        if self.notes_ui.loaded || self.account_switch_in_flight {
            return;
        }
        if self.acct.profile.shared_labels.ready {
            self.notes_ui
                .labels
                .retain(|id| self.acct.profile.shared_labels.catalog.iter().any(|l| l.id == *id));
        }
        self.notes_ui.loaded = true;
        let result = (|| -> anyhow::Result<_> {
            let store = crate::store::MessageStore::open(&crate::store::db_path_for_account(
                &self.user_uin,
            ))?;
            let notes = PersonalNotes::new(&store.conn, &self.user_uin)?;
            let snapshot = notes.list(
                self.notes_ui.view.unwrap_or(NoteView::All),
                "",
                &[],
            )?;
            let mut statuses = HashMap::new();
            for note in &snapshot {
                if let Some(id) = note.id.filter(|_| note.reminder.is_some()) {
                    if let Some(status) = notes.reminder_status(id, &chrono::Local)? {
                        statuses.insert(id, status);
                    }
                }
            }
            Ok((snapshot, statuses))
        })();
        match result {
            Ok((notes, statuses)) => {
                self.notes_ui.notes = notes;
                self.notes_ui.reminder_statuses = statuses;
                self.notes_ui.error.clear();
            }
            Err(error) => {
                self.notes_ui.notes.clear();
                self.notes_ui.reminder_statuses.clear();
                self.notes_ui.error = format!("Không thể tải ghi chú: {error}");
            }
        }
    }

    pub(super) fn edit_personal_note(&mut self, ctx: &egui::Context, note: PersonalNote) -> bool {
        if !self.flush_personal_note() {
            return false;
        }
        self.notes_ui.image_work.reset();
        self.notes_ui.file_loading = None;
        self.clear_note_image();
        self.notes_ui.history_work.cancel();
        self.notes_ui.file_chooser = None;
        if let Some(previous) = self.notes_ui.drafts.remove(&self.user_uin) {
            if previous.cleanup_warning.is_some() {
                self.notes_ui.cleanup_pending.push(previous);
            }
        }
        self.notes_ui.previews.clear();
        self.notes_ui.previews_requested = false;
        self.notes_ui.previews_loading = false;
        self.notes_ui.preview_error.clear();
        self.notes_ui.file_error.clear();
        self.notes_ui
            .drafts
            .insert(self.user_uin.clone(), NoteDraft::new(note));
        self.notes_ui.editor_open = true;
        self.notes_ui.focus_editor = true;
        controls::pane_restore(ctx, "note");
        self.notes_ui.editor_nonce = self.notes_ui.editor_nonce.wrapping_add(1);
        self.notes_ui.confirm_delete = false;
        self.notes_ui.confirm_discard = false;
        self.notes_ui.return_focus = ctx.memory(|m| m.focused());
        true
    }

    /// "Trích vào ghi chú đang mở": the message becomes a Zalo block at the end of the open note.
    pub(super) fn quote_message_into_note(&mut self, thread: &str, message: &ChatMessage) {
        let is_file = messages::is_zalo_file_or_video_message(message)
            || matches!(message.kind, crate::message_model::MessageKind::Photo | crate::message_model::MessageKind::Voice);
        let import = match crate::note_message::MessageImport::new(&self.user_uin, thread, message, is_file) {
            Ok(import) => import,
            Err(error) => { self.show_toast(error.to_string()); return; }
        };
        let Some(draft) = self.notes_ui.drafts.get_mut(&self.user_uin).filter(|_| self.notes_ui.editor_open) else {
            self.show_toast("Chưa có ghi chú nào đang mở.");
            return;
        };
        let mut blocks = draft.note.content_blocks();
        if blocks.last().is_some_and(|block| block.kind == crate::note_blocks::BlockKind::Text && block.text.is_empty()) {
            blocks.pop();
        }
        if blocks.len() >= crate::note_blocks::MAX_BLOCKS {
            self.show_toast("Ghi chú đã quá dài, không thêm được khối mới.");
            return;
        }
        let mut block = crate::note_blocks::NoteBlock::new(crate::note_blocks::BlockKind::Message, import.text.trim());
        block.source = Some(import.source);
        blocks.push(block);
        let at = blocks.len() - 1;
        draft.note.set_blocks(blocks);
        let title = note_title_or_untitled(&draft.note);
        self.notes_ui.blocks_ui.scroll_to = Some(at);
        self.show_toast(format!("Đã trích tin nhắn vào “{}”.", note_board::preview(&title, 40)));
    }

    pub(super) fn open_message_note(&mut self, ctx: &egui::Context, thread: &str, message: &ChatMessage) {
        if !self.is_logged_in || self.account_switch_in_flight || !self.flush_personal_note() {
            return;
        }
        let is_file = messages::is_zalo_file_or_video_message(message)
            || matches!(message.kind, crate::message_model::MessageKind::Photo | crate::message_model::MessageKind::Voice);
        let import = match crate::note_message::MessageImport::new(&self.user_uin, thread, message, is_file) {
            Ok(import) => import,
            Err(error) => { self.show_toast(error.to_string()); return; }
        };
        let initial_text = import.text.clone();
        self.begin_note_import(ctx, import, initial_text);
    }

    fn guard_pending_note_import(&mut self) -> bool {
        let Some(pending) = self.notes_ui.message_import.as_mut() else { return false; };
        if pending.import.text == pending.initial_text { return false; }
        pending.confirm_cancel = true;
        pending.error = "Chọn ghi chú để lưu nội dung vừa sửa, hoặc bấm Bỏ thay đổi rồi thực hiện lại thao tác rời đi.".into();
        self.page = Page::Notes;
        self.notes_ui.editor_open = true;
        true
    }

    fn begin_note_import(&mut self, ctx: &egui::Context, import: crate::note_message::MessageImport, initial_text: String) {
        self.notes_ui.history_work.cancel();
        self.notes_ui.file_chooser = None;
        // Read the chooser snapshot once; searches below stay entirely in RAM.
        let result = (|| -> anyhow::Result<Vec<PersonalNote>> {
            let store = crate::store::MessageStore::open(&crate::store::db_path_for_account(&self.user_uin))?;
            let notes = PersonalNotes::new(&store.conn, &self.user_uin)?;
            let mut available = notes.list(NoteView::All, "", &[])?;
            available.extend(notes.list(NoteView::Archive, "", &[])?);
            Ok(available)
        })();
        let (notes, error) = match result {
            Ok(notes) => (notes, String::new()),
            Err(_) => (Vec::new(), "Chưa tải được danh sách ghi chú. Đóng và thử lại để chọn ghi chú có sẵn.".into()),
        };
        let previous_editor_open = self.notes_ui.editor_open;
        let previous_page = self.page;
        self.nav_open_notes();
        self.load_personal_notes();
        // Reuse the existing navigation/key guards while the chooser owns input.
        self.notes_ui.editor_open = true;
        self.notes_ui.import_nonce = self.notes_ui.import_nonce.wrapping_add(1);
        self.notes_ui.message_import = Some(NoteImportUi {
            import, notes, query: String::new(), error, focus: true,
            opener: ctx.memory(|m| m.focused()),
            previous_editor_open, previous_page,
            initial_text, confirm_cancel: false,
        });
    }

    fn render_note_import(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(mut pending) = self.notes_ui.message_import.take() else { return; };
        if !self.is_logged_in || self.account_switch_in_flight || pending.import.account != self.user_uin {
            self.notes_ui.import_recovery.retain(pending.import, pending.initial_text);
            return;
        }
        let mut open = true;
        let mut cancel = false;
        let mut target = None;
        let mut discard = false;
        let screen = ctx.content_rect();
        egui::Window::new("Thêm vào ghi chú")
            .id(Id::unique(("note_message_import", &self.user_uin, self.notes_ui.import_nonce)))
            .title_bar(false).collapsible(false).resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .min_width(520.0_f32.min((screen.width() - 32.0).max(120.0))).max_width(520.0_f32.min((screen.width() - 32.0).max(120.0)))
            .max_height((screen.height() - 64.0).max(120.0))
            .frame(egui::Frame::new().fill(pal.bg_elevated).stroke(Stroke::new(1.0_f32, pal.border)).corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(16)).shadow(ctx.global_style().visuals.popup_shadow).stroke_inside())
            .show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Thêm vào ghi chú").font(role_font_weighted(TextRole::Title, Weight::SemiBold)).color(pal.text_primary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::icon_button(ui, pal, lucide::X, "Đóng (Esc)", true).clicked() { open = false; }
                    });
                });
                ui.label(RichText::new(format!("Nguồn: {}", pending.import.source.display_name)).role(TextRole::Label).color(pal.text_secondary));
                ui.label(RichText::new("Sửa nội dung trước khi chọn ghi chú. Chưa lưu cho đến khi bạn chọn.").role(TextRole::Caption).color(pal.text_muted));
                let response = ui.add(egui::TextEdit::multiline(&mut pending.import.text)
                    .hint_text("Nội dung thêm vào")
                    .desired_rows(4).desired_width(ui.available_width())).named("Nội dung thêm vào ghi chú");
                if pending.focus { response.request_focus(); pending.focus = false; }
                if !pending.error.is_empty() {
                    controls::notice(ui, pal, controls::Tone::Danger, &pending.error, None);
                }
                if pending.confirm_cancel {
                    ui.label(RichText::new("Bỏ phần nội dung vừa sửa chưa được thêm vào ghi chú?").role(TextRole::Body).color(pal.text_primary));
                    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 30.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::danger_button(ui, pal, "Bỏ thay đổi", true).clicked() { discard = true; }
                        if controls::secondary_button(ui, pal, "Tiếp tục chỉnh sửa", true).clicked() { pending.confirm_cancel = false; }
                    });
                } else {
                    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 30.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::primary_button(ui, pal, "Tạo ghi chú mới", true).clicked() {
                            match PersonalNote::new(&self.user_uin) {
                                Ok(note) => target = Some(note),
                                Err(error) => pending.error = error.to_string(),
                            }
                        }
                        if controls::secondary_button(ui, pal, "Hủy", true).clicked() { cancel = true; }
                    });
                }
                ui.separator();
                let query = pending.query.trim().to_lowercase();
                let matches: Vec<_> = pending.notes.iter().filter(|note| query.is_empty()
                    || note.title.to_lowercase().contains(&query) || note.body.to_lowercase().contains(&query)).collect();
                controls::section_header(ui, pal, "Hoặc thêm vào ghi chú có sẵn", Some(matches.len()), None);
                controls::search_field(ui, pal, &mut pending.query, "Tìm tiêu đề hoặc nội dung", "Tìm ghi chú để thêm tin nhắn", ui.available_width());
                if matches.len() > 48 {
                    ui.label(RichText::new("Chỉ hiện 48 kết quả đầu, hãy thu hẹp tìm kiếm.").role(TextRole::Caption).color(pal.text_muted));
                }
                egui::ScrollArea::vertical().id_salt("note_import_results").max_height(260.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for note in matches.into_iter().take(48) {
                        ui.push_id(note.id, |ui| {
                            let title = if note.title.trim().is_empty() { "Ghi chú không tiêu đề" } else { &note.title };
                            let title = format!("{}{}", super::note_board::preview(title, 100), if note.archived { " (Lưu trữ)" } else { "" });
                            let icon = if note.archived { lucide::ARCHIVE } else { lucide::STICKY_NOTE };
                            if controls::menu_item(ui, pal, Some(icon), &title, None, true, false).on_hover_text(&note.title).clicked() {
                                target = Some(note.clone());
                            }
                        });
                    }
                });
            });
        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let dismiss = if escape && pending.confirm_cancel {
            pending.confirm_cancel = false;
            false
        } else { cancel || !open || escape };
        if dismiss && pending.import.text != pending.initial_text && !discard {
            pending.confirm_cancel = true;
            self.notes_ui.message_import = Some(pending);
            return;
        }
        if dismiss || discard {
            self.notes_ui.editor_open = pending.previous_editor_open;
            self.page = pending.previous_page;
            if let Some(id) = pending.opener { ctx.memory_mut(|m| m.request_focus(id)); }
            return;
        }
        if let Some(mut note) = target {
            match pending.import.apply(&mut note) {
                Ok(()) => {
                    if self.edit_personal_note(ctx, note) {
                        if let Some(draft) = self.notes_ui.drafts.get_mut(&self.user_uin) {
                            draft.changed(ui_now_ms(ctx));
                        }
                        ctx.request_repaint_after(Duration::from_millis(crate::note_draft::AUTOSAVE_DELAY_MS));
                        return;
                    }
                    pending.error = "Hãy lưu lại bản nháp đang mở trước khi thêm tin nhắn.".into();
                }
                Err(error) => pending.error = error.to_string(),
            }
        }
        self.notes_ui.message_import = Some(pending);
    }

    /// Ctrl+Shift+N on any screen: a new note in a floating window over the current screen,
    /// without leaving it. Closing the window returns to exactly where the user was.
    pub(super) fn render_floating_note(&mut self, root: &mut egui::Ui, pal: &ThemePalette) {
        let ctx = &root.ctx().clone();
        let note_open = self.notes_ui.editor_open && self.notes_ui.drafts.contains_key(&self.user_uin);
        ctx.data_mut(|data| data.insert_temp(Id::unique(NOTE_OPEN_FLAG), note_open && self.is_logged_in));
        if !self.is_logged_in || self.account_switch_in_flight || self.lock.locked {
            return;
        }
        if let Some(source) = self.notes_ui.blocks_ui.open_source.take() {
            self.jump_to_message_source(&source, Page::Notes);
        }
        let shortcut = self.notes_ui.message_import.is_none()
            && self.notes_ui.file_chooser.is_none()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::N));
        if shortcut {
            if let Ok(note) = PersonalNote::new(&self.user_uin) {
                if self.edit_personal_note(ctx, note) {
                    self.notes_ui.floating = self.page != Page::Notes;
                    self.notes_ui.focus_editor = false;
                    self.notes_ui.focus_body = true;
                } else {
                    self.show_toast("Hãy lưu hoặc hoàn tất ghi chú đang mở trước khi ghi nhanh ghi chú mới.");
                }
            }
        }
        self.render_note_stickies(ctx, pal);
        if self.page == Page::Notes || !self.notes_ui.editor_open {
            self.notes_ui.floating = false;
            return;
        }
        if self.notes_ui.floating {
            self.render_note_editor(root, pal);
            self.render_note_file_chooser(ctx);
        }
    }

    /// Ctrl+P "Tìm trong mọi trang": titles and block text of every page; Enter opens the note
    /// with the cursor in the block that matched.
    fn render_page_search(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some((query, pick)) = self.notes_ui.page_search.as_mut() else { return; };
        let hits = crate::personal_notes::search_pages(&self.notes_ui.notes, query, PAGE_SEARCH_LIMIT);
        let (up, down, enter, escape) = ctx.input_mut(|input| {
            (
                input.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                input.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                input.consume_key(egui::Modifiers::NONE, Key::Enter),
                input.consume_key(egui::Modifiers::NONE, Key::Escape),
            )
        });
        if up {
            *pick = pick.saturating_sub(1);
        }
        if down {
            *pick = (*pick + 1).min(hits.len().saturating_sub(1));
        }
        let mut chosen = enter.then_some(*pick).filter(|at| *at < hits.len());
        let mut close = escape;
        let screen = ctx.content_rect();
        let width = 560.0_f32.min(screen.width() - 32.0);
        egui::Area::new(Id::unique("note_page_search"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(screen.center().x - width / 2.0, screen.top() + 80.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).fill(pal.bg_elevated).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(12)).show(ui, |ui| {
                    ui.set_width(width - 24.0);
                    let field = ui.add(egui::TextEdit::singleline(query).hint_text("Tìm trong mọi trang…").desired_width(f32::INFINITY).font(role_font_weighted(TextRole::Body, Weight::Regular)));
                    if !field.has_focus() && !close {
                        field.request_focus();
                    }
                    if field.changed() {
                        *pick = 0;
                    }
                    ui.add_space(6.0);
                    if query.trim().is_empty() {
                        ui.label(RichText::new("Gõ để tìm theo tiêu đề và nội dung. ↑/↓ để chọn, Enter để mở, Esc để đóng.").role(TextRole::Caption).color(pal.text_muted));
                    } else if hits.is_empty() {
                        ui.label(RichText::new("Không tìm thấy trang nào.").role(TextRole::Caption).color(pal.text_muted));
                    }
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        for (at, hit) in hits.iter().enumerate() {
                            let note = &self.notes_ui.notes[hit.note];
                            let title = if note.title.trim().is_empty() { "Không có tiêu đề".to_owned() } else { note_board::preview(&note.title, 70) };
                            let row = ui.scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(lucide::FILE_TEXT).font(icon_font(14.0)).color(pal.text_muted));
                                    ui.label(RichText::new(title).role(TextRole::Body).color(pal.text_primary));
                                });
                                if !hit.excerpt.is_empty() {
                                    ui.label(RichText::new(&hit.excerpt).role(TextRole::Caption).color(pal.text_secondary));
                                }
                            });
                            let response = row.response.on_hover_cursor(CursorIcon::PointingHand);
                            if at == *pick || response.hovered() {
                                ui.painter().rect_filled(response.rect, CornerRadius::same(6), pal.bg_hover.gamma_multiply(0.6));
                            }
                            if at == *pick && (up || down) {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() {
                                chosen = Some(at);
                            }
                        }
                    });
                });
            });
        if let Some(hit) = chosen.and_then(|at| hits.get(at)) {
            let note = self.notes_ui.notes[hit.note].clone();
            if self.edit_personal_note(ctx, note) {
                self.notes_ui.focus_editor = false;
                self.notes_ui.focus_block = hit.block;
                close = true;
            } else {
                self.show_toast("Hãy lưu hoặc hoàn tất ghi chú đang mở trước khi mở trang khác.");
            }
        }
        if close {
            self.notes_ui.page_search = None;
        }
    }

    pub(super) fn render_personal_notes(&mut self, root: &mut egui::Ui, pal: &ThemePalette) {
        let ctx = &root.ctx().clone();
        self.load_personal_notes();
        let mut create: Option<NewNote> = None;
        let mut manage_labels = false;
        let mut selected = None;
        let mut card_action: Option<(CardAction, PersonalNote)> = None;
        let mut note_drop: Option<(i64, i64)> = None;
        let mut columns_seen: Option<usize> = None;
        if ctx.input(|input| input.pointer.any_released() || !input.pointer.any_down()) && self.notes_ui.dragging.is_some() {
            self.notes_ui.dragging = self.notes_ui.dragging.filter(|_| ctx.input(|input| input.pointer.any_released()));
        }
        if self.notes_ui.full_page && (!self.notes_ui.editor_open || !controls::pane_maximized(ctx, "note")) {
            self.notes_ui.full_page = false;
        }
        if self.notes_ui.full_page {
            self.render_note_tree(root, pal);
        }
        self.render_note_editor(root, pal);
        let board_enabled = !self.notes_ui.editor_open || !controls::pane_modal(ctx);
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, Key::N)) && board_enabled {
            create = Some(NewNote::Capture { checklist: false });
        }
        if self.notes_ui.message_import.is_none() && ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, Key::P)) {
            self.notes_ui.page_search = Some((String::new(), 0));
        }
        self.render_page_search(ctx, pal);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(pal.bg_app).inner_margin(Margin::symmetric(20, 16)))
            .show(root, |ui| {
                ui.push_id(("notes_board", self.user_uin.clone()), |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    ui.add_enabled_ui(
                        board_enabled && self.notes_ui.message_import.is_none() && !self.account_switch_in_flight,
                        |ui| {
                            let filters_before = (
                                self.notes_ui.view,
                                self.notes_ui.query.clone(),
                                self.notes_ui.labels.clone(),
                                self.notes_ui.filter.clone(),
                            );
                            let mut view = self.notes_ui.view.unwrap_or(NoteView::All);
                            let wide = ui.available_width() >= 640.0;
                            let mut header_controls = |ui: &mut egui::Ui| {
                                let (main, _) = controls::split_button(ui, pal, "Ghi chú mới", true, |ui| {
                                    let close = |ui: &mut egui::Ui| egui::Popup::close_all(ui.ctx());
                                    if controls::menu_item(ui, pal, Some(lucide::STICKY_NOTE), "Ghi chú", Some("Ctrl+N"), true, false).clicked() {
                                        create = Some(NewNote::Capture { checklist: false });
                                        close(ui);
                                    }
                                    if controls::menu_item(ui, pal, Some(lucide::LIST_CHECKS), "Checklist", None, true, false).clicked() {
                                        create = Some(NewNote::Capture { checklist: true });
                                        close(ui);
                                    }
                                    if controls::menu_item(ui, pal, Some(lucide::IMAGE), "Ghi chú có ảnh", None, true, false).clicked() {
                                        create = Some(NewNote::WithImage);
                                        close(ui);
                                    }
                                    ui.separator();
                                    if controls::menu_item(ui, pal, Some(lucide::REFRESH), "Tải lại danh sách", None, true, false).clicked() {
                                        self.notes_ui.loaded = false;
                                        close(ui);
                                    }
                                });
                                if main.on_hover_text("Ghi nhanh một ghi chú (Ctrl+N, hoặc Ctrl+Shift+N ở mọi màn hình)").clicked() {
                                    create = Some(NewNote::Capture { checklist: false });
                                }
                                controls::segmented(ui, pal, &mut self.notes_ui.list, &[(false, "Lưới"), (true, "Danh sách")]);
                            };
                            let count = self.notes_ui.notes.len();
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Ghi chú").font(role_font_weighted(TextRole::Heading, Weight::SemiBold)));
                                let noun = match view {
                                    NoteView::Trash => format!("{count} ghi chú trong thùng rác"),
                                    NoteView::Archive => format!("{count} ghi chú lưu trữ"),
                                    NoteView::All => format!("{count} ghi chú"),
                                };
                                ui.label(RichText::new(noun).role(TextRole::Label).color(pal.text_muted));
                                if wide {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), &mut header_controls);
                                }
                            });
                            if !wide {
                                ui.horizontal_wrapped(&mut header_controls);
                            }
                            ui.horizontal_wrapped(|ui| {
                                if controls::segmented(ui, pal, &mut view, &[(NoteView::All, "Tất cả"), (NoteView::Archive, "Lưu trữ"), (NoteView::Trash, "Thùng rác")]) {
                                    self.notes_ui.view = Some(view);
                                    self.notes_ui.loaded = false;
                                }
                                let (hint, name) = if view == NoteView::Trash { ("Tìm trong thùng rác", "Tìm trong thùng rác") } else { ("Tìm tiêu đề hoặc nội dung", "Tìm ghi chú") };
                                let width = (ui.available_width() - 120.0).clamp(160.0, 360.0);
                                controls::search_field(ui, pal, &mut self.notes_ui.query, hint, name, width);
                                note_filter_button(ui, pal, &mut self.notes_ui.filter);
                                if controls::icon_button(ui, pal, lucide::TAG, "Quản lý phân loại", true).clicked() {
                                    manage_labels = true;
                                }
                            });
                            let catalog = &self.acct.profile.shared_labels.catalog;
                            if !catalog.is_empty() {
                                let labels = &mut self.notes_ui.labels;
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                    if controls::filter_chip(ui, pal, labels.is_empty(), "Mọi nhãn", None).clicked() {
                                        labels.clear();
                                    }
                                    for label in catalog {
                                        let active = labels.contains(&label.id);
                                        let chip = controls::filter_chip(ui, pal, active, &label.name, Some(rgb(label.color)))
                                            .on_hover_text_named(format!("Lọc theo nhãn {}", label.name));
                                        if chip.clicked() {
                                            labels.retain(|id| *id != label.id);
                                            if !active {
                                                labels.push(label.id);
                                            }
                                        }
                                    }
                                });
                            }
                            if !self.notes_ui.error.is_empty() {
                                controls::notice(ui, pal, controls::Tone::Danger, &self.notes_ui.error, None);
                            }
                            if !self.notes_ui.cleanup_pending.is_empty()
                                && controls::notice(ui, pal, controls::Tone::Warning, "Còn bản sao tệp chưa dọn được. Nội dung đã lưu vẫn được giữ.", Some("Thử dọn tệp lại"))
                            {
                                for draft in std::mem::take(&mut self.notes_ui.cleanup_pending) {
                                    let owner = draft.note.account_id.clone();
                                    self.queue_note_job(owner, NoteJob::Cleanup { draft: Box::new(draft), closed_chooser: false });
                                }
                            }
                            if !self.notes_ui.editor_open
                                && self.notes_ui.drafts.get(&self.user_uin).is_some_and(|draft| draft.dirty)
                                && controls::notice(ui, pal, controls::Tone::Info, "Bạn có một bản nháp chưa lưu.", Some("Tiếp tục bản nháp chưa lưu"))
                            {
                                self.notes_ui.editor_open = true;
                                self.notes_ui.focus_editor = true;
                            }
                            match view {
                                NoteView::All => {
                                    if let Some(new) = quick_capture(ui, pal) {
                                        create = Some(new);
                                    }
                                }
                                NoteView::Trash => {
                                    ui.label(RichText::new("Ghi chú ở đây không hiện trên bảng và không nhắc lịch. Mở một ghi chú để xem; muốn sửa thì khôi phục trước.").role(TextRole::Label).color(pal.text_secondary));
                                }
                                NoteView::Archive => {
                                    ui.label(RichText::new("Ghi chú lưu trữ không hiện trên bảng chính. Bỏ lưu trữ để đưa trở lại.").role(TextRole::Label).color(pal.text_secondary));
                                }
                            }
                            if filters_before != (self.notes_ui.view, self.notes_ui.query.clone(), self.notes_ui.labels.clone(), self.notes_ui.filter.clone()) {
                                self.notes_ui.page = 0;
                            }
                            let query = self.notes_ui.query.trim().to_lowercase();
                            let loaded_ids: std::collections::HashSet<i64> = self.notes_ui.notes.iter().filter_map(|note| note.id).collect();
                            let visible: Vec<_> = self
                                .notes_ui
                                .notes
                                .iter()
                                .filter(|n| {
                                    (!query.is_empty() || n.parent_id.is_none_or(|parent| !loaded_ids.contains(&parent)))
                                        && crate::labels::matches_any(&n.label_ids, &self.notes_ui.labels)
                                        && self.notes_ui.filter.matches(n)
                                        && (query.is_empty()
                                            || n.title.to_lowercase().contains(&query)
                                            || n.body.to_lowercase().contains(&query))
                                })
                                .collect();
                            let range = super::note_board::page_range(&mut self.notes_ui.page, visible.len());
                            if visible.len() > super::note_board::PAGE_SIZE {
                                match controls::pager(ui, pal, range.start, range.end, visible.len()) {
                                    -1 => self.notes_ui.page = self.notes_ui.page.saturating_sub(1),
                                    1 => self.notes_ui.page = self.notes_ui.page.saturating_add(1),
                                    _ => {}
                                }
                            }
                            let range = super::note_board::page_range(&mut self.notes_ui.page, visible.len());
                            let visible = &visible[range];
                            let list = self.notes_ui.list;
                            let sortable = view == NoteView::All
                                && query.is_empty()
                                && self.notes_ui.labels.is_empty()
                                && self.notes_ui.filter.active_count() == 0;
                            let now = chrono::Local::now();
                            let dragging = self.notes_ui.dragging.filter(|_| sortable);
                            let pointer = ui.input(|input| input.pointer.interact_pos());
                            let released = ui.input(|input| input.pointer.any_released());
                            let mut card_rects: Vec<(i64, Rect)> = Vec::new();
                            egui::ScrollArea::vertical()
                                .id_salt(("notes_scroll", &self.user_uin, self.notes_ui.page, &query, &self.notes_ui.labels))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    if visible.is_empty() {
                                        let (title, hint) = match view {
                                            NoteView::Trash => ("Thùng rác trống", "Ghi chú đã xóa sẽ nằm ở đây."),
                                            NoteView::Archive => ("Chưa có ghi chú lưu trữ", "Lưu trữ ghi chú để cất khỏi bảng chính mà không xóa."),
                                            NoteView::All => ("Chưa có ghi chú phù hợp", "Ghi nhanh một ý ở ô phía trên hoặc bỏ bộ lọc."),
                                        };
                                        controls::empty_state(ui, pal, lucide::STICKY_NOTE, title, hint);
                                    }
                                    let width = if list { ui.available_width().min(720.0) } else { ui.available_width() };
                                    let columns = if list { 1 } else { (((width + 12.0) / (NOTE_CARD_MIN + 12.0)) as usize).max(1) };
                                    let pinned_any = view == NoteView::All && visible.iter().any(|note| note.pinned);
                                    for (pinned, heading) in [(true, "Đã ghim"), (false, "Ghi chú khác")] {
                                        let group: Vec<_> = visible.iter().copied().filter(|n| !pinned_any || n.pinned == pinned).collect();
                                        if group.is_empty() || (!pinned_any && pinned) {
                                            continue;
                                        }
                                        if pinned_any {
                                            controls::section_header(ui, pal, heading, Some(group.len()), None);
                                        }
                                        ui.allocate_ui(Vec2::new(width, 0.0), |ui| {
                                            ui.spacing_mut().item_spacing = Vec2::splat(12.0);
                                            ui.columns(columns, |uis| {
                                                for (column, ui) in uis.iter_mut().enumerate() {
                                                    for note in group.iter().skip(column).step_by(columns) {
                                                        let reminder = note.id.and_then(|id| self.notes_ui.reminder_statuses.get(&id)).map(|status| note_reminder_status_text(*status));
                                                        let is_dragged = dragging.is_some() && dragging == note.id;
                                                        let last_rect = note.id.and_then(|id| ui.data(|data| data.get_temp::<Rect>(Id::unique(("note_card_rect", id)))));
                                                        let drop_target = dragging.is_some() && !is_dragged
                                                            && dragging_pinned(&self.notes_ui.notes, dragging) == Some(note.pinned)
                                                            && pointer.zip(last_rect).is_some_and(|(at, rect)| rect.contains(at));
                                                        let card = NoteCard {
                                                            note,
                                                            labels: &self.acct.profile.shared_labels.catalog,
                                                            threads: &self.acct.thread_data.threads,
                                                            reminder,
                                                            account: &self.user_uin,
                                                            view,
                                                            edited: crate::note_filter::edited_caption(note.updated_at_ms, now),
                                                            sortable,
                                                            dragging: is_dragged,
                                                            drop_target,
                                                            subpages: note.id.map_or(0, |id| self.notes_ui.notes.iter().filter(|other| other.parent_id == Some(id)).count()),
                                                        };
                                                        let outcome = card.show(ui, pal);
                                                        if let Some(id) = note.id {
                                                            ui.data_mut(|data| data.insert_temp(Id::unique(("note_card_rect", id)), outcome.rect));
                                                            card_rects.push((id, outcome.rect));
                                                            if outcome.drag_started && sortable {
                                                                self.notes_ui.dragging = Some(id);
                                                            }
                                                        }
                                                        match outcome.action {
                                                            Some(CardAction::Open) => selected = Some((*note).clone()),
                                                            Some(action) => card_action = Some((action, (*note).clone())),
                                                            None => {}
                                                        }
                                                    }
                                                }
                                            });
                                        });
                                        ui.add_space(8.0);
                                    }
                                    if let Some(dragged) = dragging {
                                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                                        if released {
                                            let target = pointer.and_then(|at| card_rects.iter().find(|(id, rect)| *id != dragged && rect.contains(at)).map(|(id, _)| *id));
                                            if let Some(target) = target {
                                                note_drop = Some((dragged, target));
                                            }
                                        }
                                    }
                                    if columns_seen.is_none() {
                                        columns_seen = Some(columns);
                                    }
                                });
                        },
                    );
                });
            });
        if manage_labels {
            self.open_label_manager(false);
        }
        if let Some((dragged, target)) = note_drop {
            self.move_note_to(dragged, target);
        }
        if ctx.input(|input| input.pointer.any_released()) {
            self.notes_ui.dragging = None;
        }
        if let Some((action, note)) = card_action {
            match action {
                CardAction::Move(step) => self.move_note_by_key(note, step, columns_seen.unwrap_or(1)),
                action => self.note_card_action(action, note),
            }
        }
        self.render_board_delete(ctx, pal);
        match create {
            Some(NewNote::Capture { checklist }) => {
                if let Ok(mut note) = PersonalNote::new(&self.user_uin) {
                    if checklist {
                        note.checklist.push(ChecklistItem::default());
                    }
                    if self.edit_personal_note(ctx, note) {
                        self.notes_ui.focus_editor = false;
                        if checklist {
                            self.notes_ui.focus_check = Some(0);
                        } else {
                            self.notes_ui.focus_body = true;
                        }
                    }
                }
            }
            Some(NewNote::WithImage) => {
                if let Ok(note) = PersonalNote::new(&self.user_uin) {
                    if self.edit_personal_note(ctx, note) {
                        let account = self.user_uin.clone();
                        let nonce = self.notes_ui.editor_nonce;
                        if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::PickNoteAttachments { task: false, account: account.clone(), nonce, mode: attachments::PickMode::Images, paths: None, clipboard_image: false }).is_ok()) {
                            self.notes_ui.picking = Some((account, nonce));
                        } else {
                            self.notes_ui.file_error = "Không thể mở hộp chọn ảnh. Hãy thử lại.".into();
                        }
                    }
                }
            }
            None => {
                if let Some(note) = selected.filter(|note| note.id.is_none_or(|id| self.note_free(id))) {
                    self.edit_personal_note(ctx, note);
                }
            }
        }
        self.render_note_import(ctx, pal);
        self.render_note_file_chooser(ctx);
    }

    /// Page tree left of a full page: back to the board, new page, pinned pages and every page
    /// with its subpages.
    fn render_note_tree(&mut self, root: &mut egui::Ui, pal: &ThemePalette) {
        let ctx = &root.ctx().clone();
        let current = self.notes_ui.drafts.get(&self.user_uin).and_then(|draft| draft.note.id);
        let notes = &self.notes_ui.notes;
        let mut env = TreeEnv { notes, current, folded: &mut self.notes_ui.tree_folded, action: None };
        egui::Panel::left(Id::unique(("note_tree", &self.user_uin)))
            .exact_size(NOTE_TREE_WIDTH)
            .resizable(false)
            .frame(egui::Frame::new().fill(pal.bg_sidebar).inner_margin(Margin::symmetric(10, 12)))
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Ghi chú").font(role_font_weighted(TextRole::Title, Weight::SemiBold)).color(pal.text_primary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::icon_button(ui, pal, lucide::PLUS, "Trang mới", true).clicked() {
                            env.action = Some(TreeAction::NewPage);
                        }
                    });
                });
                let back = controls::NavItem { mark: controls::NavMark::Icon(lucide::LAYOUT_GRID), text: "Về bảng thẻ", count: None, alert: false };
                if controls::nav_item(ui, pal, &back, false).clicked() {
                    env.action = Some(TreeAction::Back);
                }
                ui.add_space(6.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let ids: std::collections::HashSet<i64> = notes.iter().filter_map(|note| note.id).collect();
                    let quick = controls::NavItem { mark: controls::NavMark::Icon(lucide::PENCIL), text: "Ghi nhanh", count: None, alert: false };
                    if controls::nav_item(ui, pal, &quick, false).on_hover_text("Ghi chú mới (Ctrl+N)").clicked() {
                        env.action = Some(TreeAction::Quick);
                    }
                    let live = |note: &&PersonalNote| note.deleted_at_ms.is_none() && !note.archived;
                    let mut recent: Vec<&PersonalNote> = notes.iter().filter(live).collect();
                    recent.sort_by_key(|note| std::cmp::Reverse(note.updated_at_ms));
                    recent.truncate(TREE_SHORTCUT_ROWS);
                    let mut reminded: Vec<&PersonalNote> = notes.iter().filter(live).filter(|note| note.reminder.is_some()).collect();
                    reminded.sort_by_key(|note| note.reminder.as_ref().map_or(i64::MAX, |reminder| reminder.due_at_ms));
                    reminded.truncate(TREE_SHORTCUT_ROWS);
                    for (title, icon, rows) in [("Gần đây", lucide::HISTORY, recent), ("Có nhắc lịch", lucide::BELL, reminded)] {
                        if rows.is_empty() {
                            continue;
                        }
                        ui.add_space(6.0);
                        controls::section_header(ui, pal, title, None, None);
                        for note in rows {
                            let item = controls::NavItem { mark: page_mark(note, icon), text: &page_name(note), count: None, alert: false };
                            let response = controls::nav_item(ui, pal, &item, note.id == current);
                            let response = match note.reminder.as_ref().filter(|_| icon == lucide::BELL) {
                                Some(reminder) => response.on_hover_text(format!("Nhắc lúc {}", crate::task_editor::format_time(Some(reminder.due_at_ms)))),
                                None => response,
                            };
                            if response.clicked() {
                                env.action = Some(TreeAction::Open(Box::new(note.clone())));
                            }
                        }
                    }
                    ui.add_space(6.0);
                    let pinned: Vec<&PersonalNote> = notes.iter().filter(|note| note.pinned).collect();
                    if !pinned.is_empty() {
                        controls::section_header(ui, pal, "Đã ghim", None, None);
                        for note in pinned {
                            let item = controls::NavItem { mark: controls::NavMark::Icon(lucide::PIN), text: &note_title_or_untitled(note), count: None, alert: false };
                            if controls::nav_item(ui, pal, &item, note.id == current).clicked() {
                                env.action = Some(TreeAction::Open(Box::new(note.clone())));
                            }
                        }
                        ui.add_space(6.0);
                    }
                    let top = ui.scope(|ui| controls::section_header(ui, pal, "Trang của tôi", None, None)).response.rect;
                    if let Some(drag) = egui::DragAndDrop::payload::<PageDrag>(ui.ctx()) {
                        let nested = notes.iter().any(|note| note.id == Some(drag.0) && note.parent_id.is_some());
                        if nested && ui.rect_contains_pointer(top) {
                            ui.painter().rect_stroke(top, CornerRadius::same(6), Stroke::new(1.5_f32, pal.primary), egui::StrokeKind::Middle);
                            if ui.input(|input| input.pointer.any_released()) {
                                env.action = Some(TreeAction::Reparent(drag.0, None));
                                egui::DragAndDrop::clear_payload(ui.ctx());
                            }
                        }
                    }
                    let roots: Vec<&PersonalNote> = notes.iter().filter(|note| note.parent_id.is_none_or(|parent| !ids.contains(&parent))).collect();
                    if roots.is_empty() {
                        ui.label(RichText::new("Chưa có trang nào.").role(TextRole::Caption).color(pal.text_muted));
                    }
                    for root in roots {
                        tree_rows(ui, pal, &mut env, root, 0);
                    }
                });
            });
        match env.action {
            Some(TreeAction::Open(note)) => {
                if note.id.is_none_or(|id| self.note_free(id)) {
                    self.edit_personal_note(ctx, *note);
                }
            }
            Some(TreeAction::NewPage) => {
                if let Ok(note) = PersonalNote::new(&self.user_uin) {
                    self.edit_personal_note(ctx, note);
                }
            }
            Some(TreeAction::Quick) => {
                if let Ok(note) = PersonalNote::new(&self.user_uin) {
                    if self.edit_personal_note(ctx, note) {
                        self.notes_ui.focus_editor = false;
                        self.notes_ui.focus_body = true;
                    }
                }
            }
            Some(TreeAction::NewChild(parent)) => {
                if let Ok(mut note) = PersonalNote::new(&self.user_uin) {
                    note.parent_id = Some(parent);
                    self.edit_personal_note(ctx, note);
                }
            }
            Some(TreeAction::Back) => {
                self.notes_ui.full_page = false;
                controls::pane_float(ctx, "note");
            }
            Some(TreeAction::Reparent(id, parent)) => {
                if let Some(draft) = self.notes_ui.drafts.get_mut(&self.user_uin).filter(|draft| draft.note.id == Some(id)) {
                    draft.note.parent_id = parent;
                } else if let Some(note) = self.notes_ui.notes.iter().find(|note| note.id == Some(id)).cloned() {
                    self.note_card_action(CardAction::Reparent(parent), note);
                }
                if let Some(parent) = parent {
                    self.notes_ui.tree_folded.remove(&parent);
                }
            }
            None => {}
        }
    }

    /// Queue a personal-note write for `account` on the store writer. The outcome comes back
    /// as [`GuiEvent::NoteJobDone`]; a job that never runs comes back as a failure.
    fn queue_note_job(&self, account: String, job: NoteJob) {
        let origin = self.stamp();
        let db = crate::store::db_path_for_account(&account);
        let lost = crate::note_jobs::LostJob::of(&job);
        let tx = self.event_tx.clone();
        let ctx = self.repaint_ctx.clone();
        crate::store_jobs::shared().submit_with_reply(
            db,
            "gui::note_job",
            move |st| Ok(crate::note_jobs::run(job, st, &account, &crate::account_manager::accounts_dir())),
            move |result| {
                let done = result.unwrap_or_else(|error| lost.into_done(error.to_string()));
                if tx.send(GuiEvent::NoteJobDone { origin, done }).is_err() {
                    crate::logger::log_error("gui::note_job", "GUI event channel closed");
                }
                ctx.request_repaint();
            },
        );
    }

    /// [`Self::queue_note_job`] for a write to note `note_id`, one at a time per note.
    /// Returns `false` (and says so) while the previous one is not back.
    fn queue_board_job(&mut self, account: String, note_id: i64, job: NoteJob) -> bool {
        if !self.note_free(note_id) {
            return false;
        }
        self.notes_ui.notes_in_flight.insert(note_id);
        self.queue_note_job(account, job);
        true
    }

    /// Whether no write to note `note_id` is on its way; shows a toast if one is.
    fn note_free(&mut self, note_id: i64) -> bool {
        let free = !self.notes_ui.notes_in_flight.contains(&note_id);
        if !free {
            self.show_toast_kind("Đang lưu thay đổi trước của ghi chú này. Hãy thử lại sau giây lát.", super::toast::ToastKind::Warning);
        }
        free
    }

    /// Apply a [`GuiEvent::NoteJobDone`]: the toasts, reloads and cleanup retries the old
    /// synchronous writes did. File copies left to clean are kept whichever account is open.
    pub(super) fn apply_note_job(&mut self, origin: &crate::account_manager::AccountStamp, done: NoteJobDone) {
        let settled = match &done {
            NoteJobDone::CardSaved { before, .. } => before.id,
            NoteJobDone::Undone { note_id, .. } => Some(*note_id),
            NoteJobDone::DeletedForever { draft, .. } => draft.note.id,
            NoteJobDone::Ordered(_) | NoteJobDone::Cleaned { .. } => None,
        };
        if let Some(id) = settled {
            self.notes_ui.notes_in_flight.remove(&id);
        }
        let current = crate::store_reads::applies(origin, &self.user_uin, self.active_account_epoch);
        match done {
            NoteJobDone::Cleaned { draft } => {
                if draft.cleanup_warning.is_some() {
                    self.notes_ui.cleanup_pending.push(*draft);
                }
            }
            NoteJobDone::DeletedForever { draft, result } => {
                if result.is_ok() && draft.cleanup_warning.is_some() {
                    self.notes_ui.cleanup_pending.push(*draft);
                }
                if !current {
                    return;
                }
                match result {
                    Ok(()) => self.notes_ui.loaded = false,
                    Err(error) => self.show_error_toast(format!("Không thể xóa: {error}"), None),
                }
            }
            _ if !current => {}
            NoteJobDone::CardSaved { before, toast, saved } => match saved {
                Ok(saved) => {
                    self.notes_ui.loaded = false;
                    let undo = super::UndoAction::RevertNote { before, after_revision: saved.revision };
                    match toast {
                        CardSaveToast::Restored => self.show_toast("Đã khôi phục ghi chú."),
                        CardSaveToast::Unarchived => self.show_toast("Đã bỏ lưu trữ ghi chú."),
                        CardSaveToast::Archived => self.show_toast_with_undo("Đã lưu trữ ghi chú.", undo),
                        CardSaveToast::Trashed => self.show_toast_with_undo("Đã chuyển ghi chú vào thùng rác.", undo),
                        CardSaveToast::None => {}
                    }
                }
                Err(error) => self.show_error_toast(format!("Chưa cập nhật được ghi chú: {error}"), None),
            },
            NoteJobDone::Undone { result, .. } => {
                self.notes_ui.loaded = false;
                match result {
                    Ok(()) => self.show_toast("Đã hoàn tác."),
                    Err(error) => self.show_error_toast(format!("Chưa hoàn tác được: {error}"), None),
                }
            }
            NoteJobDone::Ordered(result) => {
                self.notes_ui.loaded = false;
                if let Err(error) = result {
                    self.show_error_toast(format!("Chưa lưu được thứ tự: {error}"), None);
                }
            }
        }
    }

    /// Khôi phục / Bỏ lưu trữ straight from a card; Xóa vĩnh viễn asks first.
    fn note_card_action(&mut self, action: CardAction, note: PersonalNote) {
        if self.notes_ui.drafts.get(&self.user_uin).is_some_and(|draft| draft.note.id == note.id && note.id.is_some()) {
            self.show_toast("Ghi chú này đang mở trong ngăn soạn. Hãy thao tác ở đó.");
            return;
        }
        let account = self.user_uin.clone();
        let mut changed = note.clone();
        let now_ms = chrono::Utc::now().timestamp_millis();
        match action {
            CardAction::Open | CardAction::Move(_) => return,
            CardAction::Delete => {
                self.notes_ui.board_delete = Some(note);
                return;
            }
            CardAction::Restore => changed.deleted_at_ms = None,
            CardAction::Unarchive => changed.archived = false,
            CardAction::Pin => changed.pinned = !note.pinned,
            CardAction::Archive => changed.archived = true,
            CardAction::Trash => changed.deleted_at_ms = Some(now_ms),
            CardAction::Color(color) => changed.color = color,
            CardAction::Reparent(parent) => changed.parent_id = parent,
            CardAction::Check(index) => {
                let mut blocks = note.content_blocks();
                let Some(block) = blocks.get_mut(index) else { return; };
                block.checked = !block.checked;
                changed.set_blocks(blocks);
            }
        }
        let toast = match action {
            CardAction::Restore => CardSaveToast::Restored,
            CardAction::Unarchive => CardSaveToast::Unarchived,
            CardAction::Archive => CardSaveToast::Archived,
            CardAction::Trash => CardSaveToast::Trashed,
            _ => CardSaveToast::None,
        };
        let Some(note_id) = note.id else { return; };
        if !self.note_free(note_id) {
            return;
        }
        self.invalidate_note_reminder_reads();
        self.queue_board_job(account, note_id, NoteJob::CardSave { before: Box::new(note), changed: Box::new(changed), toast, now_ms });
    }

    /// "Hoàn tác" of a card action: put the note back exactly as it was, reminder included,
    /// unless it changed again since.
    pub(super) fn undo_note_change(&mut self, before: PersonalNote, after_revision: i64) {
        let account = before.account_id.clone();
        let Some(id) = before.id else { return; };
        if account != self.user_uin || self.account_switch_in_flight {
            self.show_toast_kind("Không thể hoàn tác sau khi đổi tài khoản.", super::toast::ToastKind::Warning);
            return;
        }
        if self.notes_ui.drafts.get(&account).is_some_and(|draft| draft.note.id == Some(id)) {
            self.show_toast("Ghi chú này đang mở trong ngăn soạn. Hãy thao tác ở đó.");
            return;
        }
        if !self.note_free(id) {
            return;
        }
        self.invalidate_note_reminder_reads();
        let now_ms = chrono::Utc::now().timestamp_millis();
        self.queue_board_job(account, id, NoteJob::Undo { before: Box::new(before), after_revision, now_ms });
    }

    /// "+ Thêm nhãn" in the editor: reuse a label of that name (any case) or create it in the
    /// shared catalog, then attach it to the open note.
    fn attach_new_label(&mut self, account: &str, name: &str, now_ms: u64) {
        let key = name.trim().to_lowercase();
        let existing = |catalog: &[crate::labels::Label]| catalog.iter().find(|label| label.name.trim().to_lowercase() == key).map(|label| label.id);
        let mut id = existing(&self.acct.profile.shared_labels.catalog);
        if id.is_none() {
            let color = crate::labels::DEFAULT_LABELS[self.acct.profile.shared_labels.catalog.len() % crate::labels::DEFAULT_LABELS.len()].1;
            let name = name.trim().to_owned();
            if self.change_labels(move |labels| labels.create(&name, color).map(|_| ())) {
                id = existing(&self.acct.profile.shared_labels.catalog);
            }
        }
        if let (Some(id), Some(draft)) = (id, self.notes_ui.drafts.get_mut(account)) {
            if !draft.note.label_ids.contains(&id) {
                draft.note.label_ids.push(id);
                draft.changed(now_ms);
            }
        }
    }

    /// Board group (pinned or not) of a note in the loaded list, top first.
    fn note_group_ids(&self, pinned: bool) -> Vec<i64> {
        self.notes_ui.notes.iter().filter(|note| note.pinned == pinned).filter_map(|note| note.id).collect()
    }

    /// Store a new order for one group and show it right away.
    /// The board shows the new order at once; a failed save reloads the stored one.
    fn store_note_order(&mut self, pinned: bool, order: Vec<i64>) -> bool {
        let account = self.user_uin.clone();
        self.queue_note_job(account, NoteJob::Order { ids_top_first: order.clone() });
        let (mut group, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.notes_ui.notes).into_iter().partition(|note| note.pinned == pinned);
        group.sort_by_key(|note| order.iter().position(|id| Some(*id) == note.id).unwrap_or(usize::MAX));
        self.notes_ui.notes = if pinned { group.into_iter().chain(rest).collect() } else { rest.into_iter().chain(group).collect() };
        true
    }

    /// Drop `dragged` on `target`: it takes the target's place in their shared group.
    fn move_note_to(&mut self, dragged: i64, target: i64) {
        let Some(pinned) = dragging_pinned(&self.notes_ui.notes, Some(dragged)) else { return; };
        if dragging_pinned(&self.notes_ui.notes, Some(target)) != Some(pinned) {
            return;
        }
        let ids = self.note_group_ids(pinned);
        let (Some(from), Some(to)) = (ids.iter().position(|id| *id == dragged), ids.iter().position(|id| *id == target)) else { return; };
        self.store_note_order(pinned, crate::note_filter::moved(&ids, from, to));
    }

    /// Alt+arrow on a focused card.
    fn move_note_by_key(&mut self, note: PersonalNote, step: KeyStep, columns: usize) {
        let Some(id) = note.id else { return; };
        let ids = self.note_group_ids(note.pinned);
        let Some(from) = ids.iter().position(|current| *current == id) else { return; };
        let Some(to) = crate::note_filter::keyboard_target(from, ids.len(), columns, step) else { return; };
        if self.store_note_order(note.pinned, crate::note_filter::moved(&ids, from, to)) {
            self.show_toast(format!("Đã chuyển ghi chú tới vị trí {}.", to + 1));
        }
    }

    /// "Xóa vĩnh viễn ghi chú này?" for a card in the trash.
    fn render_board_delete(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(note) = self.notes_ui.board_delete.clone() else { return; };
        let title = note.title.trim();
        let name = if title.is_empty() { "Ghi chú này".to_owned() } else { format!("“{}”", super::note_board::preview(title, 60)) };
        let files = note.attachments.len();
        let body = if files > 0 {
            format!("{name} và {files} tệp đính kèm sẽ bị xóa khỏi máy. Không thể khôi phục.")
        } else {
            format!("{name} sẽ bị xóa khỏi máy. Không thể khôi phục.")
        };
        let spec = controls::Confirm { title: "Xóa vĩnh viễn ghi chú này?", body: &body, confirm: "Xóa vĩnh viễn", cancel: "Hủy", danger: true, enabled: true, alternate: None };
        match controls::confirm_dialog(ctx, pal, Id::unique(("note_board_delete", note.id)), &spec) {
            Some(true) => {
                self.notes_ui.board_delete = None;
                self.invalidate_note_reminder_reads();
                let account = self.user_uin.clone();
                match note.id {
                    Some(id) => {
                        self.queue_board_job(account, id, NoteJob::DeleteForever { note: Box::new(note) });
                    }
                    None => self.show_error_toast("Không thể xóa: Ghi chú chưa được lưu".to_string(), None),
                }
            }
            Some(false) => self.notes_ui.board_delete = None,
            None => {}
        }
    }

    /// "Tạo công việc từ ghi chú": store the note, then open a new task with its title, text,
    /// checklist, labels and source in the task pane.
    fn note_to_task(&mut self, account: &str) {
        let Some(note) = self.notes_ui.drafts.get(account).map(|draft| draft.note.clone()) else { return; };
        if !self.flush_personal_note() {
            return;
        }
        let task = (|| -> anyhow::Result<crate::personal_tasks::PersonalTask> {
            let mut task = crate::personal_tasks::PersonalTask::new(account, crate::personal_tasks::TaskKind::Work)?;
            task.content.title = if note.title.trim().is_empty() { super::note_board::preview(note.body.trim(), 100) } else { note.title.trim().to_owned() };
            task.content.description = note.body.clone();
            task.content.checklist = note.checklist.clone();
            task.content.source = note.source.clone();
            task.label_ids = note.label_ids.clone();
            Ok(task)
        })();
        match task {
            Ok(task) => {
                if let Some(draft) = self.notes_ui.drafts.remove(account) {
                    if draft.cleanup_warning.is_some() {
                        self.notes_ui.cleanup_pending.push(draft);
                    }
                }
                self.install_task_editor(crate::task_editor::TaskEditor::new_import(task));
                self.show_toast("Đã mở công việc mới từ ghi chú. Bấm Tạo công việc để lưu; tệp đính kèm không được chép sang.");
            }
            Err(error) => self.show_toast(error.to_string()),
        }
    }

    fn handle_note_file_input(&mut self, ctx: &egui::Context) {
        if self.notes_ui.picking.is_some()
            || !self.is_logged_in
            || !self
                .notes_ui
                .drafts
                .get(&self.user_uin)
                .is_some_and(|draft| draft.note.deleted_at_ms.is_none())
        {
            return;
        }
        let mut paths: Vec<_> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        let paste = paths.is_empty() && is_clipboard_paste_triggered(ctx);
        if paste {
            paths = attachments::read_clipboard_file_list();
        }
        let clipboard_image = (paste && paths.is_empty() && clipboard_has_image()) || (paste && paths.is_empty() && unprobed_clipboard_image(ctx));
        if paths.is_empty() && !clipboard_image {
            return;
        }
        let nonce = self.notes_ui.editor_nonce;
        if WORKER_TX.get().is_some_and(|tx| {
            tx.send(WorkerCmd::PickNoteAttachments { task: false,
                account: self.user_uin.clone(),
                nonce,
                mode: attachments::PickMode::Files,
                paths: Some(paths),
                clipboard_image,
            })
            .is_ok()
        }) {
            self.notes_ui.picking = Some((self.user_uin.clone(), nonce));
            self.notes_ui.image_blocks_for = Some(nonce);
            self.notes_ui.file_error.clear();
            if paste {
                ctx.input_mut(|i| {
                    i.events
                        .retain(|event| !matches!(event, egui::Event::Paste(_)))
                });
            } else {
                ctx.input_mut(|i| i.raw.dropped_files.clear());
            }
        } else {
            self.notes_ui.file_error = "Chưa thêm được tệp vào ghi chú. Hãy thử lại.".into();
        }
    }

    pub(super) fn task_history_open(&self) -> bool {
        self.notes_ui.file_chooser.as_ref().is_some_and(|chooser| chooser.task)
    }

    pub(super) fn open_task_history(&mut self, nonce: u64, opener: Id) {
        let mut chooser = NoteFileChooserUi {
            task: true, threads: Vec::new(), history: None, loading: false, retry: None,
            account: self.user_uin.clone(), nonce, thread: None, thread_query: String::new(),
            file_query: String::new(), page: 0, error: String::new(), focus: true, opener, selected: None,
        };
        self.start_note_history(&mut chooser, self.note_history_catalog());
        self.notes_ui.file_chooser = Some(chooser);
    }

    pub(super) fn close_task_history(&mut self) {
        if self.task_history_open() {
            self.notes_ui.history_work.cancel();
            self.notes_ui.file_chooser = None;
        }
    }

    fn start_note_history(&mut self, chooser: &mut NoteFileChooserUi, job: crate::note_history::HistoryJob) {
        let request = self.notes_ui.history_work.begin(&chooser.account, chooser.nonce);
        chooser.retry = Some(job.clone());
        chooser.loading = true;
        chooser.error.clear();
        if !WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::NoteHistory { request, job }).is_ok()) {
            chooser.loading = false;
            chooser.error = "Chưa gửi được yêu cầu. Hãy thử lại.".into();
        }
    }

    pub(super) fn accept_note_history(&mut self, ctx: &egui::Context,
        request: crate::note_history::HistoryRequest,
        result: Result<crate::note_history::HistoryReply, String>) {
        let Some(chooser) = self.notes_ui.file_chooser.as_ref() else { return; };
        let current = if chooser.task { self.task_image_current(&request.account, request.nonce) }
            else { self.is_logged_in && !self.lock.locked && !self.account_switch_in_flight && self.notes_ui.editor_open && request.nonce == self.notes_ui.editor_nonce };
        if !current || !self.notes_ui.history_work.accepts(&request, &self.user_uin, chooser.nonce) { return; }
        if chooser.account != request.account || chooser.nonce != request.nonce { return; }
        let Some(mut chooser) = self.notes_ui.file_chooser.take() else { return; };
        self.notes_ui.history_work.cancel();
        chooser.loading = false;
        match result {
            Ok(crate::note_history::HistoryReply::Catalog(threads)) => {
                chooser.threads = threads;
                chooser.retry = None;
                chooser.error.clear();
            }
            Ok(crate::note_history::HistoryReply::Files(page)) => {
                chooser.history = Some(page);
                chooser.retry = None;
                chooser.error.clear();
            }
            Ok(crate::note_history::HistoryReply::Selected(selection)) => {
                let applied = selection.validate_live(&self.user_uin, chooser.nonce, &self.acct.thread_data.threads)
                    .and_then(|import| {
                        if chooser.task {
                            let editor = self.tasks_ui.editor.as_mut().ok_or_else(|| anyhow::anyhow!("Không còn bản nháp công việc."))?;
                            editor.add_attachment(NoteAttachment::Conversation { source: import.source })?;
                            return Ok(());
                        }
                        let draft = self.notes_ui.drafts.get_mut(&self.user_uin)
                            .ok_or_else(|| anyhow::anyhow!("Không còn bản nháp. Hãy mở lại ghi chú."))?;
                        let before = draft.note.clone();
                        import.apply(&mut draft.note)?;
                        if draft.note != before {
                            draft.changed(ui_now_ms(ctx));
                            ctx.request_repaint_after(Duration::from_millis(crate::note_draft::AUTOSAVE_DELAY_MS));
                        }
                        Ok(())
                    });
                match applied {
                    Ok(()) => { ctx.memory_mut(|m| m.request_focus(chooser.opener)); return; }
                    Err(error) => chooser.error = error.to_string(),
                }
            }
            Err(error) => chooser.error = error,
        }
        self.notes_ui.file_chooser = Some(chooser);
    }

    fn note_history_catalog(&self) -> crate::note_history::HistoryJob {
        crate::note_history::HistoryJob::Catalog {
            loaded: self.acct.thread_data.threads.iter().map(|thread| (thread.id.clone(), thread.name.clone())).collect(),
        }
    }

    pub(super) fn render_note_file_chooser(&mut self, ctx: &egui::Context) {
        let Some(mut chooser) = self.notes_ui.file_chooser.take() else { return; };
        let current = if chooser.task { self.task_image_current(&chooser.account, chooser.nonce) }
            else { self.is_logged_in && !self.lock.locked && !self.account_switch_in_flight && chooser.account == self.user_uin && chooser.nonce == self.notes_ui.editor_nonce && self.notes_ui.editor_open };
        if !current {
            self.notes_ui.history_work.cancel();
            return;
        }
        let pal = self.cached_palette;
        let pal = &pal;
        let mut close = false;
        let mut job = None;
        let mut cancel_request = false;
        let screen = ctx.content_rect();
        egui::Area::new(Id::unique(("note_conversation_files_scrim", chooser.task)))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(rect, CornerRadius::ZERO, pal.scrim);
                if response.clicked() { close = true; }
            });
        let width = 720.0_f32.min((screen.width() - 32.0).max(320.0));
        let height = 480.0_f32.min((screen.height() - 64.0).max(240.0));
        egui::Window::new("Chọn tệp hội thoại")
            .id(Id::unique(("note_conversation_files", chooser.task, &chooser.account, chooser.nonce)))
            .title_bar(false).collapsible(false).resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(width, height))
            .frame(egui::Frame::new().fill(pal.bg_elevated).stroke(Stroke::new(1.0_f32, pal.border)).corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(16)).shadow(ctx.global_style().visuals.popup_shadow).stroke_inside())
            .show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Chọn tệp hội thoại").font(role_font_weighted(TextRole::Title, Weight::SemiBold)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::icon_button(ui, pal, lucide::X, "Đóng (Esc)", true).clicked() { close = true; }
                        if controls::icon_button(ui, pal, lucide::REFRESH, "Tải lại danh sách", !chooser.loading).clicked() {
                            chooser.history = None;
                            chooser.selected = None;
                            job = if let Some(thread) = &chooser.thread {
                                crate::note_history::LocalFileSearch::new(&chooser.account, chooser.nonce, thread, &chooser.file_query)
                                    .ok().map(|search| crate::note_history::HistoryJob::Files { search, cursor: None })
                            } else { Some(self.note_history_catalog()) };
                        }
                    });
                });
                if !chooser.error.is_empty() {
                    let retry = !chooser.loading && chooser.retry.is_some();
                    if controls::notice(ui, pal, controls::Tone::Danger, &chooser.error, retry.then_some("Thử lại")) { job = chooser.retry.clone(); }
                }
                let footer = 44.0;
                let body = (ui.available_height() - footer).max(120.0);
                let left = (ui.available_width() * 0.36).max(180.0);
                ui.allocate_ui(Vec2::new(ui.available_width(), body), |ui| {
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui(Vec2::new(left, body), |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(left);
                                let search = controls::search_field(ui, pal, &mut chooser.thread_query, "Tìm hội thoại", "Tìm hội thoại chứa tệp", left);
                                if search.changed() { chooser.page = 0; }
                                if chooser.focus && chooser.thread.is_none() { search.request_focus(); chooser.focus = false; }
                                let query = crate::vn_search::NameQuery::new(&chooser.thread_query);
                                let matches: Vec<_> = chooser.threads.iter().filter(|(_, name)| query.matches(name)).collect();
                                if matches.is_empty() && !chooser.loading {
                                    ui.label(RichText::new("Chưa có hội thoại phù hợp. Hãy đồng bộ hoặc đổi từ tìm kiếm.").role(TextRole::Label).color(pal.text_muted));
                                }
                                let range = note_file_chooser_page(ui, pal, &mut chooser.page, matches.len());
                                egui::ScrollArea::vertical().id_salt("note_conversation_results").auto_shrink([false, false]).show(ui, |ui| {
                                    for (id, name) in &matches[range] {
                                        ui.push_id(id, |ui| {
                                            let active = chooser.thread.as_deref() == Some(id.as_str());
                                            if chooser_row(ui, pal, Some(name), name, None, active, !chooser.loading).clicked() && !active {
                                                cancel_request = true;
                                                chooser.thread = Some(id.clone());
                                                chooser.history = None;
                                                chooser.selected = None;
                                                chooser.file_query.clear();
                                                chooser.focus = true;
                                                chooser.error.clear();
                                                if let Ok(search) = crate::note_history::LocalFileSearch::new(&chooser.account, chooser.nonce, id, "") {
                                                    job = Some(crate::note_history::HistoryJob::Files { search, cursor: None });
                                                }
                                            }
                                        });
                                    }
                                });
                            });
                        });
                        ui.add(egui::Separator::default().vertical());
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width());
                            let Some(thread) = chooser.thread.clone() else {
                                controls::empty_state(ui, pal, lucide::FOLDER_OPEN, "Chọn một hội thoại", "Tệp trong hội thoại đó sẽ hiện ở đây.");
                                return;
                            };
                            let width = ui.available_width();
                            let search = controls::search_field(ui, pal, &mut chooser.file_query, "Tìm tên tệp", "Tìm tên tệp hội thoại", width);
                            if chooser.focus { search.request_focus(); chooser.focus = false; }
                            if search.changed() {
                                cancel_request = true;
                                chooser.history = None;
                                chooser.selected = None;
                                chooser.error.clear();
                            }
                            let submitted = search.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                            if submitted || (chooser.history.is_none() && !chooser.loading && search.changed()) {
                                if let Ok(search) = crate::note_history::LocalFileSearch::new(&chooser.account, chooser.nonce, &thread, &chooser.file_query) {
                                    job = Some(crate::note_history::HistoryJob::Files { search, cursor: None });
                                }
                            }
                            if chooser.loading {
                                ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang đọc lịch sử tệp…").role(TextRole::Label).color(pal.text_secondary)); });
                            }
                            let Some(page) = chooser.history.clone() else { return; };
                            egui::ScrollArea::vertical().id_salt("note_conversation_file_results").auto_shrink([false, false]).show(ui, |ui| {
                                if page.files.is_empty() {
                                    ui.label(RichText::new(if page.next.is_some() { "Chưa gặp tệp phù hợp ở phần lịch sử này." }
                                        else { "Không còn tệp phù hợp. Hãy đổi tên tìm kiếm hoặc đồng bộ lịch sử." }).role(TextRole::Label).color(pal.text_muted));
                                }
                                for (index, file) in page.files.iter().enumerate() {
                                    ui.push_id((&file.source.thread_id, &file.source.message_id, index), |ui| {
                                        let time = chrono::DateTime::from_timestamp_millis(file.timestamp)
                                            .map(|time| time.with_timezone(&chrono::Local).format("%d/%m %H:%M").to_string())
                                            .unwrap_or_else(|| "Không rõ thời gian".into());
                                        let detail = format!("{} · {}", file.sender, time);
                                        let kind = controls::file_kind(&file.source.display_name, false);
                                        let active = chooser.selected == Some(index);
                                        let row = chooser_row(ui, pal, None, &file.source.display_name, Some((&kind, &detail)), active, !chooser.loading);
                                        if row.clicked() { chooser.selected = Some(index); }
                                        if row.double_clicked() { job = Some(crate::note_history::HistoryJob::Select { page: page.clone(), index }); }
                                    });
                                }
                                if let Some(cursor) = &page.next {
                                    if controls::text_button(ui, pal, None, "Tìm tiếp phần cũ hơn", !chooser.loading).clicked() {
                                        if let Ok(search) = crate::note_history::LocalFileSearch::new(&chooser.account, chooser.nonce, &thread, &chooser.file_query) {
                                            chooser.selected = None;
                                            job = Some(crate::note_history::HistoryJob::Files { search, cursor: Some(cursor.clone()) });
                                        }
                                    }
                                }
                            });
                        });
                    });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    let picked = chooser.selected.is_some() && chooser.history.is_some();
                    let note = if picked { "Đã chọn 1 tệp".to_owned() } else { "Tìm trong lịch sử lưu trên máy, không tải từ máy chủ. Thiếu tệp thì đồng bộ rồi tải lại.".to_owned() };
                    ui.add(egui::Label::new(RichText::new(note).role(TextRole::Caption).color(pal.text_muted)).truncate());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::primary_button(ui, pal, "Đính kèm", picked && !chooser.loading).clicked() {
                            if let (Some(page), Some(index)) = (chooser.history.clone(), chooser.selected) {
                                job = Some(crate::note_history::HistoryJob::Select { page, index });
                            }
                        }
                        if controls::secondary_button(ui, pal, "Hủy", true).clicked() { close = true; }
                    });
                });
            });
        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if close || escape {
            self.notes_ui.history_work.cancel();
            ctx.memory_mut(|m| m.request_focus(chooser.opener));
            return;
        }
        if cancel_request {
            self.notes_ui.history_work.cancel();
            chooser.loading = false;
            chooser.retry = None;
        }
        if let Some(job) = job { self.start_note_history(&mut chooser, job); }
        self.notes_ui.file_chooser = Some(chooser);
    }

    fn render_note_editor(&mut self, root: &mut egui::Ui, pal: &ThemePalette) {
        let ctx = &root.ctx().clone();
        if !self.notes_ui.editor_open || self.account_switch_in_flight || self.notes_ui.message_import.is_some() || self.notes_ui.file_chooser.is_some() {
            return;
        }
        if let Some((key, focus)) = self.notes_ui.image_view.clone() {
            if self
                .acct.dialogs.image_viewer
                .as_ref()
                .is_some_and(|viewer| viewer.tex_key == key)
            {
                let step = ctx.input(|input| if input.key_pressed(Key::ArrowLeft) { -1 } else if input.key_pressed(Key::ArrowRight) { 1 } else { 0 });
                if step != 0 && self.notes_ui.image_loading.is_none() {
                    self.step_note_image(step);
                }
                return;
            }
            self.clear_note_image();
            ctx.memory_mut(|m| m.request_focus(focus));
            ctx.request_repaint();
            return;
        }
        self.handle_note_file_input(ctx);
        let account = self.user_uin.clone();
        if let Some(name) = self.notes_ui.pending_label.take() {
            self.attach_new_label(&account, &name, ui_now_ms(ctx));
        }
        let Some(mut draft) = self.notes_ui.drafts.remove(&account) else {
            return;
        };
        if !self.notes_ui.previews_requested && !self.notes_ui.previews_loading {
            let paths: Vec<_> = draft
                .note
                .attachments
                .iter()
                .filter_map(|attachment| match attachment {
                    NoteAttachment::LocalCopy {
                        relative_path,
                        is_image: true,
                        ..
                    } if !self.notes_ui.previews.contains_key(relative_path) => {
                        Some(relative_path.clone())
                    }
                    _ => None,
                })
                .take(crate::note_image::MAX_PREVIEWS.saturating_sub(self.notes_ui.previews.len()))
                .collect();
            self.notes_ui.previews_requested = true;
            self.notes_ui.previews_loading = !paths.is_empty();
            if !paths.is_empty()
                && !WORKER_TX.get().is_some_and(|tx| {
                    tx.send(WorkerCmd::LoadNotePreviews {
                        task: false,
                        permit: self.notes_ui.image_work.permit(),
                        account: account.clone(),
                        nonce: self.notes_ui.editor_nonce,
                        paths,
                    })
                    .is_ok()
                })
            {
                self.notes_ui.previews_loading = false;
                self.notes_ui.preview_error = "Chưa tải được ảnh xem trước. Hãy thử tải lại.".into();
            }
        }
        let before = draft.note.clone();
        let menu_was_open = std::mem::take(&mut self.notes_ui.menu_open);
        let mut menu_open = false;
        let mut close = false;
        let mut retry = false;
        let mut delete = false;
        let mut discard = false;
        let mut source_to_open = None;
        let mut choose_conversation_file = None;
        let mut make_task = false;
        let mut pin_desktop = false;
        let title_id = Id::unique(("note_title", &account, self.notes_ui.editor_nonce));
        let nonce = self.notes_ui.editor_nonce;
        let tint = note_paper(pal, draft.note.color).map(|(paper, _)| with_alpha(paper, 235));
        let window_title = if draft.note.title.trim().is_empty() { "Ghi chú không tiêu đề".to_owned() } else { draft.note.title.trim().to_owned() };
        let full_page = self.notes_ui.full_page;
        let page_action = if full_page {
            Some((lucide::MINIMIZE_2, "Mở thành cửa sổ nổi"))
        } else if self.page == Page::Notes {
            Some((lucide::FILE_TEXT, "Toàn trang · cây trang và mục lục"))
        } else {
            None
        };
        let spec = controls::PaneSpec { kind: "note", icon: lucide::STICKY_NOTE, title: &window_title, width: 600.0, max_content: 760.0, tint, default_pinned: false, action: page_action };
        let family = NoteFamily::of(&self.notes_ui.notes, draft.note.id, draft.note.parent_id);
        let mut open_note: Option<PersonalNote> = None;
        let mut new_child = false;
        let toc: Vec<(usize, u8, String)> = if full_page && ctx.content_rect().width() >= TOC_MIN_SCREEN {
            draft.note.content_blocks().iter().enumerate().filter_map(|(index, block)| {
                let level = match block.kind {
                    crate::note_blocks::BlockKind::Heading1 => 1,
                    crate::note_blocks::BlockKind::Heading2 => 2,
                    crate::note_blocks::BlockKind::Heading3 => 3,
                    _ => return None,
                };
                (!block.text.trim().is_empty()).then(|| (index, level, crate::note_blocks::plain(block.text.trim())))
            }).collect()
        } else {
            Vec::new()
        };
        let pane = controls::detail_pane(root, pal, Id::unique(("note_editor", &account, nonce)), &spec, |ui| {
            let trashed = draft.note.deleted_at_ms.is_some();
            let live = !trashed;
            ui.horizontal(|ui| {
                let saved_at = chrono::DateTime::from_timestamp_millis(draft.note.updated_at_ms)
                    .map(|time| time.with_timezone(&chrono::Local).format("%H:%M").to_string())
                    .unwrap_or_default();
                let (status, color) = if draft.error.is_some() {
                    ("Chưa lưu được".to_owned(), pal.danger_text)
                } else if draft.dirty {
                    ("Đang chờ tự lưu…".to_owned(), pal.text_muted)
                } else if draft.note.id.is_none() {
                    ("Bản nháp mới · tự lưu khi bạn gõ".to_owned(), pal.text_muted)
                } else {
                    (format!("Đã lưu lúc {saved_at} · tự lưu khi bạn gõ"), pal.text_muted)
                };
                ui.label(RichText::new(status).role(TextRole::Caption).color(color));
                if draft.error.is_some() && controls::text_button(ui, pal, None, "Thử lưu lại", true).clicked() {
                    retry = true;
                }
            });
            if trashed {
                controls::notice(ui, pal, controls::Tone::Info, "Ghi chú đang ở thùng rác. Khôi phục để sửa tiếp.", None);
            }
            if self.notes_ui.picking.as_ref().is_some_and(|(owner, picked)| owner == &account && *picked == nonce) {
                ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang chọn hoặc sao chép tệp…").role(TextRole::Label).color(pal.text_secondary)); });
            }
            if self.notes_ui.previews_loading {
                ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang tải ảnh xem trước…").role(TextRole::Label).color(pal.text_secondary)); });
            }
            if self.notes_ui.image_loading.is_some() {
                ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang mở ảnh…").role(TextRole::Label).color(pal.text_secondary)); });
            }
            if !self.notes_ui.file_error.is_empty() {
                controls::notice(ui, pal, controls::Tone::Danger, &self.notes_ui.file_error, None);
            }
            if !self.notes_ui.preview_error.is_empty() {
                controls::notice(ui, pal, controls::Tone::Danger, &self.notes_ui.preview_error, None);
            }
            if let Some(warning) = draft.cleanup_warning.clone() {
                if controls::notice(ui, pal, controls::Tone::Warning, &warning, Some("Thử dọn tệp lại")) {
                    match crate::store::MessageStore::open(&crate::store::db_path_for_account(&account)).and_then(|store| {
                        let notes = PersonalNotes::new(&store.conn, &account)?;
                        draft.cleanup_files(&notes, &crate::account_manager::accounts_dir());
                        Ok(())
                    }) {
                        Ok(()) => {},
                        Err(_) => self.notes_ui.file_error = "Chưa mở được dữ liệu để dọn tệp. Hãy thử lại.".into(),
                    }
                }
            }
            if let Some(error) = &draft.error {
                controls::notice(ui, pal, controls::Tone::Danger, error, None);
            }
            let footer = 56.0;
            let body_height = (ui.available_height() - footer).max(48.0);
            egui::ScrollArea::vertical()
                .id_salt(("note_editor_scroll", &account))
                .max_height(body_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if !family.ancestors.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for ancestor in family.ancestors.iter().rev() {
                                let name = note_title_or_untitled(ancestor);
                                if controls::text_button(ui, pal, None, &super::note_board::preview(&name, 32), true).on_hover_text("Mở trang cha").clicked() {
                                    open_note = Some(ancestor.clone());
                                }
                                ui.label(RichText::new("›").role(TextRole::Label).color(pal.text_muted));
                            }
                        });
                    }
                    ui.add_enabled_ui(live, |ui| {
                        page_icon_picker(ui, pal, &mut draft.note.title);
                        // Right-to-left rows: a guessed width reserve would widen the window each frame.
                        let row = Vec2::new(ui.available_width(), 30.0);
                        ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let pinned = draft.note.pinned;
                            let (icon, tip) = if pinned { (lucide::PIN_OFF, "Bỏ ghim") } else { (lucide::PIN, "Ghim lên đầu") };
                            if controls::icon_toggle(ui, pal, icon, tip, pinned, true).clicked() {
                                draft.note.pinned = !pinned;
                            }
                            let response = ui
                                .add(
                                    egui::TextEdit::singleline(&mut draft.note.title)
                                        .id(title_id)
                                        .frame(PLAIN_TEXT_FRAME)
                                        .font(role_font_weighted(TextRole::Title, Weight::SemiBold))
                                        .hint_text("Tiêu đề")
                                        .desired_width(ui.available_width()),
                                )
                                .named("Tiêu đề ghi chú");
                            if self.notes_ui.focus_editor {
                                response.request_focus();
                                self.notes_ui.focus_editor = false;
                            }
                        });
                        let original = draft.note.content_blocks();
                        let mut blocks = original.clone();
                        if !draft.note.checklist.is_empty() {
                            let done = draft.note.checklist.iter().filter(|item| item.checked).count();
                            let total = draft.note.checklist.len();
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("Việc cần làm {done}/{total}")).role(TextRole::Caption).color(pal.text_muted));
                                controls::progress_bar(ui, pal, done, total);
                            });
                        }
                        if self.notes_ui.focus_body {
                            self.notes_ui.blocks_ui.focus_end(0);
                            self.notes_ui.focus_body = false;
                        }
                        if let Some(at) = self.notes_ui.focus_block.take().filter(|at| *at < blocks.len()) {
                            self.notes_ui.blocks_ui.focus_end(at);
                            self.notes_ui.blocks_ui.scroll_to = Some(at);
                        }
                        if let Some(item) = self.notes_ui.focus_check.take() {
                            let todo = blocks.iter().enumerate().filter(|(_, block)| block.kind == crate::note_blocks::BlockKind::Todo).nth(item).map(|(at, _)| at);
                            if let Some(at) = todo {
                                self.notes_ui.blocks_ui.focus_end(at);
                            }
                        }
                        self.notes_ui.blocks_ui.images.clone_from(&self.notes_ui.previews);
                        self.notes_ui.blocks_ui.files = draft.note.attachments.iter().filter_map(|attachment| match attachment {
                            NoteAttachment::LocalCopy { relative_path, is_image: true, .. } => Some(relative_path.clone()),
                            _ => None,
                        }).collect();
                        ui.scope(|ui| {
                            ui.set_max_width(ui.available_width());
                            super::note_block_editor::block_editor(ui, pal, &mut blocks, &mut self.notes_ui.blocks_ui, Id::unique(("note_blocks", nonce)));
                        });
                        let untouched = original.is_empty() && blocks.len() == 1 && blocks[0] == crate::note_blocks::NoteBlock::default();
                        if blocks != original && !untouched {
                            draft.note.set_blocks(blocks);
                        }
                        if !family.children.is_empty() || draft.note.id.is_some() {
                            controls::section_header(ui, pal, "Trang con", (!family.children.is_empty()).then_some(family.children.len()), None);
                            for child in &family.children {
                                let item = controls::NavItem { mark: controls::NavMark::Icon(lucide::FILE_TEXT), text: &note_title_or_untitled(child), count: None, alert: false };
                                if controls::nav_item(ui, pal, &item, false).on_hover_text("Mở trang con").clicked() {
                                    open_note = Some(child.clone());
                                }
                            }
                            if controls::text_button(ui, pal, Some(lucide::PLUS), "Thêm trang con", draft.note.id.is_some()).clicked() {
                                new_child = true;
                            }
                        }
                        let attached: Vec<_> = self.acct.profile.shared_labels.catalog.iter().filter(|label| draft.note.label_ids.contains(&label.id)).collect();
                        if !attached.is_empty() || draft.note.reminder.is_some() {
                            let mut remove_label = None;
                            let mut clear_reminder = false;
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                if let Some(reminder) = &draft.note.reminder {
                                    let text = format!("{} · {}", note_reminder_time(reminder.due_at_ms), note_repeat_name(reminder.repeat));
                                    if controls::removable_chip(ui, pal, &text, None).on_hover_text_named("Hủy lịch nhắc").clicked() {
                                        clear_reminder = true;
                                    }
                                }
                                for label in &attached {
                                    if controls::removable_chip(ui, pal, &label.name, Some(rgb(label.color)))
                                        .on_hover_text_named(format!("Gỡ nhãn {}", label.name)).clicked() {
                                        remove_label = Some(label.id);
                                    }
                                }
                            });
                            if let Some(id) = remove_label { draft.note.label_ids.retain(|label| *label != id); }
                            if clear_reminder { draft.note.reminder = None; }
                        }
                        if !draft.note.attachments.is_empty() {
                            controls::section_header(ui, pal, "Tệp đính kèm", Some(draft.note.attachments.len()), None);
                            if draft.note.attachments.iter().filter(|a| matches!(a, NoteAttachment::LocalCopy { is_image: true, .. })).count() > crate::note_image::MAX_PREVIEWS {
                                ui.label(RichText::new("Chỉ hiện tối đa 24 ảnh xem trước. Bấm từng ảnh để xem lớn.").role(TextRole::Caption).color(pal.text_muted));
                            }
                            let missing_preview = self.notes_ui.previews.len() < crate::note_image::MAX_PREVIEWS
                                && draft.note.attachments.iter().any(|attachment| matches!(attachment,
                                    NoteAttachment::LocalCopy { relative_path, is_image: true, .. }
                                        if !self.notes_ui.previews.contains_key(relative_path)));
                            if missing_preview && !self.notes_ui.preview_error.is_empty() && controls::text_button(ui, pal, Some(lucide::REFRESH), "Tải lại ảnh xem trước", !self.notes_ui.previews_loading).clicked() {
                                self.notes_ui.previews_requested = false;
                            }
                        }
                        let mut remove_attachment = None;
                        let mut open_file = None;
                        let mut view_image = self.notes_ui.blocks_ui.open_image.take().map(|relative| {
                            let opener = Id::unique(("note_image_block", nonce, &relative));
                            (relative, opener)
                        });
                        let mut add_file = false;
                        let count = draft.note.attachments.len();
                        if count > 0 {
                            let previews = &self.notes_ui.previews;
                            let files = &draft.note.attachments;
                            let can_add = self.notes_ui.picking.is_none();
                            controls::tile_grid(ui, count + 1, |ui, index, width| {
                                let Some(file) = files.get(index) else {
                                    add_file = controls::add_file_tile(ui, pal, width, "Thêm hoặc kéo thả tệp", can_add)
                                        .on_hover_text("Chọn tệp, kéo tệp vào ngăn này hoặc dán ảnh bằng Ctrl+V.")
                                        .clicked();
                                    return;
                                };
                                ui.push_id(("note_attachment", index), |ui| {
                                    let response = match file {
                                        NoteAttachment::Conversation { source } => {
                                            let kind = controls::file_kind(&source.display_name, false);
                                            let tile = controls::FileTile { kind: &kind, name: &source.display_name, detail: "Tệp trong hội thoại · Mở", texture: None };
                                            let response = controls::file_tile(ui, pal, width, &tile, true);
                                            if response.open { source_to_open = Some(source.clone()); }
                                            response
                                        }
                                        NoteAttachment::LocalCopy { relative_path, display_name, is_image } => {
                                            let kind = controls::file_kind(display_name, *is_image);
                                            let detail = if *is_image { "Ảnh · Xem lớn" } else { "Mở tệp" };
                                            let tile = controls::FileTile { kind: &kind, name: display_name, detail, texture: previews.get(relative_path) };
                                            let response = controls::file_tile(ui, pal, width, &tile, true);
                                            if response.open {
                                                if *is_image { view_image = Some((relative_path.clone(), response.id)); } else { open_file = Some(relative_path.clone()); }
                                            }
                                            response
                                        }
                                    };
                                    if response.remove { remove_attachment = Some(index); }
                                });
                            });
                        }
                        if add_file {
                            if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::PickNoteAttachments { task: false, account: account.clone(), nonce, mode: attachments::PickMode::Files, paths: None, clipboard_image: false }).is_ok()) {
                                self.notes_ui.picking = Some((account.clone(), nonce));
                                self.notes_ui.file_error.clear();
                            } else {
                                self.notes_ui.file_error = "Không thể mở hộp chọn tệp. Hãy thử lại.".into();
                            }
                        }
                        if let Some(relative) = open_file.filter(|_| self.notes_ui.file_loading.is_none()) {
                            if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::ResolveNoteFile { task: false, permit: self.notes_ui.image_work.permit(), account: account.clone(), nonce, relative: relative.clone() }).is_ok()) {
                                self.notes_ui.file_loading = Some(relative);
                            } else { self.notes_ui.file_error = "Chưa gửi được yêu cầu mở tệp. Hãy thử lại.".into(); }
                        }
                        if let Some((relative, opener)) = view_image.filter(|_| self.notes_ui.image_loading.is_none()) {
                            if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::LoadNoteImage { task: false, permit: self.notes_ui.image_work.permit(), account: account.clone(), nonce, relative: relative.clone() }).is_ok()) {
                                self.notes_ui.image_loading = Some(relative);
                                self.notes_ui.image_opener = Some(opener);
                                self.notes_ui.file_error.clear();
                            } else {
                                self.notes_ui.file_error = "Chưa mở được ảnh. Hãy thử lại.".into();
                            }
                        }
                        if let Some(source) = draft.note.source.clone() {
                            controls::section_header(ui, pal, "Tin gốc", None, None);
                            if source_card(ui, pal, &self.acct.thread_data.threads, &source, None) {
                                source_to_open = Some(source);
                            }
                        }
                        if let Some(index) = remove_attachment {
                            if let NoteAttachment::LocalCopy { relative_path, .. } = draft.note.attachments.remove(index) {
                                self.notes_ui.previews.remove(&relative_path);
                            }
                        }
                    });
                    let missing = draft
                        .note
                        .label_ids
                        .iter()
                        .any(|id| !self.acct.profile.shared_labels.catalog.iter().any(|l| l.id == *id));
                    if missing && self.acct.profile.shared_labels.ready
                        && controls::notice(ui, pal, controls::Tone::Warning, "Có nhãn đã bị xóa. Nội dung bản nháp vẫn được giữ.", Some("Gỡ nhãn không còn tồn tại"))
                    {
                        draft.note.label_ids.retain(|id| {
                            self.acct.profile.shared_labels.catalog.iter().any(|l| l.id == *id)
                        });
                    }
                });
            ui.separator();
            let stamp = |ms: i64| {
                chrono::DateTime::from_timestamp_millis(ms)
                    .map(|date| {
                        let local = date.with_timezone(&chrono::Local);
                        if local.date_naive() == chrono::Local::now().date_naive() { local.format("%H:%M").to_string() } else { local.format("%d/%m/%Y").to_string() }
                    })
                    .unwrap_or_default()
            };
            let footer_text = if draft.note.id.is_some() {
                format!("Tạo {} · Sửa lần cuối {} · Esc để đóng", stamp(draft.note.created_at_ms), stamp(draft.note.updated_at_ms))
            } else {
                "Ghi chú mới · Ctrl+S để lưu ngay · Esc để đóng".to_owned()
            };
            let words = draft.note.title.split_whitespace().count() + crate::note_blocks::plain(&draft.note.body).split_whitespace().count() + draft.note.checklist.iter().map(|item| item.text.split_whitespace().count()).sum::<usize>();
            let edited_text = if draft.note.id.is_some() { format!("Sửa lần cuối {} · {words} từ", stamp(draft.note.updated_at_ms)) } else { format!("Ghi chú mới · {words} từ") };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let reminder = controls::icon_popover(ui, pal, lucide::BELL, "Nhắc lịch", draft.note.reminder.is_some(), live, |ui| {
                    use crate::personal_notes::NoteRepeat;
                    if self.notes_ui.reminder_form.as_ref().map(|form| form.0) != Some(nonce) {
                        let input = draft.note.reminder.as_ref().and_then(|r| chrono::DateTime::from_timestamp_millis(r.due_at_ms))
                            .map(|date| date.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string())
                            .unwrap_or_else(|| "+15m".into());
                        let repeat = draft.note.reminder.as_ref().map(|r| r.repeat).unwrap_or(NoteRepeat::Once);
                        self.notes_ui.reminder_form = Some((nonce, input, repeat, String::new()));
                    }
                    let Some((_, input, repeat, error)) = self.notes_ui.reminder_form.as_mut() else { return; };
                    ui.set_max_width(320.0_f32.min(ui.available_width()));
                    ui.label(RichText::new("Nhắc lúc").role(TextRole::Label).color(pal.text_muted));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        let local = chrono::Local::now();
                        let mut picks: Vec<(&str, String)> = vec![("Sau 15 phút", "+15m".into()), ("Sau 30 phút", "+30m".into())];
                        if local.format("%H:%M").to_string().as_str() < "18:30" {
                            picks.push(("Hôm nay 18:30", "18:30".into()));
                        }
                        if let Some(tomorrow) = local.date_naive().succ_opt() {
                            picks.push(("Mai 08:00", format!("{} 08:00", tomorrow.format("%d/%m/%Y"))));
                        }
                        for (label, value) in picks {
                            if controls::filter_chip(ui, pal, input.trim() == value, label, None).clicked() {
                                *input = value;
                                error.clear();
                            }
                        }
                    });
                    if ui.add(egui::TextEdit::singleline(input).desired_width(ui.available_width())
                        .hint_text("+30m, 18:30, 25/12 09:00")).named("Thời gian nhắc ghi chú").changed() {
                        error.clear();
                    }
                    ui.label(RichText::new("Gõ được +30m, 18:30, 25/12 09:00 · Giờ địa phương").role(TextRole::Caption).color(pal.text_muted));
                    ui.label(RichText::new("Lặp lại").role(TextRole::Label).color(pal.text_muted));
                    controls::segmented(ui, pal, repeat, &[(NoteRepeat::Once, "Một lần"), (NoteRepeat::Daily, "Hằng ngày"), (NoteRepeat::Weekly, "Hằng tuần")]);
                    ui.label(RichText::new(if cfg!(windows) {
                        "Nhắc trên máy khi ứng dụng đang chạy và đã đăng nhập đúng tài khoản. Khi khóa hoặc tắt thông báo, nhắc sẽ chờ."
                    } else {
                        "Chưa có thông báo nhắc ghi chú trên hệ điều hành này. Lịch hiện chỉ được lưu trên máy."
                    }).role(TextRole::Caption).color(pal.text_muted));
                    if !self.notes_ui.reminder_error.is_empty() {
                        ui.label(RichText::new(&self.notes_ui.reminder_error).role(TextRole::Label).color(pal.danger_text));
                    }
                    if !error.is_empty() { ui.label(RichText::new(error.as_str()).role(TextRole::Label).color(pal.danger_text)); }
                    ui.horizontal(|ui| {
                        if controls::text_button(ui, pal, None, "Hủy lịch", draft.note.reminder.is_some()).clicked() {
                            draft.note.reminder = None;
                            error.clear();
                            egui::Popup::close_all(ui.ctx());
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if controls::primary_button(ui, pal, "Áp dụng", true).clicked() {
                                match crate::note_reminders::parse_reminder_input(input.as_str(), *repeat, chrono::Utc::now().timestamp_millis()) {
                                    Ok(reminder) => {
                                        draft.note.reminder = Some(reminder);
                                        error.clear();
                                        egui::Popup::close_all(ui.ctx());
                                    }
                                    Err(problem) => *error = problem.to_string(),
                                }
                            }
                            if controls::secondary_button(ui, pal, "Hủy", true).clicked() {
                                error.clear();
                                egui::Popup::close_all(ui.ctx());
                            }
                        });
                    });
                });
                menu_open |= reminder.open;
                let catalog = &self.acct.profile.shared_labels.catalog;
                let label_ids = &mut draft.note.label_ids;
                let new_label = &mut self.notes_ui.new_label;
                let pending_label = &mut self.notes_ui.pending_label;
                let labels = controls::icon_popover(ui, pal, lucide::TAG, "Nhãn", !label_ids.is_empty(), live, |ui| {
                    for label in catalog {
                        let mut active = label_ids.contains(&label.id);
                        if shared_labels::label_checkbox(ui, label, &mut active) {
                            label_ids.retain(|id| *id != label.id);
                            if active { label_ids.push(label.id); }
                        }
                    }
                    let field = ui.add(
                        egui::TextEdit::singleline(new_label)
                            .hint_text("+ Thêm nhãn")
                            .desired_width(f32::INFINITY),
                    ).named("Tên nhãn mới, nhấn Enter để tạo và gắn");
                    if field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) && !new_label.trim().is_empty() {
                        *pending_label = Some(new_label.trim().to_owned());
                        new_label.clear();
                        field.request_focus();
                    }
                });
                menu_open |= labels.open;
                if controls::icon_button(ui, pal, lucide::SQUARE_CHECK, "Thêm việc cần làm", live).clicked() {
                    let mut blocks = draft.note.content_blocks();
                    if blocks.last().is_some_and(|block| block.kind == crate::note_blocks::BlockKind::Text && block.text.is_empty()) {
                        blocks.pop();
                    }
                    blocks.push(crate::note_blocks::NoteBlock::new(crate::note_blocks::BlockKind::Todo, ""));
                    self.notes_ui.blocks_ui.focus_end(blocks.len() - 1);
                    draft.note.set_blocks(blocks);
                }
                let colors = controls::icon_popover(ui, pal, lucide::PALETTE, "Màu nền", draft.note.color != NoteColor::Default, live, |ui| {
                    note_color_swatches(ui, pal, &mut draft.note.color);
                });
                menu_open |= colors.open;
                let files_enabled = live && self.notes_ui.picking.is_none();
                for (icon, label, mode) in [(lucide::IMAGE, "Thêm ảnh", attachments::PickMode::Images), (lucide::PAPERCLIP, "Đính kèm tệp", attachments::PickMode::Files)] {
                    if controls::icon_button(ui, pal, icon, label, files_enabled).clicked() {
                        if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::PickNoteAttachments { task: false, account: account.clone(), nonce, mode, paths: None, clipboard_image: false }).is_ok()) {
                            self.notes_ui.picking = Some((account.clone(), nonce));
                            self.notes_ui.file_error.clear();
                        } else {
                            self.notes_ui.file_error = "Không thể mở hộp chọn tệp. Hãy thử lại.".into();
                        }
                    }
                }
                let archived = draft.note.archived;
                if controls::icon_toggle(ui, pal, lucide::ARCHIVE, if archived { "Bỏ lưu trữ" } else { "Lưu trữ" }, archived, live).clicked() {
                    draft.note.archived = !archived;
                }
                let has_source = draft.note.source.is_some();
                let can_discard = draft.dirty || draft.error.is_some();
                let more = controls::icon_popover(ui, pal, lucide::ELLIPSIS_VERTICAL, "Thao tác ghi chú", false, true, |ui| {
                    let close = |ui: &mut egui::Ui| egui::Popup::close_all(ui.ctx());
                    if trashed {
                        if controls::menu_item(ui, pal, Some(lucide::UNDO_2), "Khôi phục", None, true, false).clicked() {
                            draft.note.deleted_at_ms = None;
                            close(ui);
                        }
                        if controls::menu_item(ui, pal, Some(lucide::TRASH_2), "Xóa vĩnh viễn…", None, true, true).clicked() {
                            self.notes_ui.confirm_delete = true;
                            close(ui);
                        }
                        return;
                    }
                    if controls::menu_item(ui, pal, Some(lucide::SQUARE_CHECK), "Tạo công việc từ ghi chú", None, true, false).clicked() {
                        make_task = true;
                        close(ui);
                    }
                    if controls::menu_item(ui, pal, Some(lucide::PIN), "Dán lên màn hình", None, true, false).clicked() {
                        pin_desktop = true;
                        close(ui);
                    }
                    let choose = controls::menu_item(ui, pal, Some(lucide::FOLDER_OPEN), "Tệp trong hội thoại…", None, files_enabled, false);
                    if choose.clicked() {
                        choose_conversation_file = Some(choose.id);
                        close(ui);
                    }
                    if has_source && controls::menu_item(ui, pal, Some(lucide::UNLINK), "Gỡ nguồn tin nhắn", None, true, false).clicked() {
                        draft.note.source = None;
                        close(ui);
                    }
                    if controls::menu_item(ui, pal, Some(lucide::UNDO_2), "Bỏ thay đổi…", None, can_discard, false).clicked() {
                        self.notes_ui.confirm_discard = true;
                        close(ui);
                    }
                    ui.separator();
                    if controls::menu_item(ui, pal, Some(lucide::TRASH_2), "Chuyển vào thùng rác", None, true, true).clicked() {
                        draft.note.deleted_at_ms = Some(chrono::Utc::now().timestamp_millis());
                        close(ui);
                    }
                });
                menu_open |= more.open;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if controls::secondary_button(ui, pal, "Đóng", true).on_hover_text("Đóng (Esc) · ghi chú tự lưu").clicked() {
                        close = true;
                    }
                    ui.label(RichText::new(&edited_text).role(TextRole::Caption).color(pal.text_muted)).on_hover_text(&footer_text);
                });
            });
        });
        let open = !pane.closed;
        if pane.action {
            if full_page {
                self.notes_ui.full_page = false;
                controls::pane_float(ctx, "note");
            } else {
                self.notes_ui.full_page = true;
                controls::pane_expand(ctx, "note");
            }
        }
        if !toc.is_empty() && pane.shown {
            let screen = ctx.content_rect();
            egui::Area::new(Id::unique(("note_toc", nonce)))
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::new(screen.right() - TOC_WIDTH - 32.0, screen.top() + 96.0))
                .show(ctx, |ui| {
                    ui.set_width(TOC_WIDTH);
                    ui.label(RichText::new("Trên trang này").font(role_font_weighted(TextRole::Caption, Weight::SemiBold)).color(pal.text_muted));
                    for (index, level, text) in &toc {
                        ui.horizontal(|ui| {
                            ui.add_space(f32::from(level.saturating_sub(1)) * 12.0);
                            let label = egui::Label::new(RichText::new(super::note_board::preview(text, 40)).role(TextRole::Label).color(pal.text_secondary)).sense(Sense::click()).truncate();
                            if ui.add(label).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                self.notes_ui.blocks_ui.scroll_to = Some(*index);
                            }
                        });
                    }
                });
        }
        if new_child {
            if let (Some(parent), Ok(mut child)) = (draft.note.id, PersonalNote::new(&account)) {
                child.parent_id = Some(parent);
                child.color = draft.note.color;
                open_note = Some(child);
            }
        }
        if self.notes_ui.confirm_delete || self.notes_ui.confirm_discard {
            let saved_at = chrono::DateTime::from_timestamp_millis(draft.note.updated_at_ms)
                .map(|time| time.with_timezone(&chrono::Local).format("%H:%M").to_string())
                .unwrap_or_default();
            let discard_body = if draft.note.id.is_some() {
                format!("Ghi chú quay về bản đã lưu lúc {saved_at}.")
            } else {
                "Bản nháp mới này sẽ bị bỏ.".to_owned()
            };
            let title = draft.note.title.trim();
            let name = if title.is_empty() { "Ghi chú này".to_owned() } else { format!("“{}”", super::note_board::preview(title, 60)) };
            let files = draft.note.attachments.len();
            let delete_body = if files > 0 {
                format!("{name} và {files} tệp đính kèm sẽ bị xóa khỏi máy. Không thể khôi phục.")
            } else {
                format!("{name} sẽ bị xóa khỏi máy. Không thể khôi phục.")
            };
            let spec = if self.notes_ui.confirm_discard {
                controls::Confirm {
                    title: "Bỏ mọi thay đổi chưa lưu?",
                    body: &discard_body,
                    confirm: "Bỏ thay đổi",
                    cancel: "Tiếp tục sửa",
                    danger: true,
                    enabled: true,
                    alternate: None,
                }
            } else {
                controls::Confirm {
                    title: "Xóa vĩnh viễn ghi chú này?",
                    body: &delete_body,
                    confirm: "Xóa vĩnh viễn",
                    cancel: "Hủy",
                    danger: true,
                    enabled: true,
                    alternate: None,
                }
            };
            match controls::confirm_dialog(ctx, pal, Id::unique(("note_confirm", nonce)), &spec) {
                Some(true) if self.notes_ui.confirm_discard => discard = true,
                Some(true) => delete = true,
                Some(false) => {
                    self.notes_ui.confirm_delete = false;
                    self.notes_ui.confirm_discard = false;
                }
                None => {}
            }
        }
        let pressed = pane.shown && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if pressed && menu_was_open {
            egui::Popup::close_all(ctx);
        }
        let escape = pressed && !menu_was_open;
        self.notes_ui.menu_open = menu_open;
        if draft.note != before {
            draft.changed(ui_now_ms(ctx));
            ctx.request_repaint_after(Duration::from_millis(crate::note_draft::AUTOSAVE_DELAY_MS));
        }
        self.notes_ui.drafts.insert(account.clone(), draft);
        if let Some(note) = open_note {
            let fresh = note.id.is_none();
            if note.id.is_none_or(|id| self.note_free(id)) && self.edit_personal_note(ctx, note) && fresh {
                self.notes_ui.focus_editor = true;
            }
            return;
        }
        if let Some(opener) = choose_conversation_file {
            let nonce = self.notes_ui.editor_nonce;
            let mut chooser = NoteFileChooserUi {
                task: false, threads: Vec::new(), history: None, loading: false, retry: None,
                account, nonce, thread: None, thread_query: String::new(), file_query: String::new(), page: 0,
                error: String::new(), focus: true, opener, selected: None,
            };
            self.start_note_history(&mut chooser, self.note_history_catalog());
            self.notes_ui.file_chooser = Some(chooser);
            return;
        }
        if make_task {
            self.note_to_task(&account);
            return;
        }
        if pin_desktop && self.flush_personal_note() {
            match self.notes_ui.drafts.get(&account).and_then(|draft| draft.note.id) {
                Some(id) => self.pin_note_to_desktop(ctx, id),
                None => self.show_toast("Hãy nhập nội dung rồi dán ghi chú lên màn hình."),
            }
        }
        if discard && self.discard_note_files(&account) { close = true; }
        if delete {
            self.invalidate_note_reminder_reads();
            let result = (|| -> anyhow::Result<()> {
                let draft = self
                    .notes_ui
                    .drafts
                    .get_mut(&account)
                    .ok_or_else(|| anyhow::anyhow!("Không tìm thấy bản nháp"))?;
                let id = draft
                    .note
                    .id
                    .ok_or_else(|| anyhow::anyhow!("Ghi chú chưa được lưu"))?;
                let store =
                    crate::store::MessageStore::open(&crate::store::db_path_for_account(&account))?;
                let notes = PersonalNotes::new(&store.conn, &account)?;
                notes.delete_permanently(id, draft.note.revision)?;
                draft.discard_files(&notes, &crate::account_manager::accounts_dir());
                Ok(())
            })();
            match result {
                Ok(()) => {
                    if let Some(draft) = self.notes_ui.drafts.remove(&account) {
                        if draft.cleanup_warning.is_some() {
                            self.notes_ui.cleanup_pending.push(draft);
                        }
                    }
                    self.notes_ui.loaded = false;
                    close = true;
                }
                Err(error) => {
                    if let Some(draft) = self.notes_ui.drafts.get_mut(&account) {
                        draft.error = Some(format!("Không thể xóa: {error}"));
                    }
                }
            }
        }
        let save_key = ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::S));
        if retry || save_key {
            self.flush_personal_note();
        }
        if escape && (self.notes_ui.confirm_delete || self.notes_ui.confirm_discard) {
            self.notes_ui.confirm_delete = false;
            self.notes_ui.confirm_discard = false;
            return;
        }
        if (close || !open || escape || source_to_open.is_some()) && self.flush_personal_note() {
            self.notes_ui.image_work.reset();
            self.notes_ui.file_loading = None;
            self.clear_note_image();
            self.notes_ui.editor_open = false;
            self.notes_ui.confirm_delete = false;
            self.notes_ui.confirm_discard = false;
            if let Some(id) = self.notes_ui.return_focus.take() {
                ctx.memory_mut(|m| m.request_focus(id));
            }
            if self.notes_ui.drafts.get(&account).is_some_and(|d| !d.dirty) {
                if let Some(draft) = self.notes_ui.drafts.remove(&account) {
                    if draft.cleanup_warning.is_some() {
                        self.notes_ui.cleanup_pending.push(draft);
                    }
                }
            }
            self.notes_ui.previews.clear();
            self.notes_ui.previews_requested = false;
            self.notes_ui.previews_loading = false;
            self.notes_ui.preview_error.clear();
            if let Some(source) = source_to_open {
                self.leave_page(Page::Notes);
                self.jump_to_reminder(&source.thread_id, &source.message_id);
            }
        }
    }
}

/// "Hạn 17:00 hôm nay · còn 15 phút" (tasks) or "Nhắc lúc 17:00 hôm nay" (notes).
fn reminder_due_line(is_task: bool, due_ms: i64) -> Option<String> {
    let due = chrono::DateTime::from_timestamp_millis(due_ms)?.with_timezone(&chrono::Local);
    let now = chrono::Local::now();
    let word = super::date_pick::day_word(due.date_naive(), now.date_naive());
    let day = if word.starts_with("Hôm") || word.starts_with("Ngày") { word.to_lowercase() } else { word };
    let when = format!("{} {day}", due.format("%H:%M"));
    if is_task {
        Some(format!("Hạn {when} · {}", super::date_pick::time_left(due.naive_local(), now.naive_local())))
    } else {
        Some(format!("Nhắc lúc {when}"))
    }
}

fn note_repeat_name(repeat: crate::personal_notes::NoteRepeat) -> &'static str {
    match repeat {
        crate::personal_notes::NoteRepeat::Once => "Một lần",
        crate::personal_notes::NoteRepeat::Daily => "Hằng ngày",
        crate::personal_notes::NoteRepeat::Weekly => "Hằng tuần",
    }
}

fn note_reminder_time(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|date| date.with_timezone(&chrono::Local).format("%H:%M · %d/%m/%Y").to_string())
        .unwrap_or_else(|| "Thời gian không hợp lệ".into())
}

fn note_reminder_status_text(status: crate::note_reminders::ReminderStatus) -> String {
    use crate::note_reminders::ReminderStatus;
    match status {
        ReminderStatus::Scheduled(at) => format!("Nhắc lúc {}", note_reminder_time(at)),
        ReminderStatus::Pending(at) => format!("Đang chờ nhắc · nhận lúc {}", note_reminder_time(at)),
        ReminderStatus::Completed => "Đã nhắc một lần".into(),
    }
}

/// One row of the file chooser: a conversation (avatar + name) or a file (kind badge, name,
/// "Người gửi · 16/12 14:15"), filled when selected.
fn chooser_row(ui: &mut egui::Ui, pal: &ThemePalette, avatar: Option<&str>, name: &str, file: Option<(&str, &str)>, active: bool, enabled: bool) -> egui::Response {
    let height = if file.is_some() { 46.0 } else { 36.0 };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), if enabled { Sense::click() } else { Sense::hover() });
    let response = response.on_hover_cursor(CursorIcon::PointingHand).named(name);
    let fill = if active { pal.bg_selected } else if response.hovered() { pal.bg_hover } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    let mut x = rect.left() + 8.0;
    if let Some(who) = avatar {
        controls::paint_avatar(ui.painter(), pal, egui::pos2(x + 12.0, rect.center().y), 24.0, who, fill);
        x += 32.0;
    }
    if let Some((kind, _)) = file {
        let badge = Rect::from_center_size(egui::pos2(x + 16.0, rect.center().y), Vec2::new(32.0, 32.0));
        ui.painter().rect_filled(badge, CornerRadius::same(6), pal.bg_input_track);
        ui.painter().text(badge.center(), egui::Align2::CENTER_CENTER, kind, role_font_weighted(TextRole::Caption, Weight::SemiBold), pal.text_secondary);
        x += 42.0;
    }
    let room = (rect.right() - x - 8.0).max(20.0);
    let title = controls::one_line(ui, name, role_font(TextRole::Body), pal.text_primary, room);
    match file {
        Some((_, detail)) => {
            ui.painter().galley(egui::pos2(x, rect.top() + 6.0), title, pal.text_primary);
            let detail = controls::one_line(ui, detail, role_font(TextRole::Caption), pal.text_muted, room);
            ui.painter().galley(egui::pos2(x, rect.bottom() - 6.0 - detail.size().y), detail, pal.text_muted);
        }
        None => {
            ui.painter().galley(egui::pos2(x, rect.center().y - title.size().y * 0.5), title, pal.text_primary);
        }
    }
    response
}

fn note_file_chooser_page(ui: &mut egui::Ui, pal: &ThemePalette, page: &mut usize, count: usize) -> std::ops::Range<usize> {
    let range = super::note_board::page_range(page, count);
    if count > super::note_board::PAGE_SIZE {
        match controls::pager(ui, pal, range.start, range.end, count) {
            -1 => *page = page.saturating_sub(1),
            1 => *page = page.saturating_add(1),
            _ => {}
        }
    }
    super::note_board::page_range(page, count)
}

/// Why a source link cannot be opened right now, or `None` when it can.
fn source_problem(threads: &[crate::chat::Thread], source: &crate::personal_notes::MessageSource) -> Option<&'static str> {
    if threads.iter().filter(|thread| thread.id == source.thread_id).take(2).count() > 1 {
        return Some("Hội thoại có định danh trùng. Hãy đồng bộ lại rồi thử; liên kết vẫn được giữ.");
    }
    let Some(thread) = threads.iter().find(|thread| thread.id == source.thread_id) else {
        return Some("Chưa có hội thoại trong danh sách. Hãy đồng bộ lại rồi thử; liên kết vẫn được giữ.");
    };
    if thread.messages.iter().filter(|message| crate::message_navigation::message_matches_reference(message, &source.message_id)).take(2).count() > 1 {
        return Some("Định danh tin gốc đang trùng. Hãy đồng bộ lại hội thoại rồi thử; liên kết vẫn được giữ.");
    }
    let message = crate::message_navigation::unique_reference_index(&thread.messages, &source.message_id).and_then(|index| thread.messages.get(index));
    if message.is_some_and(crate::note_message::unavailable) {
        return Some("Tin nhắn đã thu hồi hoặc hết hạn, không còn khả dụng. Bạn có thể gỡ liên kết.");
    }
    None
}

/// "Tin gốc" card of the task and note panes: sender initials, "Tên · Hội thoại · giờ", the
/// quoted text and "Mở trong hội thoại ↗". Returns true when the user asked to open it.
pub(super) fn source_card(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    threads: &[crate::chat::Thread],
    source: &crate::personal_notes::MessageSource,
    quote: Option<&str>,
) -> bool {
    let thread = threads.iter().find(|thread| thread.id == source.thread_id);
    let message = thread.and_then(|thread| {
        crate::message_navigation::unique_reference_index(&thread.messages, &source.message_id).and_then(|index| thread.messages.get(index))
    });
    let sender = message.map(|message| message.sender.clone()).filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| source.display_name.clone());
    let mut line = sender.clone();
    if let Some(thread) = thread.filter(|thread| thread.name != sender) {
        line.push_str(&format!(" · {}", thread.name));
    }
    if let Some(time) = message.and_then(|message| chrono::DateTime::from_timestamp_millis(message.ts)) {
        line.push_str(&format!(" · {}", time.with_timezone(&chrono::Local).format("%d/%m, %H:%M")));
    }
    let problem = source_problem(threads, source);
    let mut open = false;
    egui::Frame::new().fill(pal.bg_input_track).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            controls::avatar(ui, pal, &sender, 28.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(RichText::new(&line).role(TextRole::Label).color(pal.text_secondary));
                if let Some(quote) = quote.filter(|quote| !quote.trim().is_empty()) {
                    ui.label(RichText::new(quote).role(TextRole::Body).color(pal.text_primary));
                }
                match problem {
                    Some(problem) => {
                        ui.label(RichText::new(problem).role(TextRole::Caption).color(pal.text_muted));
                    }
                    None => {
                        if message.is_none() {
                            ui.label(RichText::new("Chưa tải được tin gốc. Mở hội thoại và tải thêm lịch sử nếu cần.").role(TextRole::Caption).color(pal.text_muted));
                        }
                        open = controls::text_button(ui, pal, None, &format!("Mở trong hội thoại {}", lucide::EXTERNAL_LINK), true).clicked();
                    }
                }
            });
        });
    });
    open
}


pub(super) fn draw_icon_note(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    painter.text(
        center,
        egui::Align2::CENTER_CENTER,
        lucide::FILE_TEXT,
        FontId::proportional(size),
        color,
    );
}

/// Paper (background, ink) of a colored note in the current theme; `None` for the default.
pub(super) fn note_paper(pal: &ThemePalette, color: NoteColor) -> Option<(Color32, Color32)> {
    super::tokens::fixed::note_paper(color).map(|paper| {
        if pal.is_dark {
            (rgb(paper.dark_bg), rgb(paper.dark_text))
        } else {
            (rgb(paper.light_bg), rgb(paper.light_text))
        }
    })
}

/// Narrowest masonry column on the notes board.
const NOTE_CARD_MIN: f32 = 240.0;

/// "Ghi nhanh" bar above the board: click to open a new note in the detail window, or start
/// a checklist or a note with images.
fn quick_capture(ui: &mut egui::Ui, pal: &ThemePalette) -> Option<NewNote> {
    let mut create = None;
    let width = ui.available_width().min(560.0);
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - width) * 0.5).max(0.0));
        egui::Frame::new()
            .fill(pal.bg_elevated)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(14, 4))
            .stroke_inside()
            .show(ui, |ui| {
                ui.set_width(width - 28.0);
                ui.horizontal(|ui| {
                    let size = Vec2::new((ui.available_width() - 72.0).max(80.0), 32.0);
                    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                    let response = response.on_hover_cursor(CursorIcon::Text).named("Ghi nhanh một ghi chú mới");
                    ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, "Ghi nhanh một ý…", role_font(TextRole::Body), pal.text_muted);
                    if response.clicked() {
                        create = Some(NewNote::Capture { checklist: false });
                    }
                    if controls::icon_button(ui, pal, lucide::LIST_CHECKS, "Ghi chú dạng checklist", true).clicked() {
                        create = Some(NewNote::Capture { checklist: true });
                    }
                    if controls::icon_button(ui, pal, lucide::IMAGE, "Ghi chú có ảnh", true).clicked() {
                        create = Some(NewNote::WithImage);
                    }
                });
            });
    });
    create
}

/// One note on the board: on its paper color, title, body, checklist preview, reminder,
/// attachments, labels and the edit time. The whole card opens the editor. In "Tất cả" the
/// bottom row is always reserved, so hovering never reflows the board; its toolbar
/// (Màu · Ghim · Lưu trữ · Xóa) stays invisible but in the Tab order until the card is
/// hovered or a toolbar button has keyboard focus, like Keep.
struct NoteCard<'a> {
    note: &'a PersonalNote,
    labels: &'a [crate::labels::Label],
    threads: &'a [Thread],
    reminder: Option<String>,
    account: &'a str,
    view: NoteView,
    edited: Option<String>,
    /// Drag and Alt+arrow reordering is available (no search or filter narrows the board).
    sortable: bool,
    /// This card is being dragged.
    dragging: bool,
    /// The dragged card would land here.
    drop_target: bool,
    /// How many subpages the note has.
    subpages: usize,
}

/// What a card reported this frame besides its action.
struct CardOutcome {
    action: Option<CardAction>,
    rect: Rect,
    drag_started: bool,
}

impl NoteCard<'_> {
    fn show(&self, ui: &mut egui::Ui, pal: &ThemePalette) -> CardOutcome {
        let mut action = None;
        let mut action_top = None;
        let note = self.note;
        let paper = note_paper(pal, note.color);
        let (fill, ink, ink_soft, ink_faint) = match paper {
            Some((bg, text)) => (bg, text, with_alpha(text, 215), with_alpha(text, 185)),
            None => (pal.bg_elevated, pal.text_primary, pal.text_secondary, pal.text_muted),
        };
        let card_id = Id::unique(("note_card", self.account, note.id));
        let reveal_id = card_id.with("reveal");
        let reveal = ui.data(|data| data.get_temp::<bool>(reveal_id)).unwrap_or(false);
        let mut toolbar_focus = false;
        let mut todo_boxes: Vec<(Rect, usize)> = Vec::new();
        let background = ui.painter().add(egui::Shape::Noop);
        if self.dragging {
            ui.multiply_opacity(0.45);
        }
        let frame = egui::Frame::new().inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.style_mut().interaction.selectable_labels = false;
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
            let title = note.title.trim();
            if !title.is_empty() {
                let room = if note.pinned { 18.0 } else { 0.0 };
                ui.scope(|ui| {
                    ui.set_max_width(ui.available_width() - room);
                    let text = RichText::new(super::note_board::preview(title, 100))
                        .font(role_font_weighted(TextRole::Title, Weight::SemiBold))
                        .color(ink);
                    ui.add(egui::Label::new(text).wrap());
                });
            }
            if title.is_empty() && note.body.trim().is_empty() && note.checklist.is_empty() {
                ui.label(RichText::new("Ghi chú trống").role(TextRole::Body).color(ink_faint));
            }
            let colors = super::note_block_editor::PreviewInk { ink, soft: ink_soft, faint: ink_faint, paper: fill, code_bg: with_alpha(ink, 22) };
            todo_boxes = super::note_block_editor::block_preview(ui, &note.content_blocks(), colors, CARD_PREVIEW_BLOCKS);
            let attached: Vec<_> = self.labels.iter().filter(|label| note.label_ids.contains(&label.id)).collect();
            if self.reminder.is_some() || !note.attachments.is_empty() || !attached.is_empty() || self.subpages > 0 {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if let Some(reminder) = &self.reminder {
                        controls::meta(ui, lucide::BELL, reminder, ink_soft);
                    }
                    if !note.attachments.is_empty() {
                        controls::meta(ui, lucide::PAPERCLIP, &note.attachments.len().to_string(), ink_soft);
                    }
                    if self.subpages > 0 {
                        controls::meta(ui, lucide::FILE_TEXT, &format!("{} trang con", self.subpages), ink_soft);
                    }
                    for label in attached.iter().take(3) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                            ui.painter().circle_filled(rect.center(), 4.0, rgb(label.color));
                            ui.label(RichText::new(super::note_board::preview(&label.name, 24)).role(TextRole::Caption).color(ink_soft));
                        });
                    }
                    if attached.len() > 3 {
                        ui.label(RichText::new(format!("+{}", attached.len() - 3)).role(TextRole::Caption).color(ink_faint));
                    }
                });
            }
            if let Some(source) = &note.source {
                let sender = self
                    .threads
                    .iter()
                    .find(|thread| thread.id == source.thread_id)
                    .map(|thread| thread.name.clone())
                    .unwrap_or_else(|| "hội thoại".to_owned());
                ui.label(RichText::new(format!("Từ tin nhắn của {}", super::note_board::preview(&sender, 40))).role(TextRole::Caption).color(ink_faint));
            }
            action_top = Some(ui.cursor().top());
            if self.view == NoteView::All {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let caption = self.edited.as_deref().unwrap_or("");
                    ui.label(RichText::new(caption).role(TextRole::Caption).color(ink_faint));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !reveal {
                            ui.multiply_opacity(0.0);
                        }
                        let trash = card_tool(ui, lucide::TRASH_2, "Chuyển vào thùng rác (Delete)", ink_soft);
                        if trash.clicked() {
                            action = Some(CardAction::Trash);
                        }
                        let archive = card_tool(ui, lucide::ARCHIVE, "Lưu trữ (E)", ink_soft);
                        if archive.clicked() {
                            action = Some(CardAction::Archive);
                        }
                        let pin = card_tool(ui, if note.pinned { lucide::PIN_OFF } else { lucide::PIN }, if note.pinned { "Bỏ ghim (P)" } else { "Ghim (P)" }, ink_soft);
                        if pin.clicked() {
                            action = Some(CardAction::Pin);
                        }
                        let palette = card_tool(ui, lucide::PALETTE, "Đổi màu", ink_soft);
                        let popup_id = card_id.with("colors");
                        if palette.clicked() {
                            egui::Popup::toggle_id(ui.ctx(), popup_id);
                        }
                        let colors_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
                        controls::popup_below_widget(ui, popup_id, &palette, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                            ui.set_min_width(220.0);
                            let mut color = note.color;
                            note_color_swatches(ui, pal, &mut color);
                            if color != note.color {
                                action = Some(CardAction::Color(color));
                                egui::Popup::close_all(ui.ctx());
                            }
                        });
                        toolbar_focus = colors_open
                            || [&trash, &archive, &pin, &palette].iter().any(|response| response.has_focus());
                    });
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if self.view == NoteView::Trash {
                        if let Some(deleted) = note.deleted_at_ms.and_then(chrono::DateTime::from_timestamp_millis) {
                            ui.label(RichText::new(format!("Xóa {}", deleted.with_timezone(&chrono::Local).format("%d/%m"))).role(TextRole::Caption).color(ink_faint));
                        }
                        if controls::secondary_button(ui, pal, "Khôi phục", true).clicked() {
                            action = Some(CardAction::Restore);
                        }
                        let danger = egui::Button::new(RichText::new("Xóa vĩnh viễn…").role(TextRole::Label).color(pal.danger_text)).frame(false);
                        if ui.add(danger).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            action = Some(CardAction::Delete);
                        }
                    } else if controls::secondary_button(ui, pal, "Bỏ lưu trữ", true).clicked() {
                        action = Some(CardAction::Unarchive);
                    }
                });
            }
        });
        let rect = frame.response.rect;
        let open_rect = match action_top {
            Some(top) => Rect::from_min_max(rect.min, egui::pos2(rect.max.x, top)),
            None => rect,
        };
        let sense = if self.sortable { Sense::click_and_drag() } else { Sense::click() };
        let name = if note.title.trim().is_empty() { "Mở ghi chú không tiêu đề".to_owned() } else { format!("Mở ghi chú {}", note.title.trim()) };
        let hint = if self.sortable { format!("{name} · Alt+mũi tên hoặc kéo để sắp xếp") } else { name.clone() };
        let response = ui
            .interact(open_rect, card_id, sense)
            .named(&hint)
            .on_hover_cursor(if self.sortable && ui.input(|input| input.pointer.primary_down()) { CursorIcon::Grabbing } else { CursorIcon::PointingHand });
        let stroke = if self.drop_target {
            pal.primary
        } else if response.hovered() || response.has_focus() {
            pal.text_muted
        } else if paper.is_some() {
            with_alpha(ink, 40)
        } else {
            pal.border
        };
        ui.painter().set(background, controls::card_shape(rect, 12.0, fill, stroke));
        if self.drop_target {
            ui.painter().rect_stroke(rect.expand(1.0), CornerRadius::same(13), Stroke::new(2.0_f32, pal.primary), egui::StrokeKind::Middle);
        }
        if note.pinned {
            let corner = rect.right_top() + Vec2::new(-16.0, 16.0);
            ui.painter().text(corner, egui::Align2::CENTER_CENTER, lucide::PIN, icon_font(13.0), ink_soft);
        }
        if response.has_focus() && self.view == NoteView::All {
            let keys = ui.input_mut(|input| {
                let step = [
                    (Key::ArrowLeft, KeyStep::Previous),
                    (Key::ArrowRight, KeyStep::Next),
                    (Key::ArrowUp, KeyStep::Up),
                    (Key::ArrowDown, KeyStep::Down),
                ]
                .into_iter()
                .find(|(key, _)| input.consume_key(egui::Modifiers::ALT, *key))
                .map(|(_, step)| step);
                let pin = input.consume_key(egui::Modifiers::NONE, Key::P);
                let archive = input.consume_key(egui::Modifiers::NONE, Key::E);
                let trash = input.consume_key(egui::Modifiers::NONE, Key::Delete);
                (step, pin, archive, trash)
            });
            match keys {
                (Some(step), ..) if self.sortable => action = Some(CardAction::Move(step)),
                (_, true, _, _) => action = Some(CardAction::Pin),
                (_, _, true, _) => action = Some(CardAction::Archive),
                (_, _, _, true) => action = Some(CardAction::Trash),
                _ => {}
            }
        }
        let show_toolbar = ui.rect_contains_pointer(rect) || response.has_focus() || toolbar_focus;
        if show_toolbar != reveal {
            ui.data_mut(|data| data.insert_temp(reveal_id, show_toolbar));
            ui.ctx().request_repaint();
        }
        let pointer = ui.input(|input| input.pointer.interact_pos());
        let on_box = pointer.and_then(|at| todo_boxes.iter().find(|(rect, _)| rect.contains(at)).map(|(_, index)| *index));
        if on_box.is_some() && self.view == NoteView::All {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if action.is_none() && response.clicked() {
            action = Some(match on_box {
                Some(index) if self.view == NoteView::All => CardAction::Check(index),
                _ => CardAction::Open,
            });
        }
        CardOutcome { action, rect, drag_started: response.drag_started() }
    }
}

/// 26px icon button for the card toolbar, painted in the card's ink.
pub(super) fn card_tool(ui: &mut egui::Ui, icon: &str, tooltip: &str, ink: Color32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    if ui.is_rect_visible(rect) {
        if response.hovered() || response.has_focus() {
            let hover = if ink.r() as u16 + ink.g() as u16 + ink.b() as u16 > 384 { Color32::from_white_alpha(28) } else { Color32::from_black_alpha(22) };
            ui.painter().rect_filled(rect, CornerRadius::same(13), hover);
        }
        if response.has_focus() {
            ui.painter().rect_stroke(rect, CornerRadius::same(13), Stroke::new(1.5_f32, ink), egui::StrokeKind::Middle);
        }
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon, icon_font(14.0), ink);
    }
    response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text_named(tooltip)
}

/// Color picker for a note: one swatch per paper color, the chosen one ringed.
fn note_color_swatches(ui: &mut egui::Ui, pal: &ThemePalette, value: &mut NoteColor) {
    ui.horizontal_wrapped(|ui| {
        ui.set_max_width(7.0 * 30.0);
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for color in NoteColor::PICKER {
            let selected = *value == color;
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, color.name()));
            let response = response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(color.name());
            let fill = note_paper(pal, color).map_or(pal.bg_elevated, |(bg, _)| bg);
            ui.painter().circle(rect.center(), 9.0, fill, Stroke::new(1.0_f32, pal.border));
            if selected {
                ui.painter().circle_stroke(rect.center(), 11.5, Stroke::new(2.0_f32, pal.primary));
            } else if response.hovered() || response.has_focus() {
                ui.painter().circle_stroke(rect.center(), 11.5, Stroke::new(1.0_f32, pal.text_muted));
            }
            if response.clicked() {
                *value = color;
            }
        }
    });
}

/// Whether the note with this id sits in the pinned group; `None` when it is not loaded.
fn dragging_pinned(notes: &[PersonalNote], id: Option<i64>) -> Option<bool> {
    let id = id?;
    notes.iter().find(|note| note.id == Some(id)).map(|note| note.pinned)
}

/// "Lọc" chip with the number of toggles on, opening the secondary filters (same `chip_menu`
/// as the Tasks page "Bộ lọc").
fn note_filter_button(ui: &mut egui::Ui, pal: &ThemePalette, filter: &mut NoteFilter) {
    let count = filter.active_count();
    controls::chip_menu(ui, pal, "Lọc", count, |ui| {
        ui.label(RichText::new("Chỉ hiện ghi chú").role(TextRole::Caption).color(pal.text_muted));
        for flag in NoteFlag::ALL {
            let mut on = filter.is_on(flag);
            if outlined_checkbox(ui, &mut on, RichText::new(flag.label()).role(TextRole::Label)).changed() {
                filter.set(flag, on);
            }
        }
        if count > 0 {
            ui.separator();
            if controls::text_button(ui, pal, None, "Bỏ lọc", true).clicked() {
                filter.clear();
            }
        }
    });
}

/// Off Windows the clipboard formats cannot be probed cheaply on the UI thread: a paste that
/// brought no text may be an image, which the worker then tries to read.
fn unprobed_clipboard_image(ctx: &egui::Context) -> bool {
    !cfg!(target_os = "windows") && !ctx.input(|input| input.events.iter().any(|event| matches!(event, egui::Event::Paste(_))))
}
