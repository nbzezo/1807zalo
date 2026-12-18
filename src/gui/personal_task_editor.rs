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
        let mut open = true;
        let mut source_jump = None;
        let mut history_opener = None;
        let screen = ctx.screen_rect();
        egui::Area::new(Id::new("task_editor_scrim"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, response) =
                    ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
                ui.painter().rect_filled(rect, Rounding::ZERO, pal.scrim);
                if response.clicked() {
                    close = true;
                }
            });
        let title_id = Id::new(("task_title", &self.user_uin, self.tasks_ui.editor_nonce));
        let heading = match (editor.task.id.is_some(), editor.task.content.kind) {
            (true, TaskKind::Appointment) => "Chi tiết lịch hẹn",
            (true, TaskKind::Work) => "Chi tiết công việc",
            (false, TaskKind::Appointment) => "Lịch hẹn mới",
            (false, TaskKind::Work) => "Công việc mới",
        };
        controls::drawer(heading, Id::new(("task_editor", &self.user_uin, self.tasks_ui.editor_nonce)), screen)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                ui.horizontal_wrapped(|ui| {
                    if controls::primary_button(ui, pal, if editor.operation.is_some() { "Thử lưu lại" } else { "Lưu" }, !self.tasks_ui.loading && !self.task_files_busy()).clicked() { save = true; }
                    if controls::secondary_button(ui, pal, "Hủy", true).clicked() { close = true; }
                    if self.tasks_ui.loading { ui.spinner(); ui.label("Đang lưu…"); }
                    let files_enabled = editor.operation.is_none() && !self.tasks_ui.loading && !self.task_files_busy();
                    for (icon, label, mode) in [(lucide::IMAGE, "Thêm ảnh", attachments::PickMode::Images), (lucide::PAPERCLIP, "Đính kèm tệp", attachments::PickMode::Files)] {
                        if controls::icon_button(ui, pal, icon, label, files_enabled).clicked() { self.pick_task_files(mode, None, false); }
                    }
                    let history = controls::icon_button(ui, pal, lucide::FOLDER_OPEN, "Tệp trong hội thoại", files_enabled);
                    if history.clicked() { history_opener = Some(history.id); }
                    if self.task_files_busy() { ui.spinner(); ui.label("Đang chọn hoặc sao chép tệp…"); }
                });
                if self.tasks_ui.files.previews_loading { ui.spinner(); ui.label("Đang tải ảnh xem trước…"); }
                if !self.tasks_ui.files.preview_error.is_empty() { ui.label(RichText::new(&self.tasks_ui.files.preview_error).color(pal.danger_text).role(TextRole::Body)); }
                let has_images = editor.task.attachments.iter().any(|file| matches!(file, crate::personal_notes::NoteAttachment::LocalCopy { is_image: true, .. }));
                if has_images && ui.add_enabled(!self.tasks_ui.files.previews_loading, egui::Button::new("Tải lại ảnh xem trước")).clicked() { self.tasks_ui.files.previews_requested = false; }
                if self.tasks_ui.files.file_loading.is_some() { ui.spinner(); ui.label("Đang mở tệp…"); }
                if self.tasks_ui.files.image_loading.is_some() { ui.spinner(); ui.label("Đang mở ảnh…"); }
                if !self.tasks_ui.files.error.is_empty() { ui.label(RichText::new(&self.tasks_ui.files.error).color(pal.danger_text).role(TextRole::Body)); }
                if !editor.error.is_empty() { controls::notice(ui, pal, controls::Tone::Danger, &editor.error, None); }
                if editor.operation.is_some() {
                    ui.label("Đã gửi thao tác lưu. Thử lại để kiểm tra kết quả trước khi sửa tiếp.");
                }
                if self.tasks_ui.confirm_discard {
                    ui.label("Bỏ thay đổi chưa lưu? Lần lưu đã gửi có thể vẫn hoàn tất; đóng popup không hoàn tác dữ liệu đã lưu.");
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(!self.tasks_ui.loading && !self.task_files_busy(), egui::Button::new("Bỏ thay đổi")).clicked() { discard = true; }
                        if ui.button("Tiếp tục chỉnh sửa").clicked() { self.tasks_ui.confirm_discard = false; self.tasks_ui.pending_source = None; }
                    });
                }
                ui.separator();
                egui::ScrollArea::vertical().id_salt(("task_editor_scroll", self.tasks_ui.editor_nonce))
                    .max_height((screen.height() - 260.0).max(48.0)).show(ui, |ui| {
                        ui.add_enabled_ui(editor.operation.is_none() && !self.tasks_ui.loading, |ui| {
                            let title = ui.add(egui::TextEdit::singleline(&mut editor.task.content.title).id(title_id)
                                .font(role_font_weighted(TextRole::Title, Weight::SemiBold))
                                .hint_text("Tiêu đề (bắt buộc)")
                                .desired_width(ui.available_width())).named("Tiêu đề công việc");
                            if self.tasks_ui.focus_editor { title.request_focus(); self.tasks_ui.focus_editor = false; }
                            controls::property_row(ui, pal, "Loại", |ui| {
                                controls::segmented(ui, pal, &mut editor.task.content.kind, &[(TaskKind::Work, "Công việc"), (TaskKind::Appointment, "Lịch hẹn")]);
                            });
                            controls::property_row(ui, pal, "Trạng thái", |ui| {
                                ui.menu_button(state_name(editor.task.content.state), |ui| {
                                    menu_open = true;
                                    for state in [TaskState::Todo, TaskState::Doing, TaskState::Waiting, TaskState::Completed, TaskState::Cancelled] {
                                        ui.add_enabled_ui(!state.terminal() || editor.task.content.repeat == crate::personal_tasks::TaskRepeat::Once, |ui| {
                                            ui.selectable_value(&mut editor.task.content.state, state, state_name(state));
                                        });
                                    }
                                });
                            });
                            controls::property_row(ui, pal, "Ưu tiên", |ui| {
                                ui.menu_button(priority_name(editor.task.content.priority), |ui| {
                                    menu_open = true;
                                    for priority in [TaskPriority::Urgent, TaskPriority::High, TaskPriority::Medium, TaskPriority::Low] {
                                        ui.selectable_value(&mut editor.task.content.priority, priority, priority_name(priority));
                                    }
                                });
                            });
                            let label_names: Vec<&str> = self.shared_labels.catalog.iter().filter(|label| editor.task.label_ids.contains(&label.id)).map(|label| label.name.as_str()).collect();
                            let label_text = match label_names.len() {
                                0 => "Chọn nhãn".to_owned(),
                                1 | 2 => label_names.join(", "),
                                count => format!("{}, +{}", label_names[..2].join(", "), count - 2),
                            };
                            controls::property_row(ui, pal, "Nhãn", |ui| {
                                ui.menu_button(label_text, |ui| {
                                    menu_open = true;
                                    for label in &self.shared_labels.catalog {
                                        let mut selected = editor.task.label_ids.contains(&label.id);
                                        if shared_labels::label_checkbox(ui, label, &mut selected) {
                                            editor.task.label_ids.retain(|id| *id != label.id);
                                            if selected { editor.task.label_ids.push(label.id); }
                                        }
                                    }
                                });
                            });
                            ui.label(RichText::new("Mô tả").role(TextRole::Label).color(pal.text_muted));
                            ui.add(egui::TextEdit::multiline(&mut editor.task.content.description).hint_text("Thêm ghi chú cho công việc").desired_rows(4).desired_width(ui.available_width())).named("Mô tả công việc");
                            let missing: Vec<_> = editor.task.label_ids.iter().copied().filter(|id| !self.shared_labels.catalog.iter().any(|label| label.id == *id)).collect();
                            if !missing.is_empty() {
                                ui.label("Một số nhãn không còn trong danh sách.");
                                if ui.button("Gỡ nhãn không còn tồn tại").clicked() { editor.task.label_ids.retain(|id| !missing.contains(id)); }
                            }
                            let appointment = editor.task.content.kind == TaskKind::Appointment;
                            let start_label = if appointment { "Bắt đầu" } else { "Bắt đầu (tùy chọn)" };
                            let start = controls::property_row(ui, pal, start_label, |ui| controls::date_time_field(ui, pal, &mut editor.start, "Ngày giờ bắt đầu"));
                            let due_label = if appointment { "Kết thúc (bắt buộc)" } else { "Hạn (tùy chọn)" };
                            let due = controls::property_row(ui, pal, due_label, |ui| controls::date_time_field(ui, pal, &mut editor.due, "Ngày giờ kết thúc hoặc hạn hoàn thành"));
                            menu_open |= start.popup_open || due.popup_open;
                            if editor.task.content.kind == TaskKind::Appointment {
                                controls::property_row(ui, pal, "Địa điểm", |ui| {
                                    ui.add(egui::TextEdit::singleline(&mut editor.task.content.location).hint_text("Thêm địa điểm").desired_width(ui.available_width())).named("Địa điểm lịch hẹn");
                                });
                            }
                            ui.separator();
                            controls::section_header(ui, pal, "Lặp và nhắc lịch", None, None);
                            controls::segmented(ui, pal, &mut editor.task.content.repeat, &[(crate::personal_tasks::TaskRepeat::Once, "Một lần"), (crate::personal_tasks::TaskRepeat::Daily, "Hằng ngày"), (crate::personal_tasks::TaskRepeat::Weekly, "Hằng tuần"), (crate::personal_tasks::TaskRepeat::Monthly, "Hằng tháng")]);
                            ui.label(RichText::new("Đổi mốc hoặc quy tắc lặp sẽ bắt đầu lịch mới và bỏ trạng thái các kỳ cũ.").role(TextRole::Caption).color(pal.text_muted));
                            controls::property_row(ui, pal, "Nhắc trước", |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if controls::filter_chip(ui, pal, editor.task.content.remind_before_ms.is_none(), "Không nhắc", None).clicked() {
                                        editor.task.content.remind_before_ms = None;
                                    }
                                    for (minutes, label) in [(5_i64, "5 phút"), (15, "15 phút"), (30, "30 phút"), (60, "1 giờ")] {
                                        let value = Some(minutes * 60_000);
                                        if controls::filter_chip(ui, pal, editor.task.content.remind_before_ms == value, label, None).clicked() {
                                            editor.task.content.remind_before_ms = value;
                                        }
                                    }
                                    if let Some(offset) = editor.task.content.remind_before_ms {
                                        let mut minutes = offset / 60_000;
                                        if ui.add(egui::DragValue::new(&mut minutes).range(0..=i64::MAX / 60_000).suffix(" phút")).named("Số phút nhắc trước").changed() { editor.task.content.remind_before_ms = minutes.checked_mul(60_000); }
                                    }
                                });
                            });
                            ui.label(RichText::new("Công việc tính theo hạn (hoặc bắt đầu nếu chưa có hạn); lịch hẹn tính theo giờ bắt đầu. Cần bật thông báo và để ứng dụng chạy để nhận nhắc.").role(TextRole::Caption).color(pal.text_muted));
                            ui.separator();
                            controls::section_header(ui, pal, "Cá nhân và nhóm liên quan", Some(editor.task.related.len()), None);
                            ui.add(egui::TextEdit::singleline(&mut self.tasks_ui.related_query).hint_text("Tìm tên trong danh bạ và nhóm").desired_width(ui.available_width())).named("Tìm cá nhân và nhóm liên quan");
                            let query = self.tasks_ui.related_query.trim().to_lowercase();
                            ui.menu_button("Chọn cá nhân hoặc nhóm", |ui| {
                                menu_open = true;
                                egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                                    let mut seen = std::collections::HashSet::new();
                                    for thread in self.threads.iter().filter(|t| t.id != self.send2me_id && t.name.to_lowercase().contains(&query))
                                        .filter(|t| seen.insert((t.is_group, t.id.clone()))).take(48) {
                                        let kind = if thread.is_group { RelatedKind::Group } else { RelatedKind::Person };
                                        let mut selected = editor.task.related.iter().any(|p| p.kind == kind && p.id == thread.id);
                                        if outlined_checkbox(ui, &mut selected, format!("{} · {} · {}", if thread.is_group { "Nhóm" } else { "Cá nhân" }, thread.name, thread.id)).changed() {
                                            editor.task.related.retain(|p| !(p.kind == kind && p.id == thread.id));
                                            if selected { editor.task.related.push(RelatedParty { kind, id: thread.id.clone(), display_name: thread.name.clone() }); }
                                        }
                                    }
                                });
                                ui.label("Tối đa 48 kết quả từ danh bạ và nhóm đã tải. Nhập tên để thu hẹp.");
                            });
                            let mut remove_party = None;
                            ui.horizontal_wrapped(|ui| {
                                for (index, party) in editor.task.related.iter().enumerate() {
                                    ui.push_id(index, |ui| {
                                        let icon = if party.kind == RelatedKind::Group { lucide::USERS } else { lucide::USER };
                                        controls::meta(ui, icon, &party.display_name, pal.text_primary);
                                        if controls::icon_button(ui, pal, lucide::X, &format!("Gỡ {}", party.display_name), true).clicked() { remove_party = Some(index); }
                                    });
                                }
                            });
                            if let Some(index) = remove_party { editor.task.related.remove(index); }
                            ui.separator();
                            let progress = editor.task.progress().map(|(done, total)| format!("{done}/{total}"));
                            ui.horizontal(|ui| {
                                controls::section_header(ui, pal, "Checklist", None, None);
                                if let Some(progress) = &progress { ui.label(RichText::new(progress).role(TextRole::Caption).color(pal.text_muted)); }
                            });
                            let mut remove = None;
                            for (index, item) in editor.task.content.checklist.iter_mut().enumerate() {
                                ui.push_id(index, |ui| { ui.horizontal(|ui| {
                                    controls::round_check(ui, pal, &mut item.checked, true, "Xong mục checklist");
                                    ui.add(egui::TextEdit::singleline(&mut item.text).hint_text("Việc cần làm").desired_width((ui.available_width() - 40.0).max(48.0))).named("Nội dung checklist");
                                    if controls::icon_button(ui, pal, lucide::X, "Gỡ mục checklist", true).clicked() { remove = Some(index); }
                                }); });
                            }
                            if let Some(index) = remove { editor.task.content.checklist.remove(index); }
                            if ui.button("Thêm mục checklist").clicked() { editor.task.content.checklist.push(crate::personal_notes::ChecklistItem { text: String::new(), checked: false }); }
                            if let Some(source) = editor.task.content.source.clone() {
                                if let Some(quote) = &editor.task.content.source_quote {
                                    ui.group(|ui| { ui.label("Trích dẫn từ tin gốc"); ui.label(quote); });
                                }
                                if super::super::personal_notes::render_note_source(ui, &self.threads, &source) { source_jump = Some(source); }
                                if ui.button("Gỡ nguồn tin nhắn").clicked() { editor.task.content.source = None; editor.task.content.source_quote = None; }
                            }
                            let mut remove_file = None;
                            for (index, file) in editor.task.attachments.iter().enumerate() {
                                ui.push_id(("task_attachment", index), |ui| {
                                    if let crate::personal_notes::NoteAttachment::Conversation { source } = file {
                                        if super::super::personal_notes::render_note_source(ui, &self.threads, source) { source_jump = Some(source.clone()); }
                                        if ui.button("Gỡ tệp").clicked() { remove_file = Some(index); }
                                        return;
                                    }
                                    ui.horizontal_wrapped(|ui| {
                                        if let crate::personal_notes::NoteAttachment::LocalCopy { relative_path, display_name, is_image } = file {
                                            if let Some(texture) = self.tasks_ui.files.previews.get(relative_path) {
                                                ui.add(egui::Image::new(texture).max_size(Vec2::splat(128.0))).on_hover_text(display_name);
                                            }
                                            ui.label(display_name);
                                            if ui.add_enabled(self.tasks_ui.files.file_loading.is_none(), egui::Button::new("Mở tệp")).clicked() {
                                                if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::ResolveNoteFile { task: true, permit: self.notes_ui.image_work.permit(), account: self.user_uin.clone(), nonce: self.tasks_ui.editor_nonce, relative: relative_path.clone() }).is_ok()) {
                                                    self.tasks_ui.files.file_loading = Some(relative_path.clone());
                                                } else { self.tasks_ui.files.error = "Chưa gửi được yêu cầu mở tệp. Hãy thử lại.".into(); }
                                            }
                                            if *is_image {
                                                let response = ui.add_enabled(self.tasks_ui.files.image_loading.is_none(), egui::Button::new("Xem ảnh lớn"));
                                                if response.clicked() {
                                                    if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::LoadNoteImage { task: true, permit: self.notes_ui.image_work.permit(), account: self.user_uin.clone(), nonce: self.tasks_ui.editor_nonce, relative: relative_path.clone() }).is_ok()) {
                                                        self.tasks_ui.files.image_loading = Some(relative_path.clone());
                                                        self.tasks_ui.files.image_opener = Some(response.id);
                                                    } else { self.tasks_ui.files.error = "Chưa gửi được yêu cầu mở ảnh. Hãy thử lại.".into(); }
                                                }
                                            }
                                        }
                                        if ui.button("Gỡ tệp").clicked() { remove_file = Some(index); }
                                    });
                                });
                            }
                            if let Some(index) = remove_file {
                                if let crate::personal_notes::NoteAttachment::LocalCopy { relative_path, .. } = &editor.task.attachments[index] {
                                    self.tasks_ui.files.previews.remove(relative_path);
                                }
                                editor.task.attachments.remove(index);
                            }
                            ui.label("Có thể kéo tệp hoặc dán ảnh/tệp bằng Ctrl+V. Xem trước tối đa 24 ảnh; các ảnh khác vẫn mở lớn từng ảnh.");
                        });
                    });
            });
        let escape =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        self.tasks_ui.menu_open = menu_open;
        if escape && !menu_was_open {
            if self.tasks_ui.confirm_discard {
                self.tasks_ui.confirm_discard = false;
                self.tasks_ui.pending_source = None;
            } else {
                close = true;
            }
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
        if close || !open || source_jump.is_some() {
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
                    self.show_toast("Tin gốc chưa khả dụng. Hãy đồng bộ và thử lại. Đóng popup không hoàn tác dữ liệu đã lưu.");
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
}
