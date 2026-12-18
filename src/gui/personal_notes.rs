use super::*;
use crate::note_draft::NoteDraft;
use crate::personal_notes::{
    ChecklistItem, NoteAttachment, NoteColor, NoteView, PersonalNote, PersonalNotes,
};

#[derive(Default)]
pub(super) struct NotesUi {
    pub open: bool,
    account: String,
    loaded: bool,
    notes: Vec<PersonalNote>,
    view: Option<NoteView>,
    query: String,
    labels: Vec<i64>,
    list: bool,
    page: usize,
    // Keep failed drafts under their original owner even after forced session expiry.
    drafts: HashMap<String, NoteDraft>,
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
}

struct NoteImportUi {
    import: crate::note_message::MessageImport,
    notes: Vec<PersonalNote>,
    query: String,
    error: String,
    focus: bool,
    opener: Option<Id>,
    previous_editor_open: bool,
    previous_notes_open: bool,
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
        if !cfg!(windows) || self.app_locked || !self.settings.enable_notifications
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
        if !self.note_reminder_request_current(&request) || self.app_locked { return; }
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
                    preview: crate::note_reminder_work::ReminderPreview { title: if claim.target == crate::note_reminders::ReminderTarget::Task { "Mở công việc đã nhắc".into() } else { "Mở ghi chú đã nhắc".into() }, claim, body: String::new() },
                    created_at: ctx.input(|i| i.time),
                });
            }
        }
        let Some(mut popup) = self.notes_ui.reminder_popup.take() else { return; };
        if !self.note_reminder_request_current(&popup.request) || self.app_locked
            || !self.settings.enable_notifications || self.settings.tray_bubble_mode == super::TrayBubbleMode::Off
            || (activation.is_none() && !self.notes_ui.reminder_work.opening && ctx.input(|i| i.time) - popup.created_at >= 6.5) { return; }
        if !self.is_parked_in_windows_tray() && self.incoming_popup.is_some() {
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
            .unwrap_or_else(|| ctx.screen_rect().right_bottom() - Vec2::new(390.0, 190.0));
        const TITLE: &str = "1807zalo — Nhắc lịch";
        let builder = egui::ViewportBuilder::default().with_title(TITLE).with_decorations(false)
            .with_always_on_top().with_taskbar(false).with_resizable(false).with_active(false)
            .with_position(position).with_inner_size([376.0, 176.0]);
        let mut rendered = false;
        let mut close = false;
        let mut open = false;
        let now = ctx.input(|i| i.time);
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("note_reminder_popup"), builder, |vp_ctx, class| {
            #[cfg(windows)]
            let _ = super::win32_frameless::sync_frameless_window_by_title(TITLE, true);
            pal.apply_to_ctx_with_anim(vp_ctx, self.settings.animations_enabled, self.settings.normalized_animation_speed());
            egui::CentralPanel::default().frame(egui::Frame::none().fill(pal.bg_elevated)
                .stroke(Stroke::new(1.0_f32, pal.border)).inner_margin(Margin::same(12.0))).show(vp_ctx, |ui| {
                ui.label(RichText::new(if is_task { "Nhắc công việc" } else { "Nhắc ghi chú" }).role(TextRole::Label).color(pal.text_secondary));
                ui.horizontal(|ui| {
                    open = ui.add_enabled(!self.notes_ui.reminder_work.opening, egui::Button::new(
                        if self.notes_ui.reminder_work.opening { "Đang mở…" } else { open_label })).clicked();
                    close = ui.button("Đóng").clicked();
                });
                egui::ScrollArea::vertical().max_height(90.0).show(ui, |ui| {
                    if !self.notes_ui.reminder_error.is_empty() {
                        ui.label(RichText::new(&self.notes_ui.reminder_error).role(TextRole::Label).color(pal.danger_text));
                    }
                    ui.label(RichText::new(title).role(TextRole::Body).strong());
                    if !simple { ui.label(RichText::new(&popup.preview.body).role(TextRole::Body)); }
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
        if close {
            self.notes_ui.reminder_work.cancel_activation();
            self.invalidate_note_reminder_reads();
        } else if !popup.request.permit.is_cancelled() { self.notes_ui.reminder_popup = Some(popup); }
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    pub(super) fn accept_resolved_local_note(&mut self, account: String, nonce: u64, relative: String, result: Result<std::path::PathBuf, String>) {
        if !self.is_logged_in || self.app_locked || self.account_switch_in_flight || account != self.user_uin
            || !self.notes_ui.editor_open || nonce != self.notes_ui.editor_nonce
            || account != crate::account_manager::active_uin() || self.active_account_epoch != crate::account_manager::account_epoch()
            || self.notes_ui.file_loading.as_deref() != Some(relative.as_str()) { return; }
        self.notes_ui.file_loading = None;
        if !self.notes_ui.drafts.get(&account).is_some_and(|draft| draft.note.deleted_at_ms.is_none() && draft.note.attachments.iter().any(|file| matches!(file, NoteAttachment::LocalCopy { relative_path, .. } if relative_path == &relative))) { return; }
        if let Err(error) = result.and_then(|path| messages::open_external_url(&path.to_string_lossy()).map_err(|_| "Chưa mở được bản sao tệp. Hãy thử lại.".to_owned())) { self.notes_ui.file_error = error; }
    }

    pub(super) fn accept_note_image(
        &mut self,
        ctx: &egui::Context,
        account: String,
        nonce: u64,
        relative: String,
        image: Option<egui::ColorImage>,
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
        if self.image_viewer.is_some() {
            return;
        }
        let key = format!("note-view-{account}-{nonce}");
        self.sticker_textures.insert(
            key.clone(),
            ctx.load_texture(&key, image, TextureOptions::LINEAR),
        );
        let focus = self
            .notes_ui
            .image_opener
            .take()
            .unwrap_or_else(|| Id::new(("note_title", &account, nonce)));
        self.notes_ui.image_view = Some((key.clone(), focus));
        self.image_viewer = Some(ImageViewerModal {
            tex_key: key.clone(),
            hd_tex_key: None,
            full_url: String::new(),
            title: title.clone(),
            sender: String::new(),
            time: String::new(),
            zoom: 1.0,
            pan: Vec2::ZERO,
            gallery: vec![GalleryPhoto {
                tex_key: key,
                thumb_url: String::new(),
                full_url: String::new(),
                title,
                sender: String::new(),
                time: String::new(),
            }],
            gallery_index: 0,
        });
    }

    fn clear_note_image(&mut self) {
        self.notes_ui.image_loading = None;
        self.notes_ui.image_opener = None;
        if let Some((key, _)) = self.notes_ui.image_view.take() {
            if self
                .image_viewer
                .as_ref()
                .is_some_and(|viewer| viewer.tex_key == key)
            {
                self.image_viewer = None;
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
        images: Vec<(String, egui::ColorImage)>,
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
                    format!("note-file-{account}-{nonce}-{relative}"), image, TextureOptions::LINEAR));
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
        items: Vec<(NoteAttachment, Option<egui::ColorImage>)>,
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
        if active {
            if let Some(draft) = self.notes_ui.drafts.get_mut(&account) {
                for (attachment, preview) in items {
                    if let (NoteAttachment::LocalCopy { relative_path, .. }, Some(image)) =
                        (&attachment, preview)
                    {
                        if self.notes_ui.previews.len() < crate::note_image::MAX_PREVIEWS {
                            let texture = ctx.load_texture(
                                format!("note-file-{account}-{nonce}-{relative_path}"),
                                image,
                                TextureOptions::LINEAR,
                            );
                            self.notes_ui
                                .previews
                                .insert(relative_path.clone(), texture);
                        }
                    }
                    draft.add_attachment(attachment, ui_now_ms(ctx));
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
            let result =
                crate::store::MessageStore::open(&crate::store::db_path_for_account(&account))
                    .and_then(|store| {
                        abandoned.discard_files(
                            &PersonalNotes::new(&store.conn, &account)?,
                            &crate::account_manager::accounts_dir(),
                        );
                        Ok(())
                    });
            if result.is_err() || abandoned.cleanup_warning.is_some() {
                abandoned.cleanup_warning =
                    Some("Chưa dọn được bản sao từ lượt chọn tệp đã đóng. Hãy thử dọn lại.".into());
                self.notes_ui.cleanup_pending.push(abandoned);
            }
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
        self.notes_ui.open = false;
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
        if self.shared_labels.ready {
            self.notes_ui
                .labels
                .retain(|id| self.shared_labels.catalog.iter().any(|l| l.id == *id));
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
                self.notes_ui.open = true;
                self.notes_ui.editor_open = true;
                self.show_toast("Chưa lưu được ghi chú. Bản nháp được giữ lại; hãy thử lưu lại trước khi rời tài khoản.");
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
        let suspended = !self.is_logged_in || self.account_switch_in_flight || self.app_locked
            || !self.settings.enable_notifications || self.settings.tray_bubble_mode == super::TrayBubbleMode::Off;
        if suspended && !self.notes_ui.reminder_suspended {
            self.notes_ui.reminder_work.cancel_activation();
            self.invalidate_note_reminder_reads();
        }
        self.notes_ui.reminder_suspended = suspended;
        if (self.app_locked || self.account_switch_in_flight || !self.is_logged_in)
            && (self.notes_ui.image_loading.is_some() || self.notes_ui.file_loading.is_some() || self.notes_ui.previews_loading || self.notes_ui.image_view.is_some()) {
            self.cancel_note_media();
        }
        if self.app_locked && self.notes_ui.file_chooser.as_ref().is_some_and(|chooser| chooser.loading) {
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
        self.tasks_ui.open = false;
        self.feed_modal_open = false;
        self.contacts_view_open = false;
        self.notes_ui.open = true;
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
        if self.shared_labels.ready {
            self.notes_ui
                .labels
                .retain(|id| self.shared_labels.catalog.iter().any(|l| l.id == *id));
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

    fn edit_personal_note(&mut self, ctx: &egui::Context, note: PersonalNote) -> bool {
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
        self.notes_ui.editor_nonce = self.notes_ui.editor_nonce.wrapping_add(1);
        self.notes_ui.confirm_delete = false;
        self.notes_ui.confirm_discard = false;
        self.notes_ui.return_focus = ctx.memory(|m| m.focused());
        true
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
        self.notes_ui.open = true;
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
        let previous_notes_open = self.notes_ui.open;
        self.nav_open_notes();
        self.load_personal_notes();
        // Reuse the existing navigation/key guards while the chooser owns input.
        self.notes_ui.editor_open = true;
        self.notes_ui.import_nonce = self.notes_ui.import_nonce.wrapping_add(1);
        self.notes_ui.message_import = Some(NoteImportUi {
            import, notes, query: String::new(), error, focus: true,
            opener: ctx.memory(|m| m.focused()),
            previous_editor_open, previous_notes_open,
            initial_text, confirm_cancel: false,
        });
    }

    fn render_note_import(&mut self, ctx: &egui::Context) {
        let Some(mut pending) = self.notes_ui.message_import.take() else { return; };
        if !self.is_logged_in || self.account_switch_in_flight || pending.import.account != self.user_uin {
            self.notes_ui.import_recovery.retain(pending.import, pending.initial_text);
            return;
        }
        let mut open = true;
        let mut cancel = false;
        let mut target = None;
        let mut discard = false;
        egui::Window::new("Thêm vào ghi chú")
            .id(Id::new(("note_message_import", &self.user_uin, self.notes_ui.import_nonce)))
            .open(&mut open).collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(520.0_f32.min((ctx.screen_rect().width() - 32.0).max(120.0)))
            .max_height((ctx.screen_rect().height() - 64.0).max(120.0))
            .show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.label(format!("Nguồn: {}", pending.import.source.display_name));
                ui.label("Sửa nội dung trước khi chọn ghi chú. Chưa lưu cho đến khi bạn chọn.");
                ui.label("Nội dung thêm vào");
                let response = ui.add(egui::TextEdit::multiline(&mut pending.import.text)
                    .desired_rows(4).desired_width(ui.available_width())).named("Nội dung thêm vào ghi chú");
                if pending.focus { response.request_focus(); pending.focus = false; }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Tạo ghi chú mới").clicked() {
                        match PersonalNote::new(&self.user_uin) {
                            Ok(note) => target = Some(note),
                            Err(error) => pending.error = error.to_string(),
                        }
                    }
                    if ui.button("Hủy").clicked() { cancel = true; }
                });
                if !pending.error.is_empty() { ui.label(&pending.error); }
                if pending.confirm_cancel {
                    ui.label("Bỏ phần nội dung vừa sửa chưa được thêm vào ghi chú?");
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Bỏ thay đổi").clicked() { discard = true; }
                        if ui.button("Tiếp tục chỉnh sửa").clicked() { pending.confirm_cancel = false; }
                    });
                }
                ui.separator();
                ui.label("Tìm ghi chú có sẵn");
                ui.add(egui::TextEdit::singleline(&mut pending.query).desired_width(ui.available_width()))
                    .named("Tìm ghi chú để thêm tin nhắn");
                let query = pending.query.trim().to_lowercase();
                let matches: Vec<_> = pending.notes.iter().filter(|note| query.is_empty()
                    || note.title.to_lowercase().contains(&query) || note.body.to_lowercase().contains(&query)).collect();
                ui.label(format!("{} ghi chú — hiển thị tối đa 48 kết quả, hãy thu hẹp tìm kiếm", matches.len()));
                egui::ScrollArea::vertical().id_salt("note_import_results").show(ui, |ui| {
                    for note in matches.into_iter().take(48) {
                        ui.push_id(note.id, |ui| {
                            let title = if note.title.trim().is_empty() { "Ghi chú không tiêu đề" } else { &note.title };
                            let title = format!("{}{}", super::note_board::preview(title, 100), if note.archived { " (Lưu trữ)" } else { "" });
                            if ui.button(title).on_hover_text(&note.title).clicked() { target = Some(note.clone()); }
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
            self.notes_ui.open = pending.previous_notes_open;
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

    pub(super) fn render_personal_notes(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        self.load_personal_notes();
        let mut create = None;
        let mut manage_labels = false;
        let mut selected = None;
        self.render_note_editor(ctx, pal);
        let board_enabled = !self.notes_ui.editor_open || controls::pane_docked(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.bg_app).inner_margin(Margin::symmetric(20.0, 16.0)))
            .show(ctx, |ui| {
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
                            );
                            let mut view = self.notes_ui.view.unwrap_or(NoteView::All);
                            let wide = ui.available_width() >= 640.0;
                            let mut header_controls = |ui: &mut egui::Ui| {
                                {
                                    if view == NoteView::All && controls::primary_button(ui, pal, "Tạo ghi chú", true).clicked() {
                                        create = Some(false);
                                    }
                                    if controls::icon_button(ui, pal, lucide::REFRESH, "Tải lại", true).clicked() {
                                        self.notes_ui.loaded = false;
                                    }
                                    let (icon, tip) = if self.notes_ui.list {
                                        (lucide::LAYOUT_GRID, "Xem dạng lưới")
                                    } else {
                                        (lucide::LIST, "Xem dạng danh sách")
                                    };
                                    if controls::icon_button(ui, pal, icon, tip, true).clicked() {
                                        self.notes_ui.list = !self.notes_ui.list;
                                    }
                                    if controls::segmented(ui, pal, &mut view, &[(NoteView::All, "Tất cả"), (NoteView::Archive, "Lưu trữ"), (NoteView::Trash, "Thùng rác")]) {
                                        self.notes_ui.view = Some(view);
                                        self.notes_ui.loaded = false;
                                    }
                                }
                            };
                            let count = self.notes_ui.notes.len();
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Ghi chú").font(role_font_weighted(TextRole::Heading, Weight::SemiBold)));
                                ui.label(RichText::new(format!("{count} ghi chú")).role(TextRole::Label).color(pal.text_muted));
                                if wide {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), &mut header_controls);
                                }
                            });
                            if !wide {
                                ui.horizontal_wrapped(&mut header_controls);
                            }
                            ui.horizontal_wrapped(|ui| {
                                let width = ui.available_width().min(360.0);
                                controls::search_field(ui, pal, &mut self.notes_ui.query, "Tìm tiêu đề hoặc nội dung", "Tìm ghi chú", width);
                                let catalog = &self.shared_labels.catalog;
                                let labels = &mut self.notes_ui.labels;
                                controls::chip_menu(ui, pal, "Nhãn", labels.len(), |ui| {
                                    if catalog.is_empty() {
                                        ui.label("Chưa có nhãn.");
                                    }
                                    for label in catalog {
                                        let mut active = labels.contains(&label.id);
                                        if shared_labels::label_checkbox(ui, label, &mut active) {
                                            if active {
                                                labels.push(label.id);
                                            } else {
                                                labels.retain(|id| *id != label.id);
                                            }
                                        }
                                    }
                                    ui.separator();
                                    if ui.button("Bỏ bộ lọc nhãn").clicked() {
                                        labels.clear();
                                    }
                                    if ui.button("Quản lý phân loại…").clicked() {
                                        manage_labels = true;
                                    }
                                });
                                let active: Vec<_> = catalog.iter().filter(|label| labels.contains(&label.id)).collect();
                                for label in active {
                                    let chip = controls::removable_chip(ui, pal, &label.name, Some(rgb(label.color)))
                                        .on_hover_text_named(format!("Bỏ lọc nhãn {}", label.name));
                                    if chip.clicked() {
                                        labels.retain(|id| *id != label.id);
                                    }
                                }
                            });
                            if !self.notes_ui.error.is_empty() {
                                controls::notice(ui, pal, controls::Tone::Danger, &self.notes_ui.error, None);
                            }
                            if !self.notes_ui.cleanup_pending.is_empty()
                                && controls::notice(ui, pal, controls::Tone::Warning, "Còn bản sao tệp chưa dọn được. Nội dung đã lưu vẫn được giữ.", Some("Thử dọn tệp lại"))
                            {
                                self.notes_ui.cleanup_pending.retain_mut(|draft| {
                                    let owner = draft.note.account_id.clone();
                                    let Ok(store) = crate::store::MessageStore::open(&crate::store::db_path_for_account(&owner)) else {
                                        return true;
                                    };
                                    let Ok(notes) = PersonalNotes::new(&store.conn, &owner) else {
                                        return true;
                                    };
                                    draft.cleanup_files(&notes, &crate::account_manager::accounts_dir());
                                    draft.cleanup_warning.is_some()
                                });
                            }
                            if self.notes_ui.drafts.get(&self.user_uin).is_some_and(|draft| draft.dirty)
                                && controls::notice(ui, pal, controls::Tone::Info, "Bạn có một bản nháp chưa lưu.", Some("Tiếp tục bản nháp chưa lưu"))
                            {
                                self.notes_ui.editor_open = true;
                                self.notes_ui.focus_editor = true;
                            }
                            if view == NoteView::All {
                                if let Some(checklist) = quick_capture(ui, pal) {
                                    create = Some(checklist);
                                }
                            }
                            if filters_before != (self.notes_ui.view, self.notes_ui.query.clone(), self.notes_ui.labels.clone()) {
                                self.notes_ui.page = 0;
                            }
                            let query = self.notes_ui.query.trim().to_lowercase();
                            let visible: Vec<_> = self
                                .notes_ui
                                .notes
                                .iter()
                                .filter(|n| {
                                    crate::labels::matches_any(&n.label_ids, &self.notes_ui.labels)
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
                                    let pinned_any = visible.iter().any(|note| note.pinned);
                                    for (pinned, heading) in [(true, "Đã ghim"), (false, "Khác")] {
                                        let group: Vec<_> = visible.iter().copied().filter(|n| n.pinned == pinned).collect();
                                        if group.is_empty() {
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
                                                        let card = NoteCard { note, labels: &self.shared_labels.catalog, reminder, account: &self.user_uin };
                                                        if card.show(ui, pal).clicked() {
                                                            selected = Some((*note).clone());
                                                        }
                                                    }
                                                }
                                            });
                                        });
                                        ui.add_space(8.0);
                                    }
                                });
                        },
                    );
                });
            });
        if manage_labels {
            self.open_label_manager(false);
        }
        if let Some(checklist) = create {
            if let Ok(mut note) = PersonalNote::new(&self.user_uin) {
                if checklist {
                    note.checklist.push(ChecklistItem::default());
                }
                self.edit_personal_note(ctx, note);
            }
        } else if let Some(note) = selected {
            self.edit_personal_note(ctx, note);
        }
        self.render_note_import(ctx);
        self.render_note_file_chooser(ctx);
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
                .filter_map(|file| file.path.clone())
                .collect()
        });
        let paste = paths.is_empty() && is_clipboard_paste_triggered(ctx);
        if paste {
            paths = attachments::read_clipboard_file_list();
        }
        let clipboard_image = paste && paths.is_empty() && clipboard_has_image();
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
            file_query: String::new(), page: 0, error: String::new(), focus: true, opener,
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
            else { self.is_logged_in && !self.app_locked && !self.account_switch_in_flight && self.notes_ui.editor_open && request.nonce == self.notes_ui.editor_nonce };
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
                let applied = selection.validate_live(&self.user_uin, chooser.nonce, &self.threads)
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
            loaded: self.threads.iter().map(|thread| (thread.id.clone(), thread.name.clone())).collect(),
        }
    }

    pub(super) fn render_note_file_chooser(&mut self, ctx: &egui::Context) {
        let Some(mut chooser) = self.notes_ui.file_chooser.take() else { return; };
        let current = if chooser.task { self.task_image_current(&chooser.account, chooser.nonce) }
            else { self.is_logged_in && !self.app_locked && !self.account_switch_in_flight && chooser.account == self.user_uin && chooser.nonce == self.notes_ui.editor_nonce && self.notes_ui.editor_open };
        if !current {
            self.notes_ui.history_work.cancel();
            return;
        }
        let mut open = true;
        let mut close = false;
        let mut job = None;
        let mut cancel_request = false;
        egui::Window::new("Chọn tệp hội thoại")
            .id(Id::new(("note_conversation_files", chooser.task, &chooser.account, chooser.nonce)))
            .open(&mut open).collapsible(false).resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(560.0_f32.min((ctx.screen_rect().width() - 32.0).max(120.0)))
            .max_height((ctx.screen_rect().height() - 64.0).max(120.0))
            .show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Hủy").clicked() { close = true; }
                    if ui.button("Tải lại danh sách").clicked() {
                        chooser.history = None;
                        job = if let Some(thread) = &chooser.thread {
                            crate::note_history::LocalFileSearch::new(&chooser.account, chooser.nonce, thread, &chooser.file_query)
                                .ok().map(|search| crate::note_history::HistoryJob::Files { search, cursor: None })
                        } else { Some(self.note_history_catalog()) };
                    }
                    if chooser.thread.is_some() && ui.button("Đổi hội thoại").clicked() {
                        cancel_request = true;
                        job = None;
                        chooser.thread = None;
                        chooser.history = None;
                        chooser.page = 0;
                        chooser.focus = true;
                        chooser.error.clear();
                    }
                });
                ui.label("Tìm trong lịch sử lưu trên máy, không tải từ máy chủ. Nếu thiếu tệp, hãy đồng bộ rồi tải lại danh sách.");
                if chooser.loading { ui.label("Đang đọc lịch sử tệp…"); }
                if !chooser.error.is_empty() {
                    ui.label(&chooser.error);
                    if !chooser.loading && ui.button("Thử lại").clicked() { job = chooser.retry.clone(); }
                }
                if let Some(thread) = chooser.thread.clone() {
                    let name = chooser.threads.iter().find(|(id, _)| id == &thread)
                        .map(|(_, name)| name.as_str()).unwrap_or("Hội thoại");
                    ui.label(RichText::new(name).role(TextRole::Title));
                    ui.label("Tìm tên tệp");
                    let search = ui.add(egui::TextEdit::singleline(&mut chooser.file_query).desired_width(ui.available_width())).named("Tìm tên tệp hội thoại");
                    if search.changed() {
                        job = None;
                        cancel_request = true;
                        chooser.history = None;
                        chooser.error.clear();
                    }
                    if chooser.focus { search.request_focus(); chooser.focus = false; }
                    if ui.add_enabled(!chooser.loading || cancel_request, egui::Button::new("Tìm tệp")).clicked() {
                        match crate::note_history::LocalFileSearch::new(&chooser.account, chooser.nonce, &thread, &chooser.file_query) {
                            Ok(search) => {
                                chooser.history = None;
                                job = Some(crate::note_history::HistoryJob::Files { search, cursor: None });
                            }
                            Err(error) => chooser.error = error.to_string(),
                        }
                    }
                    if let Some(page) = &chooser.history {
                        ui.label(format!("{} tệp trong trang này", page.files.len()));
                        if page.files.is_empty() {
                            ui.label(if page.next.is_some() { "Chưa gặp tệp phù hợp ở phần lịch sử này. Chọn Tìm tiếp để xem phần cũ hơn." }
                                else { "Không còn tệp phù hợp. Hãy đổi tên tìm kiếm hoặc đồng bộ lịch sử." });
                        }
                        if let Some(cursor) = &page.next {
                            if ui.add_enabled(!chooser.loading, egui::Button::new("Tìm tiếp")).clicked() {
                                if let Ok(search) = crate::note_history::LocalFileSearch::new(&chooser.account, chooser.nonce, &thread, &chooser.file_query) {
                                    job = Some(crate::note_history::HistoryJob::Files { search, cursor: Some(cursor.clone()) });
                                }
                            }
                        }
                        egui::ScrollArea::vertical().id_salt("note_conversation_file_results").show(ui, |ui| {
                            for (index, file) in page.files.iter().enumerate() {
                                ui.push_id((&file.source.thread_id, &file.source.message_id, index), |ui| {
                                    if ui.add_enabled(!chooser.loading, egui::Button::new(&file.source.display_name)).clicked() {
                                        job = Some(crate::note_history::HistoryJob::Select { page: page.clone(), index });
                                    }
                                    let time = chrono::DateTime::from_timestamp_millis(file.timestamp)
                                        .map(|time| time.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string())
                                        .unwrap_or_else(|| "Không rõ thời gian".into());
                                    ui.label(RichText::new(format!("{} · {}", file.sender, time)).role(TextRole::Caption));
                                });
                            }
                        });
                    } else if !chooser.loading { ui.label("Nhập tên rồi chọn Tìm tệp để bắt đầu lại từ lịch sử mới nhất."); }
                } else {
                    ui.label("Tìm hội thoại");
                    let search = ui.add(egui::TextEdit::singleline(&mut chooser.thread_query).desired_width(ui.available_width())).named("Tìm hội thoại chứa tệp");
                    if search.changed() { chooser.page = 0; }
                    if chooser.focus { search.request_focus(); chooser.focus = false; }
                    let query = chooser.thread_query.trim().to_lowercase();
                    let matches: Vec<_> = chooser.threads.iter().filter(|(_, name)| name.to_lowercase().contains(&query)).collect();
                    ui.label(format!("{} hội thoại phù hợp", matches.len()));
                    if matches.is_empty() && !chooser.loading { ui.label("Chưa có hội thoại phù hợp. Hãy đồng bộ hoặc đổi từ tìm kiếm."); }
                    let range = note_file_chooser_page(ui, &mut chooser.page, matches.len());
                    egui::ScrollArea::vertical().id_salt("note_conversation_results").show(ui, |ui| {
                        for (id, name) in &matches[range] {
                            ui.push_id(id, |ui| {
                                if ui.add_enabled(!chooser.loading, egui::Button::new(name)).clicked() {
                                    chooser.thread = Some(id.clone());
                                    chooser.page = 0;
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
                }
            });
        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if close || !open || escape {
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

    fn render_note_editor(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        if !self.notes_ui.editor_open || self.account_switch_in_flight || self.notes_ui.message_import.is_some() || self.notes_ui.file_chooser.is_some() {
            return;
        }
        if let Some((key, focus)) = self.notes_ui.image_view.clone() {
            if self
                .image_viewer
                .as_ref()
                .is_some_and(|viewer| viewer.tex_key == key)
            {
                return;
            }
            self.clear_note_image();
            ctx.memory_mut(|m| m.request_focus(focus));
            ctx.request_repaint();
            return;
        }
        self.handle_note_file_input(ctx);
        let account = self.user_uin.clone();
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
        let title_id = Id::new(("note_title", &account, self.notes_ui.editor_nonce));
        let nonce = self.notes_ui.editor_nonce;
        let tint = (draft.note.color != NoteColor::Default)
            .then(|| with_alpha(note_accent(pal, draft.note.color), if pal.is_dark { 46 } else { 38 }));
        let pane = controls::detail_pane(ctx, pal, Id::new(("note_editor", &account, nonce)), tint, |ui| {
            let trashed = draft.note.deleted_at_ms.is_some();
            let live = !trashed;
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
                    ui.label(RichText::new("Nhắc lúc (giờ địa phương)").role(TextRole::Label).color(pal.text_muted));
                    if ui.add(egui::TextEdit::singleline(input).desired_width(ui.available_width())
                        .hint_text("+30m, 18:30, 25/12/2026 09:00")).named("Thời gian nhắc ghi chú").changed() {
                        error.clear();
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        for (label, value) in [("Sau 15 phút", "+15m"), ("Sau 1 giờ", "+1h"), ("18:00", "18:00")] {
                            if controls::filter_chip(ui, pal, input.trim() == value, label, None).clicked() {
                                *input = value.into();
                                error.clear();
                            }
                        }
                    });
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
                        if controls::primary_button(ui, pal, "Áp dụng", true).clicked() {
                            match crate::note_reminders::parse_reminder_input(input.as_str(), *repeat, chrono::Utc::now().timestamp_millis()) {
                                Ok(reminder) => {
                                    draft.note.reminder = Some(reminder);
                                    error.clear();
                                    ui.memory_mut(|memory| memory.close_popup());
                                }
                                Err(problem) => *error = problem.to_string(),
                            }
                        }
                        if controls::secondary_button(ui, pal, "Hủy lịch", draft.note.reminder.is_some()).clicked() {
                            draft.note.reminder = None;
                            error.clear();
                            ui.memory_mut(|memory| memory.close_popup());
                        }
                    });
                });
                menu_open |= reminder.open;
                let catalog = &self.shared_labels.catalog;
                let label_ids = &mut draft.note.label_ids;
                let labels = controls::icon_popover(ui, pal, lucide::TAG, "Nhãn", !label_ids.is_empty(), live, |ui| {
                    if catalog.is_empty() {
                        ui.label(RichText::new("Chưa có nhãn. Tạo nhãn trong Quản lý phân loại.").role(TextRole::Label).color(pal.text_secondary));
                    }
                    for label in catalog {
                        let mut active = label_ids.contains(&label.id);
                        if shared_labels::label_checkbox(ui, label, &mut active) {
                            label_ids.retain(|id| *id != label.id);
                            if active { label_ids.push(label.id); }
                        }
                    }
                });
                menu_open |= labels.open;
                if controls::icon_button(ui, pal, lucide::SQUARE_CHECK, "Thêm mục checklist", live).clicked() {
                    draft.note.checklist.push(ChecklistItem::default());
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
                let choose = controls::icon_button(ui, pal, lucide::FOLDER_OPEN, "Tệp trong hội thoại", files_enabled);
                if choose.clicked() { choose_conversation_file = Some(choose.id); }
                let archived = draft.note.archived;
                if controls::icon_toggle(ui, pal, lucide::ARCHIVE, if archived { "Bỏ lưu trữ" } else { "Lưu trữ" }, archived, live).clicked() {
                    draft.note.archived = !archived;
                }
                let has_error = draft.error.is_some();
                let more = controls::icon_popover(ui, pal, lucide::ELLIPSIS_VERTICAL, "Thêm thao tác", false, true, |ui| {
                    let item = |ui: &mut egui::Ui, icon: &str, text: &str, color: Color32| {
                        ui.add(egui::Button::new(RichText::new(format!("{icon}  {text}")).role(TextRole::Body).color(color)).frame(false))
                    };
                    if trashed {
                        if item(ui, lucide::UNDO_2, "Khôi phục", pal.text_primary).clicked() {
                            draft.note.deleted_at_ms = None;
                            ui.memory_mut(|memory| memory.close_popup());
                        }
                        if item(ui, lucide::TRASH_2, "Xóa vĩnh viễn…", pal.danger_text).clicked() {
                            self.notes_ui.confirm_delete = true;
                            ui.memory_mut(|memory| memory.close_popup());
                        }
                    } else if item(ui, lucide::TRASH_2, "Chuyển vào thùng rác", pal.text_primary).clicked() {
                        draft.note.deleted_at_ms = Some(chrono::Utc::now().timestamp_millis());
                        ui.memory_mut(|memory| memory.close_popup());
                    }
                    if has_error && item(ui, lucide::UNDO_2, "Bỏ thay đổi…", pal.danger_text).clicked() {
                        self.notes_ui.confirm_discard = true;
                        ui.memory_mut(|memory| memory.close_popup());
                    }
                });
                menu_open |= more.open;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if controls::icon_button(ui, pal, lucide::X, "Đóng (Esc)", true).clicked() {
                        close = true;
                    }
                });
            });
            ui.horizontal(|ui| {
                let (status, color) = if draft.error.is_some() {
                    ("Chưa lưu được ghi chú", pal.danger_text)
                } else if draft.dirty {
                    ("Đang chờ tự lưu…", pal.text_muted)
                } else if draft.note.id.is_none() {
                    ("Bản nháp mới · tự lưu khi nhập", pal.text_muted)
                } else {
                    ("Đã lưu · tự lưu", pal.text_muted)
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
            let footer = 32.0;
            let body_height = (ui.available_height() - footer).max(48.0);
            egui::ScrollArea::vertical()
                .id_salt(("note_editor_scroll", &account))
                .max_height(body_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_enabled_ui(live, |ui| {
                        ui.horizontal(|ui| {
                            let response = ui
                                .add(
                                    egui::TextEdit::singleline(&mut draft.note.title)
                                        .id(title_id)
                                        .frame(false)
                                        .font(role_font_weighted(TextRole::Title, Weight::SemiBold))
                                        .hint_text("Tiêu đề")
                                        .desired_width((ui.available_width() - 36.0).max(80.0)),
                                )
                                .named("Tiêu đề ghi chú");
                            if self.notes_ui.focus_editor {
                                response.request_focus();
                                self.notes_ui.focus_editor = false;
                            }
                            let pinned = draft.note.pinned;
                            let (icon, tip) = if pinned { (lucide::PIN_OFF, "Bỏ ghim") } else { (lucide::PIN, "Ghim lên đầu") };
                            if controls::icon_toggle(ui, pal, icon, tip, pinned, true).clicked() {
                                draft.note.pinned = !pinned;
                            }
                        });
                        ui.add(
                            egui::TextEdit::multiline(&mut draft.note.body)
                                .frame(false)
                                .hint_text("Ghi chú…")
                                .desired_rows(6)
                                .desired_width(ui.available_width()),
                        )
                        .named("Nội dung ghi chú");
                        if !draft.note.checklist.is_empty() {
                            let done = draft.note.checklist.iter().filter(|item| item.checked).count();
                            let total = draft.note.checklist.len();
                            ui.horizontal(|ui| {
                                controls::section_header(ui, pal, "Checklist", None, None);
                                ui.label(RichText::new(format!("{done}/{total}")).role(TextRole::Caption).color(pal.text_muted));
                            });
                            controls::progress_bar(ui, pal, done, total);
                        }
                        let mut remove = None;
                        for (index, item) in draft.note.checklist.iter_mut().enumerate() {
                            ui.push_id(index, |ui| {
                                ui.horizontal(|ui| {
                                    outlined_checkbox(ui, &mut item.checked, "").named("Hoàn thành mục");
                                    let text = ui.add(
                                        egui::TextEdit::singleline(&mut item.text)
                                            .frame(false)
                                            .hint_text("Mục cần làm")
                                            .desired_width((ui.available_width() - 40.0).max(40.0)),
                                    )
                                    .named("Nội dung mục");
                                    if item.checked && !text.has_focus() {
                                        ui.painter().hline(text.rect.x_range(), text.rect.center().y, Stroke::new(1.0_f32, pal.text_muted));
                                    }
                                    if controls::icon_button(ui, pal, lucide::X, "Gỡ mục checklist", true).clicked() {
                                        remove = Some(index);
                                    }
                                });
                            });
                        }
                        if let Some(index) = remove {
                            draft.note.checklist.remove(index);
                        }
                        if !draft.note.checklist.is_empty() && controls::text_button(ui, pal, Some(lucide::PLUS), "Thêm mục", true).clicked() {
                            draft.note.checklist.push(ChecklistItem::default());
                        }
                        let attached: Vec<_> = self.shared_labels.catalog.iter().filter(|label| draft.note.label_ids.contains(&label.id)).collect();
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
                        if let Some(source) = draft.note.source.clone() {
                            controls::section_header(ui, pal, "Tin gốc", None, None);
                            if render_note_source(ui, &self.threads, &source) {
                                source_to_open = Some(source);
                            }
                            if controls::text_button(ui, pal, None, "Gỡ nguồn tin nhắn", true).clicked() {
                                draft.note.source = None;
                            }
                        }
                        if !draft.note.attachments.is_empty() {
                            controls::section_header(ui, pal, "Tệp", Some(draft.note.attachments.len()), None);
                            if draft.note.attachments.iter().filter(|a| matches!(a, NoteAttachment::LocalCopy { is_image: true, .. })).count() > crate::note_image::MAX_PREVIEWS {
                                ui.label(RichText::new("Chỉ hiện tối đa 24 ảnh xem trước. Dùng Xem ảnh lớn để mở từng ảnh.").role(TextRole::Caption).color(pal.text_muted));
                            }
                            let missing_preview = self.notes_ui.previews.len() < crate::note_image::MAX_PREVIEWS
                                && draft.note.attachments.iter().any(|attachment| matches!(attachment,
                                    NoteAttachment::LocalCopy { relative_path, is_image: true, .. }
                                        if !self.notes_ui.previews.contains_key(relative_path)));
                            if missing_preview && controls::text_button(ui, pal, Some(lucide::REFRESH), "Tải lại ảnh xem trước", !self.notes_ui.previews_loading).clicked() {
                                self.notes_ui.previews_requested = false;
                            }
                        }
                        let mut remove_attachment = None;
                        for (index, attachment) in draft.note.attachments.iter().enumerate() {
                            ui.push_id(("note_attachment", index), |ui| {
                                if let NoteAttachment::Conversation { source } = attachment {
                                    if render_note_source(ui, &self.threads, source) {
                                        source_to_open = Some(source.clone());
                                    }
                                    if controls::text_button(ui, pal, None, "Gỡ tệp", true).clicked() { remove_attachment = Some(index); }
                                    return;
                                }
                                ui.horizontal_wrapped(|ui| {
                                    if let NoteAttachment::LocalCopy { relative_path, display_name, is_image } = attachment {
                                        if let Some(texture) = self.notes_ui.previews.get(relative_path) {
                                            ui.add(egui::Image::new(texture).max_size(Vec2::splat(96.0)).rounding(Rounding::same(8.0))).on_hover_text(display_name);
                                        } else {
                                            ui.label(RichText::new(lucide::PAPERCLIP).font(icon_font(14.0)).color(pal.text_secondary));
                                        }
                                        ui.label(RichText::new(display_name).role(TextRole::Label).color(pal.text_primary));
                                        if *is_image {
                                            ui.push_id(("note_open_image", &account, nonce, index), |ui| {
                                                let response = controls::text_button(ui, pal, None, "Xem ảnh lớn", self.notes_ui.image_loading.is_none());
                                                if response.clicked() {
                                                    if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::LoadNoteImage { task: false, permit: self.notes_ui.image_work.permit(), account: account.clone(), nonce, relative: relative_path.clone() }).is_ok()) {
                                                        self.notes_ui.image_loading = Some(relative_path.clone());
                                                        self.notes_ui.image_opener = Some(response.id);
                                                        self.notes_ui.file_error.clear();
                                                    } else {
                                                        self.notes_ui.file_error = "Chưa mở được ảnh. Hãy thử lại.".into();
                                                    }
                                                }
                                            });
                                        }
                                        if controls::text_button(ui, pal, None, "Mở tệp", self.notes_ui.file_loading.is_none()).clicked() {
                                            if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::ResolveNoteFile { task: false, permit: self.notes_ui.image_work.permit(), account: account.clone(), nonce, relative: relative_path.clone() }).is_ok()) {
                                                self.notes_ui.file_loading = Some(relative_path.clone());
                                            } else { self.notes_ui.file_error = "Chưa gửi được yêu cầu mở tệp. Hãy thử lại.".into(); }
                                        }
                                    }
                                    if controls::text_button(ui, pal, None, "Gỡ tệp", true).clicked() {
                                        remove_attachment = Some(index);
                                    }
                                });
                            });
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
                        .any(|id| !self.shared_labels.catalog.iter().any(|l| l.id == *id));
                    if missing && self.shared_labels.ready
                        && controls::notice(ui, pal, controls::Tone::Warning, "Có nhãn đã bị xóa. Nội dung bản nháp vẫn được giữ.", Some("Gỡ nhãn không còn tồn tại"))
                    {
                        draft.note.label_ids.retain(|id| {
                            self.shared_labels.catalog.iter().any(|l| l.id == *id)
                        });
                    }
                });
            ui.separator();
            let stamp = |ms: i64| {
                chrono::DateTime::from_timestamp_millis(ms)
                    .map(|date| date.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string())
                    .unwrap_or_default()
            };
            let footer_text = if draft.note.id.is_some() {
                format!("Tạo {} · Sửa {}", stamp(draft.note.created_at_ms), stamp(draft.note.updated_at_ms))
            } else {
                "Ghi chú mới · Ctrl+S để lưu ngay".to_owned()
            };
            ui.label(RichText::new(footer_text).role(TextRole::Caption).color(pal.text_muted));
        });
        let open = !pane.scrim_clicked;
        if self.notes_ui.confirm_delete || self.notes_ui.confirm_discard {
            let spec = if self.notes_ui.confirm_discard {
                controls::Confirm {
                    title: "Bỏ thay đổi chưa lưu?",
                    body: "Mọi thay đổi chưa lưu của bản nháp này sẽ mất.",
                    confirm: "Bỏ thay đổi",
                    cancel: "Tiếp tục chỉnh sửa",
                    danger: true,
                    enabled: true,
                }
            } else {
                controls::Confirm {
                    title: "Xóa vĩnh viễn ghi chú?",
                    body: "Ghi chú, tệp đính kèm và lịch nhắc sẽ bị xóa. Không thể khôi phục.",
                    confirm: "Xóa vĩnh viễn",
                    cancel: "Hủy",
                    danger: true,
                    enabled: true,
                }
            };
            match controls::confirm_dialog(ctx, pal, Id::new(("note_confirm", nonce)), &spec) {
                Some(true) if self.notes_ui.confirm_discard => discard = true,
                Some(true) => delete = true,
                Some(false) => {
                    self.notes_ui.confirm_delete = false;
                    self.notes_ui.confirm_discard = false;
                }
                None => {}
            }
        }
        let pressed = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if pressed && menu_was_open {
            ctx.memory_mut(|memory| memory.close_popup());
        }
        let escape = pressed && !menu_was_open;
        self.notes_ui.menu_open = menu_open;
        if draft.note != before {
            draft.changed(ui_now_ms(ctx));
            ctx.request_repaint_after(Duration::from_millis(crate::note_draft::AUTOSAVE_DELAY_MS));
        }
        self.notes_ui.drafts.insert(account.clone(), draft);
        if let Some(opener) = choose_conversation_file {
            let nonce = self.notes_ui.editor_nonce;
            let mut chooser = NoteFileChooserUi {
                task: false, threads: Vec::new(), history: None, loading: false, retry: None,
                account, nonce, thread: None, thread_query: String::new(), file_query: String::new(), page: 0,
                error: String::new(), focus: true, opener,
            };
            self.start_note_history(&mut chooser, self.note_history_catalog());
            self.notes_ui.file_chooser = Some(chooser);
            return;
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
                self.notes_ui.open = false;
                self.jump_to_reminder(&source.thread_id, &source.message_id);
            }
        }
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

fn note_file_chooser_page(ui: &mut egui::Ui, page: &mut usize, count: usize) -> std::ops::Range<usize> {
    let range = super::note_board::page_range(page, count);
    if count > super::note_board::PAGE_SIZE {
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(*page > 0, egui::Button::new("Trang trước")).clicked() {
                *page = page.saturating_sub(1);
            }
            ui.label(format!("{}–{} / {}", range.start + 1, range.end, count));
            if ui.add_enabled(range.end < count, egui::Button::new("Trang sau")).clicked() {
                *page = page.saturating_add(1);
            }
        });
    }
    super::note_board::page_range(page, count)
}

pub(super) fn render_note_source(ui: &mut egui::Ui, threads: &[crate::chat::Thread], source: &crate::personal_notes::MessageSource) -> bool {
    ui.label(format!("Nguồn: {}", source.display_name));
    if threads.iter().filter(|thread| thread.id == source.thread_id).take(2).count() > 1 {
        ui.label("Hội thoại có định danh trùng. Hãy đồng bộ lại rồi thử; liên kết vẫn được giữ.");
        return false;
    }
    let thread = threads.iter().find(|thread| thread.id == source.thread_id);
    if let Some(thread) = thread { ui.label(&thread.name); }
    let message = thread.and_then(|thread| crate::message_navigation::unique_reference_index(&thread.messages, &source.message_id)
        .and_then(|index| thread.messages.get(index)));
    if thread.is_some_and(|thread| thread.messages.iter().filter(|message|
        crate::message_navigation::message_matches_reference(message, &source.message_id)).take(2).count() > 1) {
        ui.label("Định danh tin gốc đang trùng. Hãy đồng bộ lại hội thoại rồi thử; liên kết vẫn được giữ.");
        return false;
    }
    if message.is_some_and(crate::note_message::unavailable) {
        ui.label("Tin nhắn đã thu hồi hoặc hết hạn, không còn khả dụng. Bạn có thể gỡ liên kết.");
        return false;
    }
    if thread.is_none() {
        ui.label("Chưa có hội thoại trong danh sách. Hãy đồng bộ lại rồi thử; liên kết vẫn được giữ.");
        return false;
    }
    if message.is_none() {
        ui.label("Chưa tải được tin gốc. Mở hội thoại, tải thêm lịch sử rồi thử lại; chưa thể xác định quyền truy cập.");
    }
    ui.button("Mở tin nhắn").clicked()
}

fn note_color_name(color: NoteColor) -> &'static str {
    match color {
        NoteColor::Default => "Mặc định",
        NoteColor::Red => "Đỏ",
        NoteColor::Orange => "Cam",
        NoteColor::Yellow => "Vàng",
        NoteColor::Green => "Xanh lá",
        NoteColor::Blue => "Xanh dương",
        NoteColor::Purple => "Tím",
    }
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

fn note_accent(pal: &ThemePalette, color: NoteColor) -> Color32 {
    let index = match color {
        NoteColor::Default => return pal.border,
        NoteColor::Red => 0,
        NoteColor::Green => 1,
        NoteColor::Orange => 2,
        NoteColor::Purple => 3,
        NoteColor::Yellow => 4,
        NoteColor::Blue => 5,
    };
    rgb(crate::labels::DEFAULT_LABELS[index].1)
}

/// Narrowest masonry column on the notes board.
const NOTE_CARD_MIN: f32 = 240.0;

/// "Ghi nhanh" bar above the board: click to start a note, or the checklist icon for a list.
fn quick_capture(ui: &mut egui::Ui, pal: &ThemePalette) -> Option<bool> {
    let mut create = None;
    let width = ui.available_width().min(560.0);
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - width) * 0.5).max(0.0));
        egui::Frame::none()
            .fill(pal.bg_elevated)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .rounding(Rounding::same(12.0))
            .inner_margin(Margin::symmetric(14.0, 4.0))
            .show(ui, |ui| {
                ui.set_width(width - 28.0);
                ui.horizontal(|ui| {
                    let size = Vec2::new((ui.available_width() - 38.0).max(80.0), 32.0);
                    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                    let response = response.on_hover_cursor(CursorIcon::Text).named("Ghi nhanh một ghi chú mới");
                    ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, "Ghi nhanh một ý…", role_font(TextRole::Body), pal.text_muted);
                    if response.clicked() {
                        create = Some(false);
                    }
                    if controls::icon_button(ui, pal, lucide::LIST_CHECKS, "Tạo danh sách việc", true).clicked() {
                        create = Some(true);
                    }
                });
            });
    });
    create
}

/// One note on the board: tinted by its color, title, body, checklist preview, reminder,
/// attachments and labels. The whole card opens the editor.
struct NoteCard<'a> {
    note: &'a PersonalNote,
    labels: &'a [crate::labels::Label],
    reminder: Option<String>,
    account: &'a str,
}

impl NoteCard<'_> {
    fn show(&self, ui: &mut egui::Ui, pal: &ThemePalette) -> egui::Response {
        let note = self.note;
        let accent = note_accent(pal, note.color);
        let tinted = note.color != NoteColor::Default;
        let background = ui.painter().add(egui::Shape::Noop);
        let tint = ui.painter().add(egui::Shape::Noop);
        let frame = egui::Frame::none().inner_margin(Margin::symmetric(14.0, 12.0)).show(ui, |ui| {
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
                        .color(pal.text_primary);
                    ui.add(egui::Label::new(text).wrap());
                });
            }
            let body = super::note_board::preview(note.body.trim(), 280);
            if !body.is_empty() {
                ui.add(egui::Label::new(RichText::new(body).role(TextRole::Body).color(pal.text_primary)).wrap());
            }
            if title.is_empty() && note.body.trim().is_empty() && note.checklist.is_empty() {
                ui.label(RichText::new("Ghi chú trống").role(TextRole::Body).color(pal.text_muted));
            }
            for item in note.checklist.iter().take(5) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                    if item.checked {
                        ui.painter().rect_filled(rect, Rounding::same(4.0), pal.text_muted);
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, lucide::CHECK, icon_font(10.0), pal.bg_elevated);
                    } else {
                        ui.painter().rect_stroke(rect, Rounding::same(4.0), Stroke::new(1.2_f32, pal.text_secondary));
                    }
                    let text = RichText::new(super::note_board::preview(&item.text, 80)).role(TextRole::Label);
                    let text = if item.checked { text.strikethrough().color(pal.text_muted) } else { text.color(pal.text_primary) };
                    ui.add(egui::Label::new(text).truncate());
                });
            }
            if note.checklist.len() > 5 {
                ui.label(RichText::new(format!("+{} mục", note.checklist.len() - 5)).role(TextRole::Caption).color(pal.text_muted));
            }
            let attached: Vec<_> = self.labels.iter().filter(|label| note.label_ids.contains(&label.id)).collect();
            if self.reminder.is_some() || !note.attachments.is_empty() || !attached.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if let Some(reminder) = &self.reminder {
                        controls::meta(ui, lucide::BELL, reminder, pal.text_secondary);
                    }
                    if !note.attachments.is_empty() {
                        controls::meta(ui, lucide::PAPERCLIP, &note.attachments.len().to_string(), pal.text_secondary);
                    }
                    for label in attached.iter().take(3) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                            ui.painter().circle_filled(rect.center(), 4.0, rgb(label.color));
                            ui.label(RichText::new(super::note_board::preview(&label.name, 24)).role(TextRole::Caption).color(pal.text_secondary));
                        });
                    }
                    if attached.len() > 3 {
                        ui.label(RichText::new(format!("+{}", attached.len() - 3)).role(TextRole::Caption).color(pal.text_muted));
                    }
                });
            }
        });
        let rect = frame.response.rect;
        let response = ui
            .interact(rect, Id::new(("note_card", self.account, note.id)), Sense::click())
            .named(&format!("Mở ghi chú {}", note.title))
            .on_hover_cursor(CursorIcon::PointingHand);
        let stroke = if response.hovered() {
            pal.text_muted
        } else if tinted {
            with_alpha(accent, 140)
        } else {
            pal.border
        };
        ui.painter().set(background, controls::card_shape(rect, 12.0, pal.bg_elevated, stroke));
        if tinted {
            let alpha = if pal.is_dark { 46 } else { 38 };
            ui.painter().set(tint, egui::Shape::rect_filled(rect.shrink(1.0), Rounding::same(11.0), with_alpha(accent, alpha)));
        }
        if note.pinned {
            let corner = rect.right_top() + Vec2::new(-16.0, 16.0);
            ui.painter().text(corner, egui::Align2::CENTER_CENTER, lucide::PIN, icon_font(13.0), pal.text_secondary);
        }
        response
    }
}

/// Color picker for a note: one swatch per color, the chosen one ringed.
fn note_color_swatches(ui: &mut egui::Ui, pal: &ThemePalette, value: &mut NoteColor) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for color in [
            NoteColor::Default,
            NoteColor::Red,
            NoteColor::Orange,
            NoteColor::Yellow,
            NoteColor::Green,
            NoteColor::Blue,
            NoteColor::Purple,
        ] {
            let selected = *value == color;
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, selected, note_color_name(color)));
            let response = response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(note_color_name(color));
            let fill = if color == NoteColor::Default { pal.bg_elevated } else { note_accent(pal, color) };
            ui.painter().circle(rect.center(), 9.0, fill, Stroke::new(1.0_f32, pal.border));
            if selected {
                ui.painter().circle_stroke(rect.center(), 11.5, Stroke::new(2.0_f32, pal.primary));
            } else if response.hovered() {
                ui.painter().circle_stroke(rect.center(), 11.5, Stroke::new(1.0_f32, pal.text_muted));
            }
            if response.clicked() {
                *value = color;
            }
        }
    });
}
