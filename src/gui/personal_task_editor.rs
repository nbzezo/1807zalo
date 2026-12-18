use super::*;
use super::controls;
use crate::personal_tasks::{RelatedKind, RelatedParty};
use crate::task_editor::TaskEditor;

impl ZaloGuiApp {
    pub(super) fn install_task_editor(&mut self, editor: TaskEditor) {
        self.suspend_note_editor_for_task();
        self.clear_task_images();
        self.tasks_ui.files.error.clear();
        self.tasks_ui.editor = Some(editor);
        self.tasks_ui.editor_nonce = self.tasks_ui.editor_nonce.wrapping_add(1);
        self.tasks_ui.confirm_discard = false;
        self.tasks_ui.focus_editor = true;
        self.tasks_ui.related_query.clear();
        self.tasks_ui.pending_source = None;
        self.tasks_ui.open = true;
        self.notes_ui.open = false;
    }

    pub(in crate::gui) fn guard_task_editor(&mut self, exiting: bool) -> bool {
        if self.tasks_ui.editor.is_none() && matches!(self.tasks_ui.retry, Some(TaskJob::Open { .. })) {
            self.tasks_ui.work.cancel();
            self.tasks_ui.loading = false;
            self.tasks_ui.retry = None;
            self.tasks_ui.opener = None;
        }
        if self.task_history_open() {
            self.show_toast("Hãy hoàn tất hoặc hủy chọn tệp hội thoại trước khi rời công việc.");
            return false;
        }
        if self.task_files_busy() || (exiting && !self.tasks_ui.files.requests.is_empty()) {
            self.show_toast("Đang xử lý tệp công việc. Hãy chờ hoàn tất rồi thử lại.");
            return false;
        }
        if self.tasks_ui.files.image_view.is_some() || self.tasks_ui.files.image_loading.is_some() {
            self.show_toast("Hãy đóng ảnh hoặc chờ tải ảnh trước khi rời công việc.");
            return false;
        }
        if let Some(editor) = self.tasks_ui.editor.as_ref() {
            if !editor.dirty() && !self.tasks_ui.loading {
                self.tasks_ui.editor = None;
                self.clear_task_images();
                return true;
            }
            self.tasks_ui.confirm_discard = true;
            self.tasks_ui.open = true;
            return false;
        }
        if exiting && self.tasks_ui.recovery.has_pending() {
            self.show_toast("Còn bản nháp công việc. Đăng nhập đúng tài khoản để lưu hoặc bỏ thay đổi trước khi thoát.");
            return false;
        }
        true
    }

    pub(in crate::gui) fn open_message_task(
        &mut self,
        thread: &str,
        message: &crate::chat::ChatMessage,
        kind: TaskKind,
    ) {
        if !self.flush_personal_note() {
            return;
        }
        let result = (|| -> anyhow::Result<PersonalTask> {
            let import = crate::note_message::MessageImport::new(
                &self.user_uin,
                thread,
                message,
                crate::note_message::is_attachment(message),
            )?;
            let mut task = PersonalTask::new(&self.user_uin, kind)?;
            task.content.title = note_board::preview(
                if import.is_file {
                    &import.source.display_name
                } else {
                    &import.text
                },
                100,
            );
            task.content.source_quote = Some(crate::task_editor::message_quote(if import.is_file { &import.source.display_name } else { &import.text }));
            task.content.description = import.text;
            if let Some(id) = crate::chat::sidebar_sender_id(message) {
                task.related.push(RelatedParty {
                    kind: RelatedKind::Person,
                    id,
                    display_name: message.sender.clone(),
                });
            }
            if let Some(group) = self.threads.iter().find(|t| t.id == thread && t.is_group) {
                task.related.push(RelatedParty {
                    kind: RelatedKind::Group,
                    id: group.id.clone(),
                    display_name: group.name.clone(),
                });
            }
            task.content.source = Some(import.source.clone());
            if import.is_file {
                task.attachments
                    .push(crate::personal_notes::NoteAttachment::Conversation {
                        source: import.source,
                    });
            }
            Ok(task)
        })();
        match result {
            Ok(task) => self.install_task_editor(TaskEditor::new_import(task)),
            Err(error) => self.show_toast(error.to_string()),
        }
    }

    pub(super) fn render_task_editor(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        if self.app_locked || !self.is_logged_in || self.account_switch_in_flight {
            return;
        }
        if self.task_history_open() { self.render_note_file_chooser(ctx); return; }
        if let Some((key, focus)) = self.tasks_ui.files.image_view.clone() {
            if self.image_viewer.as_ref().is_some_and(|viewer| viewer.tex_key == key) { return; }
            self.clear_task_viewer();
            ctx.memory_mut(|memory| memory.request_focus(focus));
            ctx.request_repaint();
            return;
        }
        let Some(mut editor) = self.tasks_ui.editor.take() else {
            return;
        };
        if editor.task.account_id != self.user_uin {
            self.tasks_ui.recovery.retain(editor);
            return;
        }
        self.request_task_previews(&editor.task);
        self.handle_task_file_input(ctx, &editor);
        let menu_was_open = std::mem::take(&mut self.tasks_ui.menu_open);
        let mut menu_open = false;
        let mut close = false;
        let mut discard = false;
        let mut save = false;
        let mut source_jump = None;
        let mut history_opener = None;
        let nonce = self.tasks_ui.editor_nonce;
        let title_id = Id::new(("task_title", &self.user_uin, nonce));
        let heading = match (editor.task.id.is_some(), editor.task.content.kind) {
            (true, TaskKind::Appointment) => "Chi tiết lịch hẹn",
            (true, TaskKind::Work) => "Chi tiết công việc",
            (false, TaskKind::Appointment) => "Lịch hẹn mới",
            (false, TaskKind::Work) => "Công việc mới",
        };
        let pane_id = Id::new(("task_editor", &self.user_uin, nonce));
        let pane = controls::detail_pane(ctx, pal, pane_id, None, |ui| {
            let editable = editor.operation.is_none() && !self.tasks_ui.loading;
            let files_enabled = editable && !self.task_files_busy();
            ui.horizontal(|ui| {
                ui.label(RichText::new(heading).font(role_font_weighted(TextRole::Title, Weight::SemiBold)).color(pal.text_primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if controls::icon_button(ui, pal, lucide::X, "Đóng (Esc)", true).clicked() { close = true; }
                    let history = controls::icon_button(ui, pal, lucide::FOLDER_OPEN, "Tệp trong hội thoại", files_enabled);
                    if history.clicked() { history_opener = Some(history.id); }
                    for (icon, label, mode) in [(lucide::PAPERCLIP, "Đính kèm tệp", attachments::PickMode::Files), (lucide::IMAGE, "Thêm ảnh", attachments::PickMode::Images)] {
                        if controls::icon_button(ui, pal, icon, label, files_enabled).clicked() { self.pick_task_files(mode, None, false); }
                    }
                });
            });
            ui.add_enabled_ui(editable, |ui| {
                controls::segmented(ui, pal, &mut editor.task.content.kind, &[(TaskKind::Work, "Công việc"), (TaskKind::Appointment, "Lịch hẹn")]);
            });
            if self.task_files_busy() { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang chọn hoặc sao chép tệp…").role(TextRole::Label).color(pal.text_secondary)); }); }
            if self.tasks_ui.files.previews_loading { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang tải ảnh xem trước…").role(TextRole::Label).color(pal.text_secondary)); }); }
            if self.tasks_ui.files.file_loading.is_some() { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang mở tệp…").role(TextRole::Label).color(pal.text_secondary)); }); }
            if self.tasks_ui.files.image_loading.is_some() { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang mở ảnh…").role(TextRole::Label).color(pal.text_secondary)); }); }
            if !self.tasks_ui.files.preview_error.is_empty() { controls::notice(ui, pal, controls::Tone::Danger, &self.tasks_ui.files.preview_error, None); }
            if !self.tasks_ui.files.error.is_empty() { controls::notice(ui, pal, controls::Tone::Danger, &self.tasks_ui.files.error, None); }
            if !editor.error.is_empty() { controls::notice(ui, pal, controls::Tone::Danger, &editor.error, None); }
            if editor.operation.is_some() {
                controls::notice(ui, pal, controls::Tone::Warning, "Đã gửi thao tác lưu. Bấm Thử lưu lại để kiểm tra kết quả trước khi sửa tiếp.", None);
            }
            let footer = 48.0;
            let body_height = (ui.available_height() - footer).max(48.0);
            egui::ScrollArea::vertical()
                .id_salt(("task_editor_scroll", nonce))
                .max_height(body_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_enabled_ui(editable, |ui| {
                        ui.horizontal(|ui| {
                            let once = editor.task.content.repeat == crate::personal_tasks::TaskRepeat::Once;
                            let mut done = editor.task.content.state == TaskState::Completed;
                            let check = controls::round_check(ui, pal, &mut done, once, "Đánh dấu hoàn thành");
                            let check = if once { check } else { check.on_hover_text("Mục lặp: hoàn thành từng kỳ trong danh sách hoặc lịch.") };
                            if check.changed() {
                                editor.task.content.state = if done { TaskState::Completed } else { TaskState::Todo };
                            }
                            let title = ui.add(egui::TextEdit::singleline(&mut editor.task.content.title).id(title_id)
                                .frame(false)
                                .font(role_font_weighted(TextRole::Title, Weight::SemiBold))
                                .hint_text("Tiêu đề (bắt buộc)")
                                .desired_width(ui.available_width())).named("Tiêu đề công việc");
                            if self.tasks_ui.focus_editor { title.request_focus(); self.tasks_ui.focus_editor = false; }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                            menu_open |= self.task_badges(ui, pal, &mut editor);
                        });
                        let related_count = editor.task.related.len();
                        if related_count > 0 {
                            let mut remove_party = None;
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                for (index, party) in editor.task.related.iter().enumerate() {
                                    ui.push_id(("related", index), |ui| {
                                        if controls::removable_chip(ui, pal, &party.display_name, None)
                                            .on_hover_text_named(format!("Gỡ {}", party.display_name)).clicked() {
                                            remove_party = Some(index);
                                        }
                                    });
                                }
                            });
                            if let Some(index) = remove_party { editor.task.related.remove(index); }
                        }
                        let missing: Vec<_> = editor.task.label_ids.iter().copied().filter(|id| !self.shared_labels.catalog.iter().any(|label| label.id == *id)).collect();
                        if !missing.is_empty() && controls::notice(ui, pal, controls::Tone::Warning, "Một số nhãn không còn trong danh sách.", Some("Gỡ nhãn không còn tồn tại")) {
                            editor.task.label_ids.retain(|id| !missing.contains(id));
                        }
                        ui.add_space(4.0);
                        let appointment = editor.task.content.kind == TaskKind::Appointment;
                        let start_label = if appointment { "Bắt đầu" } else { "Bắt đầu (tùy chọn)" };
                        let start = controls::property_row(ui, pal, start_label, |ui| controls::date_time_field(ui, pal, &mut editor.start, "Ngày giờ bắt đầu"));
                        let due_label = if appointment { "Kết thúc (bắt buộc)" } else { "Hạn (tùy chọn)" };
                        let due = controls::property_row(ui, pal, due_label, |ui| controls::date_time_field(ui, pal, &mut editor.due, "Ngày giờ kết thúc hoặc hạn hoàn thành"));
                        menu_open |= start.popup_open || due.popup_open;
                        if appointment {
                            controls::property_row(ui, pal, "Địa điểm", |ui| {
                                ui.add(egui::TextEdit::singleline(&mut editor.task.content.location).hint_text("Thêm địa điểm").desired_width(ui.available_width())).named("Địa điểm lịch hẹn");
                            });
                        }
                        controls::section_header(ui, pal, "Mô tả", None, None);
                        ui.add(egui::TextEdit::multiline(&mut editor.task.content.description).hint_text("Thêm ghi chú cho công việc").desired_rows(4).desired_width(ui.available_width())).named("Mô tả công việc");
                        let progress = editor.task.progress();
                        ui.horizontal(|ui| {
                            controls::section_header(ui, pal, "Checklist", None, None);
                            if let Some((done, total)) = progress {
                                ui.label(RichText::new(format!("{done}/{total}")).role(TextRole::Caption).color(pal.text_muted));
                            }
                        });
                        if let Some((done, total)) = progress { controls::progress_bar(ui, pal, done, total); }
                        let mut remove = None;
                        for (index, item) in editor.task.content.checklist.iter_mut().enumerate() {
                            ui.push_id(index, |ui| { ui.horizontal(|ui| {
                                controls::round_check(ui, pal, &mut item.checked, true, "Xong mục checklist");
                                let text = ui.add(egui::TextEdit::singleline(&mut item.text).frame(false).hint_text("Việc cần làm").desired_width((ui.available_width() - 40.0).max(48.0))).named("Nội dung checklist");
                                if item.checked && !text.has_focus() {
                                    ui.painter().hline(text.rect.x_range(), text.rect.center().y, Stroke::new(1.0_f32, pal.text_muted));
                                }
                                if controls::icon_button(ui, pal, lucide::X, "Gỡ mục checklist", true).clicked() { remove = Some(index); }
                            }); });
                        }
                        if let Some(index) = remove { editor.task.content.checklist.remove(index); }
                        if controls::text_button(ui, pal, Some(lucide::PLUS), "Thêm mục", true).clicked() {
                            editor.task.content.checklist.push(crate::personal_notes::ChecklistItem { text: String::new(), checked: false });
                        }
                        if !editor.task.attachments.is_empty() {
                            controls::section_header(ui, pal, "Tệp", Some(editor.task.attachments.len()), None);
                            let has_images = editor.task.attachments.iter().any(|file| matches!(file, crate::personal_notes::NoteAttachment::LocalCopy { is_image: true, .. }));
                            if has_images && controls::text_button(ui, pal, Some(lucide::REFRESH), "Tải lại ảnh xem trước", !self.tasks_ui.files.previews_loading).clicked() { self.tasks_ui.files.previews_requested = false; }
                        }
                        let mut remove_file = None;
                        for (index, file) in editor.task.attachments.iter().enumerate() {
                            ui.push_id(("task_attachment", index), |ui| {
                                if let crate::personal_notes::NoteAttachment::Conversation { source } = file {
                                    if super::super::personal_notes::render_note_source(ui, &self.threads, source) { source_jump = Some(source.clone()); }
                                    if controls::text_button(ui, pal, None, "Gỡ tệp", true).clicked() { remove_file = Some(index); }
                                    return;
                                }
                                ui.horizontal_wrapped(|ui| {
                                    if let crate::personal_notes::NoteAttachment::LocalCopy { relative_path, display_name, is_image } = file {
                                        if let Some(texture) = self.tasks_ui.files.previews.get(relative_path) {
                                            ui.add(egui::Image::new(texture).max_size(Vec2::splat(96.0)).rounding(Rounding::same(8.0))).on_hover_text(display_name);
                                        } else {
                                            ui.label(RichText::new(lucide::PAPERCLIP).font(icon_font(14.0)).color(pal.text_secondary));
                                        }
                                        ui.label(RichText::new(display_name).role(TextRole::Label).color(pal.text_primary));
                                        if controls::text_button(ui, pal, None, "Mở tệp", self.tasks_ui.files.file_loading.is_none()).clicked() {
                                            if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::ResolveNoteFile { task: true, permit: self.notes_ui.image_work.permit(), account: self.user_uin.clone(), nonce, relative: relative_path.clone() }).is_ok()) {
                                                self.tasks_ui.files.file_loading = Some(relative_path.clone());
                                            } else { self.tasks_ui.files.error = "Chưa gửi được yêu cầu mở tệp. Hãy thử lại.".into(); }
                                        }
                                        if *is_image {
                                            let response = controls::text_button(ui, pal, None, "Xem ảnh lớn", self.tasks_ui.files.image_loading.is_none());
                                            if response.clicked() {
                                                if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::LoadNoteImage { task: true, permit: self.notes_ui.image_work.permit(), account: self.user_uin.clone(), nonce, relative: relative_path.clone() }).is_ok()) {
                                                    self.tasks_ui.files.image_loading = Some(relative_path.clone());
                                                    self.tasks_ui.files.image_opener = Some(response.id);
                                                } else { self.tasks_ui.files.error = "Chưa gửi được yêu cầu mở ảnh. Hãy thử lại.".into(); }
                                            }
                                        }
                                    }
                                    if controls::text_button(ui, pal, None, "Gỡ tệp", true).clicked() { remove_file = Some(index); }
                                });
                            });
                        }
                        if let Some(index) = remove_file {
                            if let crate::personal_notes::NoteAttachment::LocalCopy { relative_path, .. } = &editor.task.attachments[index] {
                                self.tasks_ui.files.previews.remove(relative_path);
                            }
                            editor.task.attachments.remove(index);
                        }
                        if let Some(source) = editor.task.content.source.clone() {
                            controls::section_header(ui, pal, "Tin gốc", None, None);
                            if let Some(quote) = &editor.task.content.source_quote {
                                egui::Frame::none().fill(pal.bg_input_track).rounding(Rounding::same(8.0)).inner_margin(Margin::symmetric(10.0, 8.0)).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(RichText::new(quote).role(TextRole::Body).color(pal.text_secondary));
                                });
                            }
                            if super::super::personal_notes::render_note_source(ui, &self.threads, &source) { source_jump = Some(source); }
                            if controls::text_button(ui, pal, None, "Gỡ nguồn tin nhắn", true).clicked() { editor.task.content.source = None; editor.task.content.source_quote = None; }
                        }
                        ui.label(RichText::new("Có thể kéo tệp vào đây hoặc dán ảnh/tệp bằng Ctrl+V. Xem trước tối đa 24 ảnh; các ảnh khác vẫn mở lớn từng ảnh.").role(TextRole::Caption).color(pal.text_muted));
                    });
                });
            ui.separator();
            ui.horizontal(|ui| {
                let status = if self.tasks_ui.loading {
                    ui.spinner();
                    "Đang lưu…"
                } else if editor.operation.is_some() {
                    "Chờ kiểm tra lần lưu trước"
                } else if editor.dirty() {
                    "Có thay đổi chưa lưu"
                } else {
                    ""
                };
                ui.label(RichText::new(status).role(TextRole::Caption).color(pal.text_muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if editor.operation.is_some() { "Thử lưu lại" } else { "Lưu" };
                    if controls::primary_button(ui, pal, label, !self.tasks_ui.loading && !self.task_files_busy()).on_hover_text("Ctrl+S").clicked() { save = true; }
                    if controls::secondary_button(ui, pal, "Hủy", true).clicked() { close = true; }
                });
            });
        });
        close |= pane.scrim_clicked;
        if self.tasks_ui.confirm_discard {
            let spec = controls::Confirm {
                title: "Bỏ thay đổi chưa lưu?",
                body: "Các thay đổi chưa lưu sẽ mất. Lần lưu đã gửi có thể vẫn hoàn tất; đóng công việc không hoàn tác dữ liệu đã lưu.",
                confirm: "Bỏ thay đổi",
                cancel: "Tiếp tục chỉnh sửa",
                danger: true,
                enabled: !self.tasks_ui.loading && !self.task_files_busy(),
            };
            match controls::confirm_dialog(ctx, pal, Id::new(("task_discard", nonce)), &spec) {
                Some(true) => discard = true,
                Some(false) => {
                    self.tasks_ui.confirm_discard = false;
                    self.tasks_ui.pending_source = None;
                }
                None => {}
            }
        }
        let escape =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        self.tasks_ui.menu_open = menu_open;
        if escape && menu_was_open {
            ctx.memory_mut(|memory| memory.close_popup());
        } else if escape {
            close = true;
        }
        save |= ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::S));
        let job = if save && !self.tasks_ui.loading && !self.task_files_busy() {
            match editor.prepare_save() {
                Ok((token, task)) => {
                    editor.error.clear();
                    Some(TaskJob::Save { task: Box::new(task), token })
                }
                Err(error) => {
                    editor.error = error.to_string();
                    None
                }
            }
        } else {
            None
        };
        if close || source_jump.is_some() {
            if editor.dirty() {
                self.tasks_ui.confirm_discard = true;
                self.tasks_ui.pending_source = source_jump.take();
            } else if !self.tasks_ui.loading && !self.task_files_busy() {
                discard = true;
            }
        }
        if job.is_some() {
            discard = false;
        }
        if discard && !self.tasks_ui.loading && !self.task_files_busy() {
            self.tasks_ui.work.cancel();
            self.tasks_ui.retry = None;
            self.queue_task_file_cleanup(&editor.task.account_id, editor.file_candidates.clone());
            self.clear_task_images();
            self.tasks_ui.confirm_discard = false;
            if let Some(opener) = self.tasks_ui.opener.take() {
                ctx.memory_mut(|m| m.request_focus(opener));
            }
            if let Some(source) = source_jump.or_else(|| self.tasks_ui.pending_source.take()) {
                let thread = self.threads.iter().find(|t| t.id == source.thread_id);
                let unavailable = self.threads.iter().filter(|thread| thread.id == source.thread_id).take(2).count() > 1 || thread.is_none_or(|thread| {
                    let mut matches = thread.messages.iter().filter(|message| {
                        crate::message_navigation::message_matches_reference(
                            message,
                            &source.message_id,
                        )
                    });
                    let first = matches.next();
                    matches.next().is_some() || first.is_some_and(crate::note_message::unavailable)
                });
                if unavailable {
                    self.show_toast("Tin gốc chưa khả dụng. Hãy đồng bộ và thử lại.");
                } else {
                    self.tasks_ui.open = false;
                    self.jump_to_reminder(&source.thread_id, &source.message_id);
                }
            }
        } else {
            self.tasks_ui.editor = Some(editor);
        }
        if let Some(job) = job {
            self.send_task_job(job);
        } else if let Some(opener) = history_opener {
            if self.tasks_ui.editor.is_some() { self.open_task_history(self.tasks_ui.editor_nonce, opener); }
        }
    }

    /// Property badges under the title: state, priority, labels, reminder and repeat, related
    /// people. Each opens its editor in a popover. Returns true while one is open.
    fn task_badges(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, editor: &mut TaskEditor) -> bool {
        use crate::personal_tasks::TaskRepeat;
        let mut open = false;
        let content = &mut editor.task.content;
        let once = content.repeat == TaskRepeat::Once;
        let state = controls::badge_popover(ui, pal, lucide::CIRCLE_DOT, state_name(content.state), true, |ui| {
            for state in [TaskState::Todo, TaskState::Doing, TaskState::Waiting, TaskState::Completed, TaskState::Cancelled] {
                let allowed = !state.terminal() || once;
                let item = ui.add_enabled(allowed, egui::SelectableLabel::new(content.state == state, state_name(state)));
                if item.clicked() {
                    content.state = state;
                    ui.memory_mut(|memory| memory.close_popup());
                }
            }
            if !once {
                ui.label(RichText::new("Mục lặp: hoàn thành hoặc hủy từng kỳ trong danh sách hoặc lịch.").role(TextRole::Caption).color(pal.text_muted));
            }
        });
        open |= state.open;
        let priority = controls::badge_popover(ui, pal, lucide::FLAG, &format!("Ưu tiên {}", priority_name(content.priority).to_lowercase()), true, |ui| {
            for priority in [TaskPriority::Urgent, TaskPriority::High, TaskPriority::Medium, TaskPriority::Low] {
                if ui.selectable_label(content.priority == priority, priority_name(priority)).clicked() {
                    content.priority = priority;
                    ui.memory_mut(|memory| memory.close_popup());
                }
            }
        });
        open |= priority.open;
        let label_names: Vec<&str> = self.shared_labels.catalog.iter().filter(|label| editor.task.label_ids.contains(&label.id)).map(|label| label.name.as_str()).collect();
        let label_text = match label_names.len() {
            0 => "Nhãn".to_owned(),
            1 | 2 => label_names.join(", "),
            count => format!("{}, +{}", label_names[..2].join(", "), count - 2),
        };
        let catalog = &self.shared_labels.catalog;
        let label_ids = &mut editor.task.label_ids;
        let labels = controls::badge_popover(ui, pal, lucide::TAG, &label_text, !label_ids.is_empty(), |ui| {
            if catalog.is_empty() {
                ui.label(RichText::new("Chưa có nhãn. Tạo nhãn trong Quản lý phân loại.").role(TextRole::Label).color(pal.text_secondary));
            }
            for label in catalog {
                let mut selected = label_ids.contains(&label.id);
                if shared_labels::label_checkbox(ui, label, &mut selected) {
                    label_ids.retain(|id| *id != label.id);
                    if selected { label_ids.push(label.id); }
                }
            }
        });
        open |= labels.open;
        let content = &mut editor.task.content;
        let remind = match content.remind_before_ms {
            None => None,
            Some(0) => Some("Nhắc đúng giờ".to_owned()),
            Some(ms) if ms % 3_600_000 == 0 => Some(format!("Nhắc trước {} giờ", ms / 3_600_000)),
            Some(ms) => Some(format!("Nhắc trước {} phút", ms / 60_000)),
        };
        let repeat_set = content.repeat != TaskRepeat::Once;
        let schedule_text = match (&remind, repeat_set) {
            (None, false) => "Nhắc & lặp".to_owned(),
            (Some(remind), false) => remind.clone(),
            (None, true) => repeat_name(content.repeat).to_owned(),
            (Some(remind), true) => format!("{remind} · {}", repeat_name(content.repeat).to_lowercase()),
        };
        let schedule = controls::badge_popover(ui, pal, lucide::BELL, &schedule_text, remind.is_some() || repeat_set, |ui| {
            ui.set_max_width(320.0);
            ui.label(RichText::new("Lặp lại").role(TextRole::Label).color(pal.text_muted));
            controls::segmented(ui, pal, &mut content.repeat, &[(TaskRepeat::Once, "Một lần"), (TaskRepeat::Daily, "Hằng ngày"), (TaskRepeat::Weekly, "Hằng tuần"), (TaskRepeat::Monthly, "Hằng tháng")]);
            ui.label(RichText::new("Đổi mốc hoặc quy tắc lặp sẽ bắt đầu lịch mới và bỏ trạng thái các kỳ cũ.").role(TextRole::Caption).color(pal.text_muted));
            ui.label(RichText::new("Nhắc trước").role(TextRole::Label).color(pal.text_muted));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                if controls::filter_chip(ui, pal, content.remind_before_ms.is_none(), "Không nhắc", None).clicked() {
                    content.remind_before_ms = None;
                }
                for (minutes, label) in [(5_i64, "5 phút"), (15, "15 phút"), (30, "30 phút"), (60, "1 giờ")] {
                    let value = Some(minutes * 60_000);
                    if controls::filter_chip(ui, pal, content.remind_before_ms == value, label, None).clicked() {
                        content.remind_before_ms = value;
                    }
                }
            });
            if let Some(offset) = content.remind_before_ms {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Tùy chỉnh").role(TextRole::Label).color(pal.text_secondary));
                    let mut minutes = offset / 60_000;
                    if ui.add(egui::DragValue::new(&mut minutes).range(0..=i64::MAX / 60_000).suffix(" phút")).named("Số phút nhắc trước").changed() { content.remind_before_ms = minutes.checked_mul(60_000); }
                });
            }
            ui.label(RichText::new("Công việc tính theo hạn (hoặc bắt đầu nếu chưa có hạn); lịch hẹn tính theo giờ bắt đầu. Cần bật thông báo và để ứng dụng chạy để nhận nhắc.").role(TextRole::Caption).color(pal.text_muted));
        });
        open |= schedule.open;
        let related_text = match editor.task.related.len() {
            0 => "Liên quan".to_owned(),
            count => format!("Liên quan · {count}"),
        };
        let threads = &self.threads;
        let send2me = &self.send2me_id;
        let query_text = &mut self.tasks_ui.related_query;
        let related = &mut editor.task.related;
        let people = controls::badge_popover(ui, pal, lucide::USERS, &related_text, !related.is_empty(), |ui| {
            ui.set_max_width(320.0);
            ui.add(egui::TextEdit::singleline(query_text).hint_text("Tìm tên trong danh bạ và nhóm").desired_width(ui.available_width())).named("Tìm cá nhân và nhóm liên quan");
            let query = query_text.trim().to_lowercase();
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                let mut seen = std::collections::HashSet::new();
                for thread in threads.iter().filter(|t| t.id != *send2me && t.name.to_lowercase().contains(&query))
                    .filter(|t| seen.insert((t.is_group, t.id.clone()))).take(48) {
                    let kind = if thread.is_group { RelatedKind::Group } else { RelatedKind::Person };
                    let mut selected = related.iter().any(|p| p.kind == kind && p.id == thread.id);
                    let text = format!("{} · {}", if thread.is_group { "Nhóm" } else { "Cá nhân" }, thread.name);
                    if outlined_checkbox(ui, &mut selected, text).on_hover_text(&thread.id).changed() {
                        related.retain(|p| !(p.kind == kind && p.id == thread.id));
                        if selected { related.push(RelatedParty { kind, id: thread.id.clone(), display_name: thread.name.clone() }); }
                    }
                }
            });
            ui.label(RichText::new("Tối đa 48 kết quả từ danh bạ và nhóm đã tải. Nhập tên để thu hẹp.").role(TextRole::Caption).color(pal.text_muted));
        });
        open |= people.open;
        open
    }
}
