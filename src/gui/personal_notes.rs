//! Personal notes in egui: the board, the page tree, the editor, the reminder popup and the
//! dialogs around them. Their state and rules are in [`crate::app_core::model::notes`].

use super::*;
use crate::app_core::model::note_board::{read_board, CardAction, CardStep, PageSearch, Told, BUSY};
use crate::app_core::model::note_editor::{label_named, task_from, EditorAsk, EditorFocus, Viewer};
use crate::app_core::model::note_files::{file_detail, FileChooser};
use crate::app_core::model::notes::{read_import_targets, Leave, Notes, IMPORT_ROWS};
use crate::app_core::model::withheld::{HIDDEN_NOT_SAVED, PIN_FIRST};
use crate::note_filter::{KeyStep, NoteFilter, NoteFlag};
use crate::note_jobs::{NoteJob, NoteJobDone};
use crate::personal_notes::{ChecklistItem, NoteAttachment, NoteColor, NoteView, PersonalNote};
use crate::store::{db_path_for_account, MessageStore};
use crate::ui_core::note_editor as words;
use crate::ui_core::note_source::SourceCard;
use crate::ui_core::note_tree::{self, page_name, Family};
use note_board::title_or_untitled;

/// What this frontend keeps besides the model.
#[derive(Default)]
pub(super) struct NotesUi {
    pub(super) data: Notes,
    /// Pictures of [`crate::app_core::model::note_editor::NoteEditor::previews`].
    previews: HashMap<String, TextureHandle>,
    menu_open: bool,
    return_focus: Option<Id>,
    image_opener: Option<Id>,
    /// Texture and opener of the image in the viewer.
    image_view: Option<(String, Id)>,
    import_opener: Option<Id>,
    chooser_opener: Option<Id>,
    /// Card being dragged to a new place on the board.
    dragging: Option<i64>,
}

/// What a "Ghi chú mới" control asked for.
enum NewNote {
    Capture { checklist: bool },
    WithImage,
}

/// Context-data key: a note is open in the editor, so message menus offer "Trích vào ghi chú
/// đang mở".
pub(super) const NOTE_OPEN_FLAG: &str = "personal_note_open";
/// Emoji per row of the page icon picker.
const PAGE_ICON_COLUMNS: usize = 8;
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
    let children = note_tree::children(notes, id);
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
        let allowed = note_tree::can_move(notes, drag.0, Some(id));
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
    if open && depth < note_tree::MAX_DEPTH {
        for child in children {
            tree_rows(ui, pal, env, child, depth + 1);
        }
    }
}

/// The page's emoji icon as a nav mark, else `fallback`.
fn page_mark<'a>(note: &'a PersonalNote, fallback: &'a str) -> controls::NavMark<'a> {
    crate::personal_notes::page_icon(&note.title).map_or(controls::NavMark::Icon(fallback), controls::NavMark::Emoji)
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

fn ui_now_ms(ctx: &egui::Context) -> u64 {
    (ctx.input(|i| i.time).max(0.0) * 1000.0) as u64
}

impl ZaloGuiApp {
    fn note_viewer(&self) -> Viewer {
        Viewer { account: self.user_uin.clone(), ready: self.is_logged_in && !self.account_switch_in_flight, locked: self.lock.locked }
    }

    fn note_reminder_request_current(&self, request: &crate::note_reminder_work::ReminderRequest) -> bool {
        request.matches(&self.user_uin, self.active_account_epoch, self.is_logged_in, self.account_switch_in_flight)
            && request.matches(&crate::account_manager::active_uin(), crate::account_manager::account_epoch(), true, false)
    }

    pub(super) fn invalidate_note_reminder_reads(&mut self) {
        self.notes_ui.data.reminders.invalidate();
    }

    fn send_note_reminder_job(&self, request: crate::note_reminder_work::ReminderRequest, job: crate::note_reminder_work::ReminderJob) -> bool {
        self.note_reminder_request_current(&request) && WORKER_TX.get()
            .is_some_and(|tx| tx.send(WorkerCmd::NoteReminder { request, job }).is_ok())
    }

    pub(super) fn poll_note_reminders(&mut self, account: &str, epoch: u64) {
        if !cfg!(windows) || self.lock.locked || !self.settings.enable_notifications
            || self.settings.tray_bubble_mode == super::TrayBubbleMode::Off { return; }
        if !self.note_reminder_request_current(&self.notes_ui.data.reminders.work.request(account, epoch)) { return; }
        let Some(request) = self.notes_ui.data.reminders.poll(account, epoch) else { return; };
        self.notes_ui.data.reminders.work.polling = self.send_note_reminder_job(request, crate::note_reminder_work::ReminderJob::Poll);
    }

    fn acknowledge_note_popup(&mut self, request: crate::note_reminder_work::ReminderRequest, claim: &crate::note_reminders::NoteReminderClaim) {
        if self.notes_ui.data.reminders.work.begin_ack(claim)
            && !self.send_note_reminder_job(request, crate::note_reminder_work::ReminderJob::Acknowledge(claim.clone())) {
            self.notes_ui.data.reminders.work.finish_ack(claim);
        }
    }

    pub(super) fn accept_note_reminder(&mut self, ctx: &egui::Context,
        request: crate::note_reminder_work::ReminderRequest, job: crate::note_reminder_work::ReminderJob,
        result: Result<crate::note_reminder_work::ReminderReply, String>) {
        use crate::note_reminder_work::{ReminderJob, ReminderReply};
        use crate::note_reminders::ReminderTarget;
        if !self.note_reminder_request_current(&request) || self.lock.locked { return; }
        let now = ctx.input(|i| i.time);
        let reminders = &mut self.notes_ui.data.reminders;
        reminders.answered(&job, now);
        let reply = match result {
            Ok(reply) => reply,
            Err(error) => { reminders.error = error; return; }
        };
        if matches!(job, ReminderJob::Open(_) | ReminderJob::OpenTask(_)) || reminders.work.activation(&request).is_none() {
            reminders.error.clear();
        }
        match reply {
            ReminderReply::Pending(pending) => {
                let may_show = self.settings.enable_notifications && self.settings.tray_bubble_mode != super::TrayBubbleMode::Off;
                for claim in self.notes_ui.data.reminders_came(&request, pending, may_show, now) {
                    self.acknowledge_note_popup(request.clone(), &claim);
                }
            }
            ReminderReply::Acknowledged(claim, _changed) => self.notes_ui.data.reminder_acknowledged(&claim),
            ReminderReply::Opened(Some(note)) => {
                if !self.notes_ui.data.reminders.waits_for(&request, ReminderTarget::Note, note.id) { return; }
                if self.notes_ui.data.board.is_hidden(&note) || self.notes_ui.data.reminders.popup_is_from(&self.locked_threads()) {
                    self.notes_ui.data.reminders.error = PIN_FIRST.into();
                    return;
                }
                if self.notes_ui.data.editor.picking.is_some() || self.notes_ui.image_view.is_some() {
                    self.notes_ui.data.reminders.error = "Hãy hoàn tất thao tác tệp hoặc đóng ảnh rồi bấm Mở ghi chú để thử lại.".into();
                    return;
                }
                if !self.flush_personal_note() {
                    self.notes_ui.data.reminders.error = "Bản nháp được giữ lại. Hãy lưu hoặc hoàn tất nội dung đang thêm, rồi bấm Mở ghi chú để thử lại.".into();
                    return;
                }
                if !self.note_reminder_request_current(&request) {
                    self.notes_ui.data.reminders.error = "Đã lưu bản nháp. Bấm Mở ghi chú để đọc lại nội dung mới nhất.".into();
                    return;
                }
                let opened = if self.notes_ui.data.editor.holds(&self.user_uin, note.id) {
                    self.nav_open_notes();
                    self.notes_ui.data.editor.open = true;
                    true
                } else {
                    let opened = self.edit_personal_note(ctx, note);
                    if opened { self.nav_open_notes(); }
                    opened
                };
                if opened {
                    self.notes_ui.data.reminder_opened();
                } else {
                    self.notes_ui.data.reminders.error = "Bản nháp được giữ lại. Hãy lưu hoặc hoàn tất nội dung đang thêm, rồi bấm Mở ghi chú để thử lại.".into();
                }
            }
            ReminderReply::OpenedTask(Some(task)) => {
                if !self.notes_ui.data.reminders.waits_for(&request, ReminderTarget::Task, task.id) { return; }
                if self.tasks_ui.data.is_hidden(&task) || self.notes_ui.data.reminders.popup_is_from(&self.locked_threads()) {
                    self.notes_ui.data.reminders.error = PIN_FIRST.into();
                    return;
                }
                if self.notes_ui.data.editor.picking.is_some() || self.notes_ui.image_view.is_some() || self.task_history_open() {
                    self.notes_ui.data.reminders.error = "Hãy hoàn tất thao tác tệp hoặc đóng ảnh rồi bấm Mở công việc để thử lại.".into();
                    return;
                }
                if !self.flush_personal_note() {
                    self.notes_ui.data.reminders.error = "Bản nháp được giữ lại. Hãy lưu hoặc bỏ thay đổi rồi bấm Mở công việc để thử lại.".into();
                    return;
                }
                if !self.note_reminder_request_current(&request) {
                    self.notes_ui.data.reminders.error = "Đã lưu bản nháp. Bấm Mở công việc để đọc lại nội dung mới nhất.".into();
                    return;
                }
                self.open_reminded_task(task);
                self.notes_ui.data.reminder_opened();
            }
            ReminderReply::OpenedTask(None) => {
                self.notes_ui.data.reminders.finish();
                self.show_toast("Công việc không còn khả dụng.");
            }
            ReminderReply::Opened(None) => {
                self.notes_ui.data.reminders.finish();
                self.show_toast("Ghi chú không còn khả dụng hoặc đã vào thùng rác.");
            }
        }
    }

    pub(super) fn render_note_reminder_popup(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let request = self.notes_ui.data.reminders.work.request(&self.user_uin, self.active_account_epoch);
        if self.note_reminder_request_current(&request) {
            self.notes_ui.data.reminders.restore_popup(&self.user_uin, self.active_account_epoch, ctx.input(|i| i.time));
        }
        let Some(mut popup) = self.notes_ui.data.reminders.popup.take() else { return; };
        if !self.note_reminder_request_current(&popup.request) || self.lock.locked
            || !self.settings.enable_notifications || self.settings.tray_bubble_mode == super::TrayBubbleMode::Off
            || self.notes_ui.data.reminders.is_over(&popup, ctx.input(|i| i.time)) { return; }
        if !self.is_parked_in_windows_tray() && self.acct.thread_data.incoming_popup.is_some() {
            popup.shown_at = ctx.input(|i| i.time);
            self.notes_ui.data.reminders.popup = Some(popup);
            return;
        }
        let is_task = popup.is_task();
        let open_label = popup.open_label();
        let simple = self.settings.tray_bubble_mode == super::TrayBubbleMode::Simple || popup.is_from(self.notes_ui.data.hidden_threads());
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
                ui.label(RichText::new(popup.heading()).role(TextRole::Label).color(pal.text_secondary));
                egui::ScrollArea::vertical().max_height(72.0).show(ui, |ui| {
                    if !self.notes_ui.data.reminders.error.is_empty() {
                        ui.label(RichText::new(&self.notes_ui.data.reminders.error).role(TextRole::Label).color(pal.danger_text));
                    }
                    if !simple || !is_task {
                        ui.label(RichText::new(popup.title(simple)).role(TextRole::Body).strong());
                    }
                    if let Some(line) = popup.preview.due_at_ms.and_then(|due| words::reminder_due_line(is_task, due, chrono::Local::now().naive_local())) {
                        ui.label(RichText::new(line).role(TextRole::Label).color(pal.text_secondary));
                    }
                    if !simple && !popup.preview.body.trim().is_empty() { ui.label(RichText::new(&popup.preview.body).role(TextRole::Label).color(pal.text_muted)); }
                });
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    let opening = self.notes_ui.data.reminders.work.opening;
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
            if vp_ctx.input(|i| i.pointer.has_pointer()) { popup.shown_at = now; }
            close |= vp_ctx.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape));
            vp_ctx.request_repaint_after(Duration::from_millis(100));
        });
        if rendered && self.notes_ui.data.reminders.work.needs_display(&popup.preview.claim) {
            self.notes_ui.data.reminders.work.displayed(&popup.preview.claim);
            self.acknowledge_note_popup(popup.request.clone(), &popup.preview.claim);
            if self.settings.play_notification_sound { crate::media::play_notification_chime(); }
        }
        if open && !self.notes_ui.data.reminders.work.opening
            && self.notes_ui.data.reminders.work.begin_activation(&popup.request, &popup.preview.claim) {
            popup.preview.title = format!("{open_label} đã nhắc");
            popup.preview.body.clear();
            if self.flush_personal_note() {
                let request = self.notes_ui.data.reminders.work.request(&self.user_uin, self.active_account_epoch);
                popup.request = request.clone();
                self.notes_ui.data.reminders.work.opening = self.send_note_reminder_job(request, popup.open_job());
                if !self.notes_ui.data.reminders.work.opening { self.notes_ui.data.reminders.error = format!("Chưa gửi được yêu cầu. Bấm {open_label} để thử lại."); }
            } else {
                self.notes_ui.data.reminders.error = format!("Bản nháp được giữ lại. Hãy lưu hoặc hoàn tất nội dung đang thêm, rồi bấm {open_label} để thử lại.");
            }
            #[cfg(windows)]
            self.restore_windows_tray(ctx);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if let Some(choice) = snooze.filter(|_| !open) {
            let told = self.notes_ui.data.reminders.snooze(&popup, choice, chrono::Local::now().naive_local());
            self.show_toast(told);
        } else if close {
            self.notes_ui.data.reminders.close();
        } else if !popup.request.permit.is_cancelled() { self.notes_ui.data.reminders.popup = Some(popup); }
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    pub(super) fn accept_resolved_local_note(&mut self, account: String, nonce: u64, relative: String, result: Result<std::path::PathBuf, String>) {
        if account != crate::account_manager::active_uin() || self.active_account_epoch != crate::account_manager::account_epoch() { return; }
        let viewer = self.note_viewer();
        let editor = &mut self.notes_ui.data.editor;
        let Some(path) = editor.file_came(&viewer, &account, nonce, &relative, result) else { return; };
        if crate::app_core::desktop::open_external_url(&path.to_string_lossy()).is_err() {
            editor.file_error = "Chưa mở được bản sao tệp. Hãy thử lại.".into();
        }
    }

    pub(super) fn accept_note_image(
        &mut self,
        ctx: &egui::Context,
        account: String,
        nonce: u64,
        relative: String,
        image: Option<image::RgbaImage>,
    ) {
        let viewer = self.note_viewer();
        let shown = self.notes_ui.data.editor.image_came(&viewer, &account, nonce, &relative, image.is_some());
        let (Some(shown), Some(image)) = (shown, image) else { return; };
        let (title, place) = (shown.title, shown.place);
        let key = format!("note-view-{account}-{nonce}");
        if self.acct.dialogs.image_viewer.as_ref().is_some_and(|viewer| viewer.tex_key != key) {
            return;
        }
        self.notes_ui.data.editor.image_current = Some(relative);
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
            placing: Placing::default(),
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
        let Some(next) = self.notes_ui.data.editor.image_beside(&self.user_uin, step) else { return; };
        if self.send_load_note_image(next) {
            self.notes_ui.image_opener = self.notes_ui.image_view.as_ref().map(|(_, focus)| *focus);
        }
    }

    /// Ask the worker for an attached image in full size.
    fn send_load_note_image(&mut self, relative: String) -> bool {
        let editor = &mut self.notes_ui.data.editor;
        let cmd = WorkerCmd::LoadNoteImage { task: false, permit: editor.image_work.permit(), account: self.user_uin.clone(), nonce: editor.nonce, relative: relative.clone() };
        let sent = WORKER_TX.get().is_some_and(|tx| tx.send(cmd).is_ok());
        if sent {
            editor.image_loading = Some(relative);
        }
        sent
    }

    fn clear_note_image(&mut self) {
        self.notes_ui.data.editor.image_loading = None;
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

    fn keep_note_previews(&mut self, ctx: &egui::Context, images: Vec<(String, image::RgbaImage)>) {
        let (account, nonce) = (&self.user_uin, self.notes_ui.data.editor.nonce);
        for (relative, image) in images {
            let texture = ctx.load_texture(format!("note-file-{account}-{nonce}-{relative}"), egui_image(&image), TextureOptions::LINEAR);
            self.notes_ui.previews.insert(relative, texture);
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
        let viewer = self.note_viewer();
        let kept = self.notes_ui.data.editor.previews_came(&viewer, &account, nonce, images, failed);
        self.keep_note_previews(ctx, kept);
    }

    pub(super) fn accept_note_attachments(
        &mut self,
        ctx: &egui::Context,
        account: String,
        nonce: u64,
        items: Vec<(NoteAttachment, Option<image::RgbaImage>)>,
        errors: Vec<String>,
    ) {
        let viewer = self.note_viewer();
        let picked = self.notes_ui.data.editor.files_picked(&viewer, &account, nonce, items, &errors, ui_now_ms(ctx));
        self.keep_note_previews(ctx, picked.previews);
        if let Some(draft) = picked.abandoned {
            self.queue_note_job(account, NoteJob::Cleanup { draft, closed_chooser: true });
        }
    }

    pub(super) fn note_live_files(&self, account: &str) -> Vec<NoteAttachment> {
        self.notes_ui.data.editor.draft(account).map(|draft| draft.note.attachments.clone()).unwrap_or_default()
    }

    pub(super) fn close_notes_for_identity_change(&mut self) {
        self.close_tasks_for_identity_change();
        self.clear_note_image();
        self.leave_page(Page::Notes);
        self.notes_ui.data.leave_account();
        self.notes_ui.return_focus = None;
    }

    pub(super) fn invalidate_notes(&mut self) {
        self.invalidate_tasks();
        self.invalidate_note_reminder_reads();
        self.notes_ui.data.board.loaded = false;
        if self.acct.profile.shared_labels.ready {
            self.notes_ui.data.board.keep_labels(&self.acct.profile.shared_labels.catalog);
        }
    }

    pub(super) fn flush_personal_note(&mut self) -> bool {
        if self.guard_pending_note_import() { return false; }
        if !self.guard_task_editor(false) || self.wipe_holds_notes() { return false; }
        self.flush_note_stickies();
        let account = self.user_uin.clone();
        let Some(draft) = self.notes_ui.data.editor.draft(&account) else {
            return true;
        };
        if draft.dirty {
            self.invalidate_note_reminder_reads();
        }
        if self.store_open_note(&account) {
            return true;
        }
        self.page = Page::Notes;
        self.show_error_toast("Chưa lưu được ghi chú. Nội dung vẫn giữ trong ngăn soạn.", Some(super::RetryAction::NoteDraft));
        false
    }

    fn store_open_note(&mut self, account: &str) -> bool {
        let store = MessageStore::open(&db_path_for_account(account));
        self.notes_ui.data.save(account, store, &crate::account_manager::accounts_dir(), chrono::Utc::now().timestamp_millis())
    }

    /// Notes and tasks of hidden conversations leave the screen until the PIN is entered. An open
    /// note is stored first; what cannot be stored stays in memory.
    fn withhold_hidden_items(&mut self) {
        let hidden = self.locked_threads();
        self.withhold_hidden_tasks(&hidden);
        let account = self.user_uin.clone();
        if !self.notes_ui.data.set_hidden(&account, &hidden) {
            return;
        }
        self.clear_note_image();
        self.notes_ui.data.close_chooser();
        if !self.local_wipe_pending && self.notes_ui.data.editor.draft(&account).is_some_and(|draft| draft.dirty) {
            self.invalidate_note_reminder_reads();
            if !self.store_open_note(&account) {
                self.show_toast(HIDDEN_NOT_SAVED);
            }
        }
        self.notes_ui.data.close_editor(&account);
    }

    pub(super) fn flush_all_personal_notes(&mut self) -> bool {
        if self.guard_pending_note_import() { return false; }
        if !self.guard_task_editor(true) || self.wipe_holds_notes() { return false; }
        if self.notes_ui.data.holds_unseen() {
            self.show_toast("Còn nội dung thêm vào ghi chú chưa lưu. Hãy đăng nhập lại đúng tài khoản, hoặc mở hội thoại đang ẩn bằng mã PIN, rồi vào trang Ghi chú và đóng ghi chú đang mở để lưu hoặc bỏ thay đổi trước khi thoát.");
            return false;
        }
        if self.notes_ui.data.editor.picking.is_some() {
            self.show_toast("Hãy hoàn tất hoặc hủy hộp chọn tệp trước khi thoát.");
            return false;
        }
        let open = |account: &str| MessageStore::open(&db_path_for_account(account));
        let success = self.notes_ui.data.editor.save_all(open, &crate::account_manager::accounts_dir(), chrono::Utc::now().timestamp_millis())
            & self.flush_note_stickies();
        if !success {
            self.show_toast(
                "Chưa thể thoát vì còn ghi chú chưa lưu. Đăng nhập đúng tài khoản và thử lưu lại.",
            );
        }
        success
    }

    pub(super) fn tick_personal_notes(&mut self, ctx: &egui::Context) {
        self.withhold_hidden_items();
        let suspended = !self.is_logged_in || self.account_switch_in_flight || self.lock.locked
            || !self.settings.enable_notifications || self.settings.tray_bubble_mode == super::TrayBubbleMode::Off;
        self.notes_ui.data.reminders.suspend(suspended);
        let kept = &self.notes_ui.data.editor.previews;
        self.notes_ui.previews.retain(|path, _| kept.contains(path));
        if (self.lock.locked || self.account_switch_in_flight || !self.is_logged_in)
            && (self.notes_ui.data.editor.media_running() || self.notes_ui.image_view.is_some()) {
            self.cancel_note_media();
        }
        if self.lock.locked && self.notes_ui.data.chooser.as_ref().is_some_and(|chooser| chooser.loading) {
            self.interrupt_note_history("Đã dừng đọc lịch sử khi khóa ứng dụng. Hãy mở khóa rồi thử lại.");
        }
        if self.account_switch_in_flight {
            self.interrupt_note_history("Đã dừng tìm tệp khi chuyển tài khoản. Hãy thử lại nếu còn ở tài khoản này.");
            return;
        }
        if self.is_logged_in && self.notes_ui.data.import.is_none() {
            if let Some((import, initial_text)) = self.notes_ui.data.recovered_import(&self.user_uin, self.page == Page::Notes) {
                self.begin_note_import(ctx, import, initial_text);
            }
        }
        let wall = chrono::Utc::now().timestamp_millis();
        if self.notes_ui.data.reminders.wake_snoozed(&self.user_uin, self.active_account_epoch, wall, ctx.input(|i| i.time)) {
            ctx.request_repaint_after(Duration::from_secs(30));
        }
        if self.notes_ui.data.import.is_some() || self.tasks_ui.data.detail.editor.is_some() { return; }
        if let Some(draft) = self.notes_ui.data.editor.draft(&self.user_uin) {
            if self.local_wipe_pending {
                ctx.request_repaint_after(Duration::from_millis(500));
            } else if draft.due(ui_now_ms(ctx)) {
                self.flush_personal_note();
            } else if draft.dirty && draft.error.is_none() {
                ctx.request_repaint_after(Duration::from_millis(
                    crate::note_draft::AUTOSAVE_DELAY_MS,
                ));
            }
        }
    }

    fn interrupt_note_history(&mut self, reason: &str) {
        self.notes_ui.data.history_work.cancel();
        if let Some(chooser) = self.notes_ui.data.chooser.as_mut() {
            chooser.interrupt(reason);
        }
    }

    pub(super) fn cancel_note_media(&mut self) {
        self.notes_ui.data.editor.stop_media();
        self.clear_note_image();
    }

    pub(super) fn suspend_note_editor_for_task(&mut self) {
        self.clear_note_image();
        self.notes_ui.data.suspend_editor();
    }

    pub(super) fn nav_open_notes(&mut self) {
        if !self.guard_task_editor(false) { return; }
        self.page = Page::Notes;
        self.notes_ui.data.board.loaded = false;
    }

    fn load_personal_notes(&mut self) {
        self.notes_ui.data.show_account(&self.user_uin);
        let board = &mut self.notes_ui.data.board;
        if board.loaded || self.account_switch_in_flight {
            return;
        }
        if self.acct.profile.shared_labels.ready {
            board.keep_labels(&self.acct.profile.shared_labels.catalog);
        }
        let store = MessageStore::open(&db_path_for_account(&self.user_uin));
        let read = store.and_then(|store| read_board(&store, &self.user_uin, board.narrow.view));
        board.came(read);
    }

    pub(super) fn edit_personal_note(&mut self, ctx: &egui::Context, note: PersonalNote) -> bool {
        let note = self.settle_sticky_of(ctx, note);
        if !self.flush_personal_note() {
            return false;
        }
        self.clear_note_image();
        self.notes_ui.data.edit(&self.user_uin, note);
        controls::pane_restore(ctx, "note");
        self.notes_ui.return_focus = ctx.memory(|m| m.focused());
        true
    }

    /// "Trích vào ghi chú đang mở": the message becomes a Zalo block at the end of the open note.
    pub(super) fn quote_message_into_note(&mut self, ctx: &egui::Context, thread: &str, message: &ChatMessage) {
        let told = match self.note_import_of(thread, message) {
            Ok(import) => self.notes_ui.data.editor.quote(import, ui_now_ms(ctx)),
            Err(error) => error.to_string(),
        };
        self.show_toast(told);
    }

    fn note_import_of(&self, thread: &str, message: &ChatMessage) -> anyhow::Result<crate::note_message::MessageImport> {
        let is_file = is_zalo_file_or_video_message(message)
            || matches!(message.kind, crate::message_model::MessageKind::Photo | crate::message_model::MessageKind::Voice);
        crate::note_message::MessageImport::new(&self.user_uin, thread, message, is_file)
    }

    pub(super) fn open_message_note(&mut self, ctx: &egui::Context, thread: &str, message: &ChatMessage) {
        if !self.is_logged_in || self.account_switch_in_flight || !self.flush_personal_note() {
            return;
        }
        match self.note_import_of(thread, message) {
            Ok(import) => {
                let initial_text = import.text.clone();
                self.begin_note_import(ctx, import, initial_text);
            }
            Err(error) => self.show_toast(error.to_string()),
        }
    }

    fn guard_pending_note_import(&mut self) -> bool {
        let holds = self.notes_ui.data.import_holds();
        if holds {
            self.page = Page::Notes;
        }
        holds
    }

    fn begin_note_import(&mut self, ctx: &egui::Context, import: crate::note_message::MessageImport, initial_text: String) {
        // Read the chooser snapshot once; searches below stay entirely in RAM.
        let targets = MessageStore::open(&db_path_for_account(&self.user_uin)).and_then(|store| read_import_targets(&store, &self.user_uin));
        self.notes_ui.import_opener = ctx.memory(|m| m.focused());
        self.notes_ui.data.show_account(&self.user_uin);
        self.notes_ui.data.begin_import(import, initial_text, targets, self.page);
        self.nav_open_notes();
    }

    fn render_note_import(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(mut pending) = self.notes_ui.data.import.take() else { return; };
        if !self.is_logged_in || self.account_switch_in_flight || pending.import.account != self.user_uin {
            self.notes_ui.data.import_recovery.retain(pending.import, pending.initial_text);
            return;
        }
        let mut open = true;
        let mut cancel = false;
        let mut target = None;
        let mut discard = false;
        let screen = ctx.content_rect();
        egui::Window::new("Thêm vào ghi chú")
            .id(Id::unique(("note_message_import", &self.user_uin, pending.nonce)))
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
                if pending.asks_discard {
                    ui.label(RichText::new("Bỏ phần nội dung vừa sửa chưa được thêm vào ghi chú?").role(TextRole::Body).color(pal.text_primary));
                    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 30.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::danger_button(ui, pal, "Bỏ thay đổi", true).clicked() { discard = true; }
                        if controls::secondary_button(ui, pal, "Tiếp tục chỉnh sửa", true).clicked() { pending.asks_discard = false; }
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
                let matches = pending.matches();
                let found = matches.len();
                let rows: Vec<PersonalNote> = matches.into_iter().take(IMPORT_ROWS).cloned().collect();
                controls::section_header(ui, pal, "Hoặc thêm vào ghi chú có sẵn", Some(found), None);
                controls::search_field(ui, pal, &mut pending.query, "Tìm tiêu đề hoặc nội dung", "Tìm ghi chú để thêm tin nhắn", ui.available_width());
                if found > IMPORT_ROWS {
                    ui.label(RichText::new(format!("Chỉ hiện {IMPORT_ROWS} kết quả đầu, hãy thu hẹp tìm kiếm.")).role(TextRole::Caption).color(pal.text_muted));
                }
                egui::ScrollArea::vertical().id_salt("note_import_results").max_height(260.0).min_scrolled_height(260.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for note in rows {
                        ui.push_id(note.id, |ui| {
                            let title = format!("{}{}", note_board::preview(&title_or_untitled(&note), 100), if note.archived { " (Lưu trữ)" } else { "" });
                            let icon = if note.archived { lucide::ARCHIVE } else { lucide::STICKY_NOTE };
                            if controls::menu_item(ui, pal, Some(icon), &title, None, true, false).on_hover_text(&note.title).clicked() {
                                target = Some(note.clone());
                            }
                        });
                    }
                });
            });
        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let leave = if discard {
            Some(Leave::Discard)
        } else if escape && pending.asks_discard {
            pending.asks_discard = false;
            None
        } else {
            (cancel || !open || escape).then_some(Leave::Close)
        };
        if let Some(leave) = leave {
            if pending.leave(leave) {
                self.notes_ui.data.end_import(&pending);
                self.page = pending.previous_page;
                if let Some(id) = self.notes_ui.import_opener.take() { ctx.memory_mut(|m| m.request_focus(id)); }
            } else {
                self.notes_ui.data.import = Some(pending);
            }
            return;
        }
        if let Some(note) = target {
            let mut note = self.settle_sticky_of(ctx, note);
            match pending.import.apply(&mut note) {
                Ok(()) => {
                    if self.edit_personal_note(ctx, note) {
                        if let Some(draft) = self.notes_ui.data.editor.drafts.get_mut(&self.user_uin) {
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
        self.notes_ui.data.import = Some(pending);
    }

    /// Ctrl+Shift+N on any screen: a new note in a floating window over the current screen,
    /// without leaving it. Closing the window returns to exactly where the user was.
    pub(super) fn render_floating_note(&mut self, root: &mut egui::Ui, pal: &ThemePalette) {
        let ctx = &root.ctx().clone();
        let note_open = self.notes_ui.data.editor.shows_note_of(&self.user_uin);
        ctx.data_mut(|data| data.insert_temp(Id::unique(NOTE_OPEN_FLAG), note_open && self.is_logged_in));
        if !self.is_logged_in || self.account_switch_in_flight || self.lock.locked {
            return;
        }
        if let Some(source) = self.notes_ui.data.editor.blocks.open_source.take() {
            self.jump_to_message_source(&source, Page::Notes);
        }
        let shortcut = self.notes_ui.data.import.is_none()
            && self.notes_ui.data.chooser.is_none()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::N));
        if shortcut {
            if let Ok(note) = PersonalNote::new(&self.user_uin) {
                if self.edit_personal_note(ctx, note) {
                    self.notes_ui.data.editor.floating = self.page != Page::Notes;
                    self.notes_ui.data.editor.focus = Some(EditorFocus::Body);
                } else {
                    self.show_toast("Hãy lưu hoặc hoàn tất ghi chú đang mở trước khi ghi nhanh ghi chú mới.");
                }
            }
        }
        self.render_note_stickies(ctx, pal);
        if self.page == Page::Notes || !self.notes_ui.data.editor.open {
            self.notes_ui.data.editor.floating = false;
            return;
        }
        if self.notes_ui.data.editor.floating {
            self.render_note_editor(root, pal);
            self.render_note_file_chooser(ctx);
        }
    }

    /// Ctrl+P "Tìm trong mọi trang": titles and block text of every page; Enter opens the note
    /// with the cursor in the block that matched.
    fn render_page_search(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let board = &mut self.notes_ui.data.board;
        let Some(search) = board.search.as_mut() else { return; };
        let hits = search.hits(&board.notes);
        let (up, down, enter, escape) = ctx.input_mut(|input| {
            (
                input.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                input.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                input.consume_key(egui::Modifiers::NONE, Key::Enter),
                input.consume_key(egui::Modifiers::NONE, Key::Escape),
            )
        });
        search.step(isize::from(down) - isize::from(up), hits.len());
        let mut chosen = enter.then_some(search.pick).filter(|at| *at < hits.len());
        let mut close = escape;
        let screen = ctx.content_rect();
        let width = 560.0_f32.min(screen.width() - 32.0);
        egui::Area::new(Id::unique("note_page_search"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(screen.center().x - width / 2.0, screen.top() + 80.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).fill(pal.bg_elevated).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(12)).show(ui, |ui| {
                    ui.set_width(width - 24.0);
                    let field = ui.add(egui::TextEdit::singleline(&mut search.query).hint_text("Tìm trong mọi trang…").desired_width(f32::INFINITY).font(role_font_weighted(TextRole::Body, Weight::Regular)));
                    if !field.has_focus() && !close {
                        field.request_focus();
                    }
                    if field.changed() {
                        search.pick = 0;
                    }
                    ui.add_space(6.0);
                    if search.query.trim().is_empty() {
                        ui.label(RichText::new("Gõ để tìm theo tiêu đề và nội dung. ↑/↓ để chọn, Enter để mở, Esc để đóng.").role(TextRole::Caption).color(pal.text_muted));
                    } else if hits.is_empty() {
                        ui.label(RichText::new("Không tìm thấy trang nào.").role(TextRole::Caption).color(pal.text_muted));
                    }
                    egui::ScrollArea::vertical().max_height(360.0).min_scrolled_height(360.0).show(ui, |ui| {
                        for (at, hit) in hits.iter().enumerate() {
                            let note = &board.notes[hit.note];
                            let title = if note.title.trim().is_empty() { "Không có tiêu đề".to_owned() } else { note_board::preview(&note.title, 70) };
                            let behind = ui.painter().add(egui::Shape::Noop);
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
                            if at == search.pick || response.hovered() {
                                ui.painter().set(behind, egui::Shape::rect_filled(response.rect, CornerRadius::same(6), pal.bg_hover.gamma_multiply(0.6)));
                            }
                            if at == search.pick && (up || down) {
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
            let note = self.notes_ui.data.board.notes[hit.note].clone();
            if self.edit_personal_note(ctx, note) {
                self.notes_ui.data.editor.focus = hit.block.map(EditorFocus::Block);
                close = true;
            } else {
                self.show_toast("Hãy lưu hoặc hoàn tất ghi chú đang mở trước khi mở trang khác.");
            }
        }
        if close {
            self.notes_ui.data.board.search = None;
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
        if !self.notes_ui.data.editor.open || !controls::pane_maximized(ctx, "note") {
            self.notes_ui.data.editor.full_page = false;
        }
        if self.notes_ui.data.editor.full_page {
            self.render_note_tree(root, pal);
        }
        self.render_note_editor(root, pal);
        let board_enabled = !self.notes_ui.data.editor.open || !controls::pane_modal(ctx);
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, Key::N)) && board_enabled {
            create = Some(NewNote::Capture { checklist: false });
        }
        if self.notes_ui.data.import.is_none() && ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, Key::P)) {
            self.notes_ui.data.board.search = Some(PageSearch::default());
        }
        self.render_page_search(ctx, pal);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(pal.bg_app).inner_margin(Margin::symmetric(20, 16)))
            .show(root, |ui| {
                ui.push_id(("notes_board", self.user_uin.clone()), |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    ui.add_enabled_ui(
                        board_enabled && self.notes_ui.data.import.is_none() && !self.account_switch_in_flight,
                        |ui| {
                            let before = self.notes_ui.data.board.narrow.clone();
                            let mut view = before.view;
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
                                        self.notes_ui.data.board.loaded = false;
                                        close(ui);
                                    }
                                });
                                if main.on_hover_text("Ghi nhanh một ghi chú (Ctrl+N, hoặc Ctrl+Shift+N ở mọi màn hình)").clicked() {
                                    create = Some(NewNote::Capture { checklist: false });
                                }
                                controls::segmented(ui, pal, &mut self.notes_ui.data.board.list, &[(false, "Lưới"), (true, "Danh sách")]);
                            };
                            let count = self.notes_ui.data.board.notes.len();
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Ghi chú").font(role_font_weighted(TextRole::Heading, Weight::SemiBold)));
                                let noun = note_board::count_text(view, count);
                                ui.label(RichText::new(noun).role(TextRole::Label).color(pal.text_muted));
                                if wide {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), &mut header_controls);
                                }
                            });
                            if !wide {
                                ui.horizontal_wrapped(&mut header_controls);
                            }
                            ui.horizontal_wrapped(|ui| {
                                if controls::segmented(ui, pal, &mut view, &note_board::VIEWS) {
                                    self.notes_ui.data.board.show_view(view);
                                }
                                let (hint, name) = note_board::search_texts(view);
                                let width = (ui.available_size_before_wrap().x - 120.0).clamp(160.0, 360.0);
                                controls::search_field(ui, pal, &mut self.notes_ui.data.board.narrow.query, hint, name, width);
                                note_filter_button(ui, pal, &mut self.notes_ui.data.board.narrow.filter);
                                if controls::icon_button(ui, pal, lucide::TAG, "Quản lý phân loại", true).clicked() {
                                    manage_labels = true;
                                }
                            });
                            let catalog = &self.acct.profile.shared_labels.catalog;
                            if !catalog.is_empty() {
                                let narrow = &mut self.notes_ui.data.board.narrow;
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                    if controls::filter_chip(ui, pal, narrow.labels.is_empty(), "Mọi nhãn", None).clicked() {
                                        narrow.labels.clear();
                                    }
                                    for label in catalog {
                                        let active = narrow.labels.contains(&label.id);
                                        let chip = controls::filter_chip(ui, pal, active, &label.name, Some(rgb(label.color)))
                                            .on_hover_text_named(format!("Lọc theo nhãn {}", label.name));
                                        if chip.clicked() {
                                            narrow.toggle_label(label.id);
                                        }
                                    }
                                });
                            }
                            if !self.notes_ui.data.board.error.is_empty() {
                                controls::notice(ui, pal, controls::Tone::Danger, &self.notes_ui.data.board.error, None);
                            }
                            if !self.notes_ui.data.cleanup.is_empty()
                                && controls::notice(ui, pal, controls::Tone::Warning, "Còn bản sao tệp chưa dọn được. Nội dung đã lưu vẫn được giữ.", Some("Thử dọn tệp lại"))
                            {
                                for draft in std::mem::take(&mut self.notes_ui.data.cleanup) {
                                    let owner = draft.note.account_id.clone();
                                    self.queue_note_job(owner, NoteJob::Cleanup { draft: Box::new(draft), closed_chooser: false });
                                }
                            }
                            if !self.notes_ui.data.editor.open
                                && self.notes_ui.data.editor.draft(&self.user_uin).is_some_and(|draft| draft.dirty)
                                && controls::notice(ui, pal, controls::Tone::Info, "Bạn có một bản nháp chưa lưu.", Some("Tiếp tục bản nháp chưa lưu"))
                            {
                                self.notes_ui.data.editor.open = true;
                                self.notes_ui.data.editor.focus = Some(EditorFocus::Title);
                            }
                            if view == NoteView::All {
                                if let Some(new) = quick_capture(ui, pal) {
                                    create = Some(new);
                                }
                            }
                            if let Some(hint) = note_board::view_hint(view) {
                                ui.label(RichText::new(hint).role(TextRole::Label).color(pal.text_secondary));
                            }
                            if before != self.notes_ui.data.board.narrow {
                                self.notes_ui.data.board.page = 0;
                            }
                            let count = self.notes_ui.data.board.cards().len();
                            let range = self.notes_ui.data.board.page_range(count);
                            if count > note_board::PAGE_SIZE {
                                let page = &mut self.notes_ui.data.board.page;
                                match controls::pager(ui, pal, range.start, range.end, count) {
                                    -1 => *page = page.saturating_sub(1),
                                    1 => *page = page.saturating_add(1),
                                    _ => {}
                                }
                            }
                            let range = self.notes_ui.data.board.page_range(count);
                            let board = &self.notes_ui.data.board;
                            let cards = board.cards();
                            let visible = &cards[range];
                            let sortable = board.sortable();
                            let now = chrono::Local::now();
                            let dragging = self.notes_ui.dragging.filter(|_| sortable);
                            let pointer = ui.input(|input| input.pointer.interact_pos());
                            let released = ui.input(|input| input.pointer.any_released());
                            let mut card_rects: Vec<(i64, Rect)> = Vec::new();
                            egui::ScrollArea::vertical()
                                .id_salt(("notes_scroll", &self.user_uin, board.page, board.narrow.query.trim().to_lowercase(), &board.narrow.labels))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    if visible.is_empty() {
                                        let (title, hint) = note_board::empty_texts(view);
                                        controls::empty_state(ui, pal, lucide::STICKY_NOTE, title, hint);
                                    }
                                    let (width, columns) = note_board::columns(ui.available_width(), board.list);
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
                                            ui.spacing_mut().item_spacing = Vec2::splat(note_board::CARD_GAP);
                                            ui.columns(columns, |uis| {
                                                for (column, ui) in uis.iter_mut().enumerate() {
                                                    for note in group.iter().skip(column).step_by(columns) {
                                                        let is_dragged = dragging.is_some() && dragging == note.id;
                                                        let last_rect = note.id.and_then(|id| ui.data(|data| data.get_temp::<Rect>(Id::unique(("note_card_rect", id)))));
                                                        let drop_target = dragging.is_some() && !is_dragged
                                                            && dragging.and_then(|id| board.is_pinned(id)) == Some(note.pinned)
                                                            && pointer.zip(last_rect).is_some_and(|(at, rect)| rect.contains(at));
                                                        let card = NoteCard {
                                                            note,
                                                            labels: &self.acct.profile.shared_labels.catalog,
                                                            threads: &self.acct.thread_data.threads,
                                                            reminder: board.reminder_text(note),
                                                            account: &self.user_uin,
                                                            view,
                                                            edited: crate::note_filter::edited_caption(note.updated_at_ms, now),
                                                            sortable,
                                                            dragging: is_dragged,
                                                            drop_target,
                                                            subpages: note.id.map_or(0, |id| note_tree::children(&board.notes, id).len()),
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
            if let Some(job) = self.notes_ui.data.board.drop_on(dragged, target) {
                self.queue_note_job(self.user_uin.clone(), job);
            }
        }
        if ctx.input(|input| input.pointer.any_released()) {
            self.notes_ui.dragging = None;
        }
        if let Some((action, note)) = card_action {
            match action {
                CardAction::Move(step) => self.move_note_by_key(&note, step, columns_seen.unwrap_or(1)),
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
                        self.notes_ui.data.editor.focus = Some(if checklist { EditorFocus::Todo(0) } else { EditorFocus::Body });
                    }
                }
            }
            Some(NewNote::WithImage) => {
                if let Ok(note) = PersonalNote::new(&self.user_uin) {
                    if self.edit_personal_note(ctx, note) {
                        self.pick_note_files(attachments::PickMode::Images, "Không thể mở hộp chọn ảnh. Hãy thử lại.");
                    }
                }
            }
            None => {
                if let Some(note) = selected.filter(|note| self.note_free(note.id)) {
                    self.edit_personal_note(ctx, note);
                }
            }
        }
        self.render_note_import(ctx, pal);
        self.render_note_file_chooser(ctx);
    }

    /// Open the file dialog for the open note, or say `failure` in the editor.
    fn pick_note_files(&mut self, mode: attachments::PickMode, failure: &str) {
        let editor = &mut self.notes_ui.data.editor;
        let (account, nonce) = (self.user_uin.clone(), editor.nonce);
        let cmd = WorkerCmd::PickNoteAttachments { task: false, account: account.clone(), nonce, mode, paths: None, clipboard_image: false };
        if WORKER_TX.get().is_some_and(|tx| tx.send(cmd).is_ok()) {
            editor.picking = Some((account, nonce));
            editor.file_error.clear();
        } else {
            editor.file_error = failure.into();
        }
    }

    /// Page tree left of a full page: back to the board, new page, pinned pages and every page
    /// with its subpages.
    fn render_note_tree(&mut self, root: &mut egui::Ui, pal: &ThemePalette) {
        let ctx = &root.ctx().clone();
        let current = self.notes_ui.data.editor.draft(&self.user_uin).and_then(|draft| draft.note.id);
        let board = &mut self.notes_ui.data.board;
        let notes = &board.notes;
        let mut env = TreeEnv { notes, current, folded: &mut board.folded, action: None };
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
                    let quick = controls::NavItem { mark: controls::NavMark::Icon(lucide::PENCIL), text: "Ghi nhanh", count: None, alert: false };
                    if controls::nav_item(ui, pal, &quick, false).on_hover_text("Ghi chú mới (Ctrl+N)").clicked() {
                        env.action = Some(TreeAction::Quick);
                    }
                    for (title, icon, rows) in [("Gần đây", lucide::HISTORY, note_tree::recent(notes)), ("Có nhắc lịch", lucide::BELL, note_tree::reminded(notes))] {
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
                            let item = controls::NavItem { mark: controls::NavMark::Icon(lucide::PIN), text: &title_or_untitled(note), count: None, alert: false };
                            if controls::nav_item(ui, pal, &item, note.id == current).clicked() {
                                env.action = Some(TreeAction::Open(Box::new(note.clone())));
                            }
                        }
                        ui.add_space(6.0);
                    }
                    let top = ui.scope(|ui| controls::section_header(ui, pal, "Trang của tôi", None, None)).response.rect;
                    if let Some(drag) = egui::DragAndDrop::payload::<PageDrag>(ui.ctx()) {
                        if note_tree::can_move(notes, drag.0, None) && ui.rect_contains_pointer(top) {
                            ui.painter().rect_stroke(top, CornerRadius::same(6), Stroke::new(1.5_f32, pal.primary), egui::StrokeKind::Middle);
                            if ui.input(|input| input.pointer.any_released()) {
                                env.action = Some(TreeAction::Reparent(drag.0, None));
                                egui::DragAndDrop::clear_payload(ui.ctx());
                            }
                        }
                    }
                    let roots = note_tree::roots(notes);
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
                if self.note_free(note.id) {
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
                        self.notes_ui.data.editor.focus = Some(EditorFocus::Body);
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
                self.notes_ui.data.editor.full_page = false;
                controls::pane_float(ctx, "note");
            }
            Some(TreeAction::Reparent(id, parent)) => {
                let step = self.notes_ui.data.move_page(&self.user_uin, id, parent, ui_now_ms(ctx), chrono::Utc::now().timestamp_millis());
                self.apply_card_step(step);
            }
            None => {}
        }
    }

    /// Queue a personal-note write for `account` on the store writer. The outcome comes back
    /// as [`GuiEvent::NoteJobDone`]; a job that never runs comes back as a failure.
    fn queue_note_job(&self, account: String, job: NoteJob) {
        let origin = self.stamp();
        let db = db_path_for_account(&account);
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

    /// Whether no write to this note is on its way; shows a toast if one is.
    fn note_free(&mut self, note_id: Option<i64>) -> bool {
        let free = self.notes_ui.data.board.is_free(note_id);
        if !free {
            self.show_toast_kind(BUSY, super::toast::ToastKind::Warning);
        }
        free
    }

    /// Queue the write behind a card button, or say why there is none.
    fn apply_card_step(&mut self, step: CardStep) {
        match step {
            CardStep::Nothing => {}
            CardStep::Say(text) => self.show_toast(text),
            CardStep::Warn(text) => self.show_toast_kind(text, super::toast::ToastKind::Warning),
            CardStep::Write(job) => {
                self.invalidate_note_reminder_reads();
                self.queue_note_job(self.user_uin.clone(), job);
            }
        }
    }

    /// Apply a [`GuiEvent::NoteJobDone`]. File copies left to clean are kept whichever account
    /// is open.
    pub(super) fn apply_note_job(&mut self, origin: &crate::account_manager::AccountStamp, done: NoteJobDone) {
        let current = crate::store_reads::applies(origin, &self.user_uin, self.active_account_epoch);
        match self.notes_ui.data.job_came(done, current) {
            Told::Nothing => {}
            Told::Done(text) => self.show_toast(text),
            Told::Undoable { text, before, after_revision } => self.show_toast_with_undo(text, super::UndoAction::RevertNote { before, after_revision }),
            Told::Failed(text) => self.show_error_toast(text, None),
        }
    }

    /// Khôi phục / Bỏ lưu trữ straight from a card; Xóa vĩnh viễn asks first.
    fn note_card_action(&mut self, action: CardAction, note: PersonalNote) {
        let step = self.notes_ui.data.card_action(&self.user_uin, action, note, chrono::Utc::now().timestamp_millis());
        self.apply_card_step(step);
    }

    /// "Hoàn tác" of a card action: put the note back exactly as it was, reminder included,
    /// unless it changed again since.
    pub(super) fn undo_note_change(&mut self, before: PersonalNote, after_revision: i64) {
        if before.account_id != self.user_uin || self.account_switch_in_flight {
            self.show_toast_kind("Không thể hoàn tác sau khi đổi tài khoản.", super::toast::ToastKind::Warning);
            return;
        }
        let step = self.notes_ui.data.undo(before, after_revision, chrono::Utc::now().timestamp_millis());
        self.apply_card_step(step);
    }

    /// "+ Thêm nhãn" in the editor: reuse a label of that name (any case) or create it in the
    /// shared catalog, then attach it to the open note.
    fn attach_new_label(&mut self, account: &str, name: &str, now_ms: u64) {
        let mut id = label_named(&self.acct.profile.shared_labels.catalog, name);
        if id.is_none() {
            let color = crate::labels::DEFAULT_LABELS[self.acct.profile.shared_labels.catalog.len() % crate::labels::DEFAULT_LABELS.len()].1;
            let created = name.trim().to_owned();
            if self.change_labels(move |labels| labels.create(&created, color).map(|_| ())) {
                id = label_named(&self.acct.profile.shared_labels.catalog, name);
            }
        }
        if let Some(id) = id {
            self.notes_ui.data.editor.attach_label(account, id, now_ms);
        }
    }

    /// Alt+arrow on a focused card.
    fn move_note_by_key(&mut self, note: &PersonalNote, step: KeyStep, columns: usize) {
        let Some((job, place)) = note.id.and_then(|id| self.notes_ui.data.board.move_by_key(id, step, columns)) else { return; };
        self.queue_note_job(self.user_uin.clone(), job);
        self.show_toast(format!("Đã chuyển ghi chú tới vị trí {place}."));
    }

    /// "Xóa vĩnh viễn ghi chú này?" for a card in the trash.
    fn render_board_delete(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(note) = self.notes_ui.data.board.delete_ask.as_ref() else { return; };
        let body = note_board::delete_question(note);
        let spec = controls::Confirm { title: "Xóa vĩnh viễn ghi chú này?", body: &body, confirm: "Xóa vĩnh viễn", cancel: "Hủy", danger: true, enabled: true, alternate: None };
        match controls::confirm_dialog(ctx, pal, Id::unique(("note_board_delete", note.id)), &spec) {
            Some(true) => {
                let step = self.notes_ui.data.board.delete_forever();
                self.apply_card_step(step);
            }
            Some(false) => self.notes_ui.data.board.delete_ask = None,
            None => {}
        }
    }

    /// "Tạo công việc từ ghi chú": store the note, then open a new task with its title, text,
    /// checklist, labels and source in the task pane.
    fn note_to_task(&mut self, account: &str) {
        let Some(task) = self.notes_ui.data.editor.draft(account).map(|draft| task_from(&draft.note)) else { return; };
        if !self.flush_personal_note() {
            return;
        }
        match task {
            Ok(task) => {
                self.notes_ui.data.drop_draft(account);
                self.install_task_editor(crate::task_editor::TaskEditor::new_import(task));
                self.show_toast("Đã mở công việc mới từ ghi chú. Bấm Tạo công việc để lưu; tệp đính kèm không được chép sang.");
            }
            Err(error) => self.show_toast(error.to_string()),
        }
    }

    fn handle_note_file_input(&mut self, ctx: &egui::Context) {
        if self.notes_ui.data.editor.picking.is_some()
            || !self.is_logged_in
            || !self
                .notes_ui
                .data
                .editor
                .draft(&self.user_uin)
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
        let nonce = self.notes_ui.data.editor.nonce;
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
            self.notes_ui.data.editor.picking = Some((self.user_uin.clone(), nonce));
            self.notes_ui.data.editor.images_into_text = Some(nonce);
            self.notes_ui.data.editor.file_error.clear();
            if paste {
                ctx.input_mut(|i| {
                    i.events
                        .retain(|event| !matches!(event, egui::Event::Paste(_)))
                });
            } else {
                ctx.input_mut(|i| i.raw.dropped_files.clear());
            }
        } else {
            self.notes_ui.data.editor.file_error = "Chưa thêm được tệp vào ghi chú. Hãy thử lại.".into();
        }
    }

    pub(super) fn task_history_open(&self) -> bool {
        self.notes_ui.data.chooses_for_task()
    }

    pub(super) fn open_task_history(&mut self, nonce: u64, opener: Id) {
        self.open_file_chooser(true, nonce, opener);
    }

    pub(super) fn close_task_history(&mut self) {
        if self.task_history_open() {
            self.notes_ui.data.close_chooser();
        }
    }

    fn open_file_chooser(&mut self, task: bool, nonce: u64, opener: Id) {
        let mut chooser = FileChooser::new(task, &self.user_uin, nonce);
        self.start_note_history(&mut chooser, self.note_history_catalog());
        self.notes_ui.chooser_opener = Some(opener);
        self.notes_ui.data.chooser = Some(chooser);
    }

    fn start_note_history(&mut self, chooser: &mut FileChooser, job: crate::note_history::HistoryJob) {
        let request = self.notes_ui.data.history_work.begin(&chooser.account, chooser.nonce);
        let sent = WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::NoteHistory { request, job: job.clone() }).is_ok());
        chooser.started(job, sent);
    }

    /// Whether the editor the chooser belongs to is still on screen.
    fn file_chooser_current(&self, chooser: &FileChooser) -> bool {
        if chooser.task {
            self.task_image_current(&chooser.account, chooser.nonce)
        } else {
            !self.lock.locked && self.notes_ui.data.editor.is_current(&self.note_viewer(), &chooser.account, chooser.nonce)
        }
    }

    pub(super) fn accept_note_history(&mut self, ctx: &egui::Context,
        request: crate::note_history::HistoryRequest,
        result: Result<crate::note_history::HistoryReply, String>) {
        if !self.notes_ui.data.accepts_history(&request, &self.user_uin) { return; }
        let Some(mut chooser) = self.notes_ui.data.chooser.take() else { return; };
        if !self.file_chooser_current(&chooser) {
            self.notes_ui.data.chooser = Some(chooser);
            return;
        }
        self.notes_ui.data.history_work.cancel();
        if let Some(selection) = chooser.came(result) {
            let threads = &self.acct.thread_data.threads;
            let attached = if chooser.task {
                selection.validate_live(&self.user_uin, chooser.nonce, threads).and_then(|import| {
                    let editor = self.tasks_ui.data.detail.editor.as_mut().ok_or_else(|| anyhow::anyhow!("Không còn bản nháp công việc."))?;
                    editor.add_attachment(NoteAttachment::Conversation { source: import.source }).map(|_| ())
                })
            } else {
                self.notes_ui.data.attach_history(&self.user_uin, chooser.nonce, selection, threads, ui_now_ms(ctx))
            };
            match attached {
                Ok(()) => {
                    ctx.request_repaint_after(Duration::from_millis(crate::note_draft::AUTOSAVE_DELAY_MS));
                    self.return_from_file_chooser(ctx);
                    return;
                }
                Err(error) => chooser.error = error.to_string(),
            }
        }
        self.notes_ui.data.chooser = Some(chooser);
    }

    fn return_from_file_chooser(&mut self, ctx: &egui::Context) {
        if let Some(opener) = self.notes_ui.chooser_opener.take() {
            ctx.memory_mut(|m| m.request_focus(opener));
        }
    }

    fn note_history_catalog(&self) -> crate::note_history::HistoryJob {
        crate::note_history::HistoryJob::Catalog {
            loaded: self.acct.thread_data.threads.iter().map(|thread| (thread.id.clone(), thread.name.clone())).collect(),
            locked: self.locked_threads(),
        }
    }

    pub(super) fn render_note_file_chooser(&mut self, ctx: &egui::Context) {
        let Some(mut chooser) = self.notes_ui.data.chooser.take() else { return; };
        if !self.file_chooser_current(&chooser) {
            self.notes_ui.data.history_work.cancel();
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
                            job = chooser.reload(self.note_history_catalog());
                        }
                    });
                });
                if !chooser.error.is_empty() {
                    let retry = chooser.retry().cloned();
                    if controls::notice(ui, pal, controls::Tone::Danger, &chooser.error, retry.is_some().then_some("Thử lại")) { job = retry; }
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
                                let found = chooser.matching_threads().len();
                                if found == 0 && !chooser.loading {
                                    ui.label(RichText::new("Chưa có hội thoại phù hợp. Hãy đồng bộ hoặc đổi từ tìm kiếm.").role(TextRole::Label).color(pal.text_muted));
                                }
                                let range = note_file_chooser_page(ui, pal, &mut chooser.page, found);
                                let matches = chooser.matching_threads();
                                let rows: Vec<(String, String)> = matches[range].iter().map(|row| (*row).clone()).collect();
                                egui::ScrollArea::vertical().id_salt("note_conversation_results").auto_shrink([false, false]).show(ui, |ui| {
                                    for (id, name) in &rows {
                                        ui.push_id(id, |ui| {
                                            let active = chooser.thread.as_deref() == Some(id.as_str());
                                            if chooser_row(ui, pal, Some(name), name, None, active, !chooser.loading).clicked() && !active {
                                                cancel_request = true;
                                                job = chooser.choose_thread(id);
                                            }
                                        });
                                    }
                                });
                            });
                        });
                        ui.add(egui::Separator::default().vertical());
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width());
                            if chooser.thread.is_none() {
                                controls::empty_state(ui, pal, lucide::FOLDER_OPEN, "Chọn một hội thoại", "Tệp trong hội thoại đó sẽ hiện ở đây.");
                                return;
                            }
                            let width = ui.available_width();
                            let search = controls::search_field(ui, pal, &mut chooser.file_query, "Tìm tên tệp", "Tìm tên tệp hội thoại", width);
                            if chooser.focus { search.request_focus(); chooser.focus = false; }
                            if search.changed() {
                                cancel_request = true;
                                job = chooser.file_query_changed();
                            }
                            if search.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
                                job = chooser.search_files();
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
                                        let detail = file_detail(file);
                                        let kind = crate::ui_core::file_kind::file_kind(&file.source.display_name, false);
                                        let active = chooser.selected == Some(index);
                                        let row = chooser_row(ui, pal, None, &file.source.display_name, Some((&kind, &detail)), active, !chooser.loading);
                                        if row.clicked() { chooser.selected = Some(index); }
                                        if row.double_clicked() { job = chooser.attach(index); }
                                    });
                                }
                                if page.next.is_some() && controls::text_button(ui, pal, None, "Tìm tiếp phần cũ hơn", !chooser.loading).clicked() {
                                    job = chooser.older_files();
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
                            job = chooser.selected.and_then(|index| chooser.attach(index));
                        }
                        if controls::secondary_button(ui, pal, "Hủy", true).clicked() { close = true; }
                    });
                });
            });
        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if close || escape {
            self.notes_ui.data.history_work.cancel();
            self.return_from_file_chooser(ctx);
            return;
        }
        if cancel_request {
            self.notes_ui.data.history_work.cancel();
        }
        if let Some(job) = job { self.start_note_history(&mut chooser, job); }
        self.notes_ui.data.chooser = Some(chooser);
    }

    fn render_note_editor(&mut self, root: &mut egui::Ui, pal: &ThemePalette) {
        let ctx = &root.ctx().clone();
        if !self.notes_ui.data.editor.open || self.account_switch_in_flight || self.notes_ui.data.import.is_some() || self.notes_ui.data.chooser.is_some() {
            return;
        }
        if let Some((key, focus)) = self.notes_ui.image_view.clone() {
            if self
                .acct.dialogs.image_viewer
                .as_ref()
                .is_some_and(|viewer| viewer.tex_key == key)
            {
                let step = ctx.input(|input| if input.key_pressed(Key::ArrowLeft) { -1 } else if input.key_pressed(Key::ArrowRight) { 1 } else { 0 });
                if step != 0 && self.notes_ui.data.editor.image_loading.is_none() {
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
        if let Some(name) = self.notes_ui.data.editor.pending_label.take() {
            self.attach_new_label(&account, &name, ui_now_ms(ctx));
        }
        let Some(mut draft) = self.notes_ui.data.editor.drafts.remove(&account) else {
            return;
        };
        let editor = &mut self.notes_ui.data.editor;
        if let Some(paths) = editor.previews_to_load(&draft) {
            let cmd = WorkerCmd::LoadNotePreviews { task: false, permit: editor.image_work.permit(), account: account.clone(), nonce: editor.nonce, paths };
            if !WORKER_TX.get().is_some_and(|tx| tx.send(cmd).is_ok()) {
                editor.previews_not_sent();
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
        let title_id = Id::unique(("note_title", &account, self.notes_ui.data.editor.nonce));
        let nonce = self.notes_ui.data.editor.nonce;
        let tint = note_paper(pal, draft.note.color).map(|(paper, _)| with_alpha(paper, 235));
        let window_title = title_or_untitled(&draft.note);
        let full_page = self.notes_ui.data.editor.full_page;
        let page_action = if full_page {
            Some((lucide::MINIMIZE_2, "Mở thành cửa sổ nổi"))
        } else if self.page == Page::Notes {
            Some((lucide::FILE_TEXT, "Toàn trang · cây trang và mục lục"))
        } else {
            None
        };
        let spec = controls::PaneSpec { kind: "note", icon: lucide::STICKY_NOTE, title: &window_title, width: 600.0, max_content: 760.0, tint, default_pinned: false, action: page_action };
        let family = Family::of(&self.notes_ui.data.board.notes, draft.note.id, draft.note.parent_id);
        let mut open_note: Option<PersonalNote> = None;
        let mut new_child = false;
        let toc = if full_page && ctx.content_rect().width() >= TOC_MIN_SCREEN { note_tree::outline(&draft.note) } else { Vec::new() };
        let pane = controls::detail_pane(root, pal, Id::unique(("note_editor", &account, nonce)), &spec, |ui| {
            let trashed = draft.note.deleted_at_ms.is_some();
            let live = !trashed;
            ui.horizontal(|ui| {
                let color = if draft.error.is_some() { pal.danger_text } else { pal.text_muted };
                ui.label(RichText::new(words::save_status(&draft)).role(TextRole::Caption).color(color));
                if draft.error.is_some() && controls::text_button(ui, pal, None, "Thử lưu lại", true).clicked() {
                    retry = true;
                }
            });
            if trashed {
                controls::notice(ui, pal, controls::Tone::Info, "Ghi chú đang ở thùng rác. Khôi phục để sửa tiếp.", None);
            }
            if self.notes_ui.data.editor.picking.as_ref().is_some_and(|(owner, picked)| owner == &account && *picked == nonce) {
                ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang chọn hoặc sao chép tệp…").role(TextRole::Label).color(pal.text_secondary)); });
            }
            if self.notes_ui.data.editor.previews_loading {
                ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang tải ảnh xem trước…").role(TextRole::Label).color(pal.text_secondary)); });
            }
            if self.notes_ui.data.editor.image_loading.is_some() {
                ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang mở ảnh…").role(TextRole::Label).color(pal.text_secondary)); });
            }
            if !self.notes_ui.data.editor.file_error.is_empty() {
                controls::notice(ui, pal, controls::Tone::Danger, &self.notes_ui.data.editor.file_error, None);
            }
            if !self.notes_ui.data.editor.preview_error.is_empty() {
                controls::notice(ui, pal, controls::Tone::Danger, &self.notes_ui.data.editor.preview_error, None);
            }
            if let Some(warning) = draft.cleanup_warning.clone() {
                if controls::notice(ui, pal, controls::Tone::Warning, &warning, Some("Thử dọn tệp lại")) {
                    let store = MessageStore::open(&db_path_for_account(&account));
                    self.notes_ui.data.editor.clean_files(&mut draft, store, &crate::account_manager::accounts_dir());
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
                                let name = title_or_untitled(ancestor);
                                if controls::text_button(ui, pal, None, &note_board::preview(&name, 32), true).on_hover_text("Mở trang cha").clicked() {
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
                            if self.notes_ui.data.editor.focus == Some(EditorFocus::Title) {
                                response.request_focus();
                                self.notes_ui.data.editor.focus = None;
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
                        self.notes_ui.data.editor.focus_blocks(&blocks);
                        self.notes_ui.data.editor.list_images(&draft.note);
                        ui.scope(|ui| {
                            ui.set_max_width(ui.available_width());
                            super::note_block_editor::block_editor(ui, pal, &mut blocks, &mut self.notes_ui.data.editor.blocks, &self.notes_ui.previews, Id::unique(("note_blocks", nonce)));
                        });
                        let untouched = original.is_empty() && blocks.len() == 1 && blocks[0] == crate::note_blocks::NoteBlock::default();
                        if blocks != original && !untouched {
                            draft.note.set_blocks(blocks);
                        }
                        if !family.children.is_empty() || draft.note.id.is_some() {
                            controls::section_header(ui, pal, "Trang con", (!family.children.is_empty()).then_some(family.children.len()), None);
                            for child in &family.children {
                                let item = controls::NavItem { mark: controls::NavMark::Icon(lucide::FILE_TEXT), text: &title_or_untitled(child), count: None, alert: false };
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
                                    let text = format!("{} · {}", note_board::reminder_time(reminder.due_at_ms), note_board::repeat_name(reminder.repeat));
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
                                ui.label(RichText::new(format!("Chỉ hiện tối đa {} ảnh xem trước. Bấm từng ảnh để xem lớn.", crate::note_image::MAX_PREVIEWS)).role(TextRole::Caption).color(pal.text_muted));
                            }
                            if self.notes_ui.data.editor.can_retry_previews(&draft.note) && controls::text_button(ui, pal, Some(lucide::REFRESH), "Tải lại ảnh xem trước", !self.notes_ui.data.editor.previews_loading).clicked() {
                                self.notes_ui.data.editor.retry_previews();
                            }
                        }
                        let mut remove_attachment = None;
                        let mut open_file = None;
                        let mut view_image = self.notes_ui.data.editor.blocks.open_image.take().map(|relative| {
                            let opener = Id::unique(("note_image_block", nonce, &relative));
                            (relative, opener)
                        });
                        let mut add_file = false;
                        let count = draft.note.attachments.len();
                        if count > 0 {
                            let previews = &self.notes_ui.previews;
                            let files = &draft.note.attachments;
                            let can_add = self.notes_ui.data.editor.picking.is_none();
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
                                            let kind = crate::ui_core::file_kind::file_kind(&source.display_name, false);
                                            let tile = controls::FileTile { kind: &kind, name: &source.display_name, detail: "Tệp trong hội thoại · Mở", texture: None };
                                            let response = controls::file_tile(ui, pal, width, &tile, true);
                                            if response.open { source_to_open = Some(source.clone()); }
                                            response
                                        }
                                        NoteAttachment::LocalCopy { relative_path, display_name, is_image } => {
                                            let kind = crate::ui_core::file_kind::file_kind(display_name, *is_image);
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
                            self.pick_note_files(attachments::PickMode::Files, "Không thể mở hộp chọn tệp. Hãy thử lại.");
                        }
                        if let Some(relative) = open_file.filter(|_| self.notes_ui.data.editor.file_loading.is_none()) {
                            if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::ResolveNoteFile { task: false, permit: self.notes_ui.data.editor.image_work.permit(), account: account.clone(), nonce, relative: relative.clone() }).is_ok()) {
                                self.notes_ui.data.editor.file_loading = Some(relative);
                            } else { self.notes_ui.data.editor.file_error = "Chưa gửi được yêu cầu mở tệp. Hãy thử lại.".into(); }
                        }
                        if let Some((relative, opener)) = view_image.filter(|_| self.notes_ui.data.editor.image_loading.is_none()) {
                            if self.send_load_note_image(relative) {
                                self.notes_ui.image_opener = Some(opener);
                                self.notes_ui.data.editor.file_error.clear();
                            } else {
                                self.notes_ui.data.editor.file_error = "Chưa mở được ảnh. Hãy thử lại.".into();
                            }
                        }
                        if let Some(source) = draft.note.source.clone() {
                            controls::section_header(ui, pal, "Tin gốc", None, None);
                            if source_card(ui, pal, &self.acct.thread_data.threads, &source, None) {
                                source_to_open = Some(source);
                            }
                        }
                        if let Some(index) = remove_attachment {
                            self.notes_ui.data.editor.remove_attachment(&mut draft.note, index);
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
            let (edited_text, footer_text) = words::footer_texts(&draft.note, chrono::Local::now());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let reminder = controls::icon_popover(ui, pal, lucide::BELL, "Nhắc lịch", draft.note.reminder.is_some(), live, |ui| {
                    ui.vertical(|ui| {
                    use crate::personal_notes::NoteRepeat;
                    let form = self.notes_ui.data.editor.reminder_form(&draft.note);
                    ui.set_max_width(320.0_f32.min(ui.available_width()));
                    ui.label(RichText::new("Nhắc lúc").role(TextRole::Label).color(pal.text_muted));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        for (label, value) in words::reminder_picks(chrono::Local::now().naive_local()) {
                            if controls::filter_chip(ui, pal, form.input.trim() == value, label, None).clicked() {
                                form.input = value;
                                form.error.clear();
                            }
                        }
                    });
                    if ui.add(egui::TextEdit::singleline(&mut form.input).desired_width(ui.available_width())
                        .hint_text(words::REMINDER_EXAMPLES)).named("Thời gian nhắc ghi chú").changed() {
                        form.error.clear();
                    }
                    ui.label(RichText::new(format!("Gõ được {} · Giờ địa phương", words::REMINDER_EXAMPLES)).role(TextRole::Caption).color(pal.text_muted));
                    ui.label(RichText::new("Lặp lại").role(TextRole::Label).color(pal.text_muted));
                    controls::segmented(ui, pal, &mut form.repeat, &[NoteRepeat::Once, NoteRepeat::Daily, NoteRepeat::Weekly].map(|repeat| (repeat, note_board::repeat_name(repeat))));
                    ui.label(RichText::new(words::REMINDER_SCOPE).role(TextRole::Caption).color(pal.text_muted));
                    if !self.notes_ui.data.reminders.error.is_empty() {
                        ui.label(RichText::new(&self.notes_ui.data.reminders.error).role(TextRole::Label).color(pal.danger_text));
                    }
                    if !form.error.is_empty() { ui.label(RichText::new(&form.error).role(TextRole::Label).color(pal.danger_text)); }
                    ui.horizontal(|ui| {
                        if controls::text_button(ui, pal, None, "Hủy lịch", draft.note.reminder.is_some()).clicked() {
                            draft.note.reminder = None;
                            form.error.clear();
                            egui::Popup::close_all(ui.ctx());
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if controls::primary_button(ui, pal, "Áp dụng", true).clicked() {
                                if let Some(reminder) = form.apply(chrono::Utc::now().timestamp_millis()) {
                                    draft.note.reminder = Some(reminder);
                                    egui::Popup::close_all(ui.ctx());
                                }
                            }
                            if controls::secondary_button(ui, pal, "Hủy", true).clicked() {
                                form.error.clear();
                                egui::Popup::close_all(ui.ctx());
                            }
                        });
                    });
                    });
                });
                menu_open |= reminder.open;
                let catalog = &self.acct.profile.shared_labels.catalog;
                let label_ids = &mut draft.note.label_ids;
                let new_label = &mut self.notes_ui.data.editor.new_label;
                let pending_label = &mut self.notes_ui.data.editor.pending_label;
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
                    self.notes_ui.data.editor.add_todo(&mut draft.note);
                }
                let colors = controls::icon_popover(ui, pal, lucide::PALETTE, "Màu nền", draft.note.color != NoteColor::Default, live, |ui| {
                    note_color_swatches(ui, pal, &mut draft.note.color);
                });
                menu_open |= colors.open;
                let files_enabled = live && self.notes_ui.data.editor.picking.is_none();
                for (icon, label, mode) in [(lucide::IMAGE, "Thêm ảnh", attachments::PickMode::Images), (lucide::PAPERCLIP, "Đính kèm tệp", attachments::PickMode::Files)] {
                    if controls::icon_button(ui, pal, icon, label, files_enabled).clicked() {
                        self.pick_note_files(mode, "Không thể mở hộp chọn tệp. Hãy thử lại.");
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
                            self.notes_ui.data.editor.ask = Some(EditorAsk::DeleteForever);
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
                        self.notes_ui.data.editor.ask = Some(EditorAsk::Discard);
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
                self.notes_ui.data.editor.full_page = false;
                controls::pane_float(ctx, "note");
            } else {
                self.notes_ui.data.editor.full_page = true;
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
                    for heading in &toc {
                        ui.horizontal(|ui| {
                            ui.add_space(f32::from(heading.level.saturating_sub(1)) * 12.0);
                            let label = egui::Label::new(RichText::new(note_board::preview(&heading.text, 40)).role(TextRole::Label).color(pal.text_secondary)).sense(Sense::click()).truncate();
                            if ui.add(label).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                self.notes_ui.data.editor.blocks.scroll_to = Some(heading.block);
                            }
                        });
                    }
                });
        }
        if new_child {
            if let (Some(parent), Ok(mut child)) = (draft.note.id, PersonalNote::new(&account)) {
                child.parent_id = Some(parent);
                child.color = draft.note.color;
                child.inherited = draft.note.sources().cloned().collect();
                open_note = Some(child);
            }
        }
        if let Some(ask) = self.notes_ui.data.editor.ask {
            let (title, body, confirm, cancel) = match ask {
                EditorAsk::Discard => ("Bỏ mọi thay đổi chưa lưu?", words::discard_question(&draft.note), "Bỏ thay đổi", "Tiếp tục sửa"),
                EditorAsk::DeleteForever => ("Xóa vĩnh viễn ghi chú này?", note_board::delete_question(&draft.note), "Xóa vĩnh viễn", "Hủy"),
            };
            let spec = controls::Confirm { title, body: &body, confirm, cancel, danger: true, enabled: true, alternate: None };
            match controls::confirm_dialog(ctx, pal, Id::unique(("note_confirm", nonce)), &spec) {
                Some(true) => {
                    discard = ask == EditorAsk::Discard;
                    delete = ask == EditorAsk::DeleteForever;
                }
                Some(false) => self.notes_ui.data.editor.ask = None,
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
        self.notes_ui.data.editor.drafts.insert(account.clone(), draft);
        if let Some(note) = open_note {
            if self.note_free(note.id) {
                self.edit_personal_note(ctx, note);
            }
            return;
        }
        if let Some(opener) = choose_conversation_file {
            self.open_file_chooser(false, nonce, opener);
            return;
        }
        if make_task {
            self.note_to_task(&account);
            return;
        }
        if pin_desktop && self.flush_personal_note() {
            match self.notes_ui.data.editor.draft(&account).and_then(|draft| draft.note.id) {
                Some(id) => self.pin_note_to_desktop(ctx, id),
                None => self.show_toast(crate::app_core::model::note_stickies::NOTHING_YET),
            }
        }
        if discard {
            let store = MessageStore::open(&db_path_for_account(&account));
            close |= self.notes_ui.data.discard(&account, store, &crate::account_manager::accounts_dir());
        }
        if delete {
            self.invalidate_note_reminder_reads();
            let store = MessageStore::open(&db_path_for_account(&account));
            close |= self.notes_ui.data.delete_open(&account, store, &crate::account_manager::accounts_dir());
        }
        let save_key = ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::S));
        if retry || save_key {
            self.flush_personal_note();
        }
        if escape && self.notes_ui.data.editor.ask.is_some() {
            self.notes_ui.data.editor.ask = None;
            return;
        }
        if (close || !open || escape || source_to_open.is_some()) && self.flush_personal_note() {
            self.notes_ui.data.close_editor(&account);
            self.clear_note_image();
            if let Some(id) = self.notes_ui.return_focus.take() {
                ctx.memory_mut(|m| m.request_focus(id));
            }
            if let Some(source) = source_to_open {
                self.leave_page(Page::Notes);
                self.jump_to_reminder(&source.thread_id, &source.message_id);
            }
        }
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

/// "Tin gốc" card of the task and note panes: sender initials, "Tên · Hội thoại · giờ", the
/// quoted text and "Mở trong hội thoại ↗". Returns true when the user asked to open it.
pub(super) fn source_card(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    threads: &[crate::chat::Thread],
    source: &crate::personal_notes::MessageSource,
    quote: Option<&str>,
) -> bool {
    let card = SourceCard::of(threads, source);
    let mut open = false;
    egui::Frame::new().fill(pal.bg_input_track).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            controls::avatar(ui, pal, &card.sender, 28.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(RichText::new(&card.line).role(TextRole::Label).color(pal.text_secondary));
                if let Some(quote) = quote.filter(|quote| !quote.trim().is_empty()) {
                    ui.label(RichText::new(quote).role(TextRole::Body).color(pal.text_primary));
                }
                match card.problem {
                    Some(problem) => {
                        ui.label(RichText::new(problem).role(TextRole::Caption).color(pal.text_muted));
                    }
                    None => {
                        if !card.loaded {
                            ui.label(RichText::new(crate::ui_core::note_source::NOT_LOADED).role(TextRole::Caption).color(pal.text_muted));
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
                // The columns justify their labels, which spreads the words of a long title.
                ui.vertical(|ui| {
                    ui.set_max_width(ui.available_width() - room);
                    let text = RichText::new(note_board::preview(title, 100))
                        .font(role_font_weighted(TextRole::Title, Weight::SemiBold))
                        .color(ink);
                    ui.add(egui::Label::new(text).wrap());
                });
            }
            if title.is_empty() && note.body.trim().is_empty() && note.checklist.is_empty() {
                ui.label(RichText::new("Ghi chú trống").role(TextRole::Body).color(ink_faint));
            }
            let colors = super::note_block_editor::PreviewInk { ink, soft: ink_soft, faint: ink_faint, paper: fill, code_bg: with_alpha(ink, 22) };
            todo_boxes = super::note_block_editor::block_preview(ui, &note.content_blocks(), colors, note_board::PREVIEW_BLOCKS);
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
                            ui.label(RichText::new(note_board::preview(&label.name, 24)).role(TextRole::Caption).color(ink_soft));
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
                ui.label(RichText::new(format!("Từ tin nhắn của {}", note_board::preview(&sender, 40))).role(TextRole::Caption).color(ink_faint));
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
                        if let Some(deleted) = note_board::deleted_text(note) {
                            ui.label(RichText::new(deleted).role(TextRole::Caption).color(ink_faint));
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
        let name = note_board::card_name(note);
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
