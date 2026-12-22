use super::*;
use super::controls;
use crate::personal_tasks::{RelatedKind, RelatedParty};
use crate::task_editor::TaskEditor;

impl ZaloGuiApp {
    pub(in crate::gui) fn install_task_editor(&mut self, editor: TaskEditor) {
        self.suspend_note_editor_for_task();
        self.clear_task_images();
        self.tasks_ui.files.error.clear();
        self.tasks_ui.editor = Some(editor);
        self.tasks_ui.editor_nonce = self.tasks_ui.editor_nonce.wrapping_add(1);
        self.tasks_ui.confirm_discard = false;
        self.tasks_ui.focus_editor = true;
        self.tasks_ui.related_query.clear();
        self.tasks_ui.label_query.clear();
        self.tasks_ui.focus_check = None;
        self.tasks_ui.pending_dismissed = false;
        self.tasks_ui.pending_source = None;
        self.page = Page::Tasks;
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
            self.page = Page::Tasks;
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
            if let Some(group) = self.acct.thread_data.threads.iter().find(|t| t.id == thread && t.is_group) {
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
            if self.acct.dialogs.image_viewer.as_ref().is_some_and(|viewer| viewer.tex_key == key) { return; }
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
        let mut requests = PaneRequests::default();
        let mut sub = SubRequests::default();
        let nonce = self.tasks_ui.editor_nonce;
        let title_id = Id::new(("task_title", &self.user_uin, nonce));
        let appointment = editor.task.content.kind == TaskKind::Appointment;
        let kind_name = if appointment { "Lịch hẹn" } else { "Công việc" };
        let context_line = if editor.task.id.is_none() {
            format!("{kind_name} mới · chưa lưu")
        } else {
            let group = super::task_board::deadline_group(&editor.task, chrono::Utc::now().timestamp_millis(), &chrono::Local);
            let mut line = format!("trong nhóm {}", group.name());
            if editor.task.content.source.is_some() {
                if let Some(created) = chrono::DateTime::from_timestamp_millis(editor.task.created_at_ms) {
                    line.push_str(&format!(" · tạo từ tin nhắn {}", created.with_timezone(&chrono::Local).format("%d/%m")));
                }
            }
            line
        };
        let pane_id = Id::new(("task_editor", &self.user_uin, nonce));
        let window_title = if editor.task.content.title.trim().is_empty() {
            if editor.task.id.is_none() { format!("{kind_name} mới") } else { format!("{kind_name} chưa đặt tên") }
        } else {
            editor.task.content.title.trim().to_owned()
        };
        let spec = controls::PaneSpec { kind: "task", icon: if appointment { lucide::CALENDAR } else { lucide::SQUARE_CHECK }, title: &window_title, width: 760.0, max_content: 1100.0, tint: None, default_pinned: true, action: None };
        let docked = controls::pane_docked(ctx, "task", spec.default_pinned);
        let spec = controls::PaneSpec { action: docked.then_some((lucide::MAXIMIZE_2, "Mở rộng")), ..spec };
        if self.tasks_ui.focus_editor {
            controls::pane_restore(ctx, "task");
        }
        let pane = controls::detail_pane(ctx, pal, pane_id, &spec, |ui| {
            let editable = editor.operation.is_none() && !self.tasks_ui.loading;
            let files_enabled = editable && !self.task_files_busy();
            let source = editor.task.content.source.clone();
            ui.horizontal(|ui| {
                ui.add_enabled_ui(editable, |ui| {
                    controls::segmented(ui, pal, &mut editor.task.content.kind, &[(TaskKind::Work, "Công việc"), (TaskKind::Appointment, "Lịch hẹn")]);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let once = editor.task.content.repeat == crate::personal_tasks::TaskRepeat::Once;
                    let state = &mut editor.task.content.state;
                    let saved = editor.task.id.is_some();
                    let more = controls::icon_popover(ui, pal, lucide::ELLIPSIS, "Thêm thao tác", false, true, |ui| {
                        ui.set_min_width(220.0);
                        if let Some(source) = &source {
                            if controls::menu_item(ui, pal, Some(lucide::EXTERNAL_LINK), "Mở tin gốc", None, true, false).clicked() {
                                source_jump = Some(source.clone());
                                ui.memory_mut(|memory| memory.close_popup());
                            }
                            if controls::menu_item(ui, pal, Some(lucide::UNLINK), "Gỡ liên kết tin gốc", None, editable, false).clicked() {
                                requests.unlink_source = true;
                                ui.memory_mut(|memory| memory.close_popup());
                            }
                            ui.separator();
                        }
                        if controls::menu_item(ui, pal, Some(lucide::PLUS), "Nhân bản công việc", Some("Ctrl+D"), editable && saved, false)
                            .on_disabled_hover_text("Lưu công việc trước khi nhân bản.")
                            .clicked()
                        {
                            requests.duplicate = true;
                            ui.memory_mut(|memory| memory.close_popup());
                        }
                        if controls::menu_item(ui, pal, Some(lucide::COPY), "Sao chép nội dung", None, true, false).clicked() {
                            requests.copy = true;
                            ui.memory_mut(|memory| memory.close_popup());
                        }
                        ui.separator();
                        if *state == TaskState::Cancelled {
                            if controls::menu_item(ui, pal, Some(lucide::CIRCLE_DOT), "Bỏ đánh dấu đã hủy", None, editable, false).clicked() {
                                *state = TaskState::Todo;
                                ui.memory_mut(|memory| memory.close_popup());
                            }
                        } else if controls::menu_item(ui, pal, Some(lucide::BAN), "Đánh dấu đã hủy", None, editable && once, true)
                            .on_disabled_hover_text("Mục lặp: hủy từng kỳ trong danh sách hoặc lịch.")
                            .clicked()
                        {
                            *state = TaskState::Cancelled;
                            ui.memory_mut(|memory| memory.close_popup());
                        }
                        if controls::menu_item(ui, pal, Some(lucide::TRASH_2), "Xóa công việc…", None, editable && saved, true).clicked() {
                            requests.delete = true;
                            ui.memory_mut(|memory| memory.close_popup());
                        }
                    });
                    menu_open |= more.open;
                    if let Some(source) = &source {
                        if controls::icon_button(ui, pal, lucide::EXTERNAL_LINK, "Mở tin gốc", true).clicked() {
                            source_jump = Some(source.clone());
                        }
                    }
                });
            });
            ui.label(RichText::new(&context_line).role(TextRole::Caption).color(pal.text_muted));
            if self.task_files_busy() { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang chọn hoặc sao chép tệp…").role(TextRole::Label).color(pal.text_secondary)); }); }
            if self.tasks_ui.files.previews_loading { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang tải ảnh xem trước…").role(TextRole::Label).color(pal.text_secondary)); }); }
            if self.tasks_ui.files.file_loading.is_some() { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang mở tệp…").role(TextRole::Label).color(pal.text_secondary)); }); }
            if self.tasks_ui.files.image_loading.is_some() { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Đang mở ảnh…").role(TextRole::Label).color(pal.text_secondary)); }); }
            if !self.tasks_ui.files.preview_error.is_empty()
                && controls::notice(ui, pal, controls::Tone::Danger, &self.tasks_ui.files.preview_error, Some("Tải lại ảnh xem trước")) {
                self.tasks_ui.files.previews_requested = false;
            }
            if !self.tasks_ui.files.error.is_empty() { controls::notice(ui, pal, controls::Tone::Danger, &self.tasks_ui.files.error, None); }
            if !editor.error.is_empty() { controls::notice(ui, pal, controls::Tone::Danger, &editor.error, None); }
            let footer = 48.0;
            let body_height = (ui.available_height() - footer).max(48.0);
            egui::ScrollArea::vertical()
                .id_salt(("task_editor_scroll", nonce))
                .max_height(body_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let wide = ui.available_width() >= 680.0;
                    let side_width = 200.0;
                    let main_width = if wide { ui.available_width() - side_width - 16.0 } else { ui.available_width() };
                    ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                    ui.set_width(main_width);
                    ui.add_enabled_ui(editable, |ui| {
                        ui.horizontal(|ui| {
                            let once = editor.task.content.repeat == crate::personal_tasks::TaskRepeat::Once;
                            let mut done = editor.task.content.state == TaskState::Completed;
                            let label = format!("Hoàn thành {}", kind_name.to_lowercase());
                            let check = controls::round_check(ui, pal, &mut done, once, &label);
                            let check = if once { check } else { check.on_hover_text("Mục lặp: hoàn thành từng kỳ trong danh sách hoặc lịch.") };
                            if check.changed() {
                                editor.task.content.state = if done { TaskState::Completed } else { TaskState::Todo };
                            }
                            let title = ui.add(egui::TextEdit::singleline(&mut editor.task.content.title).id(title_id)
                                .frame(false)
                                .font(role_font_weighted(TextRole::Title, Weight::SemiBold))
                                .hint_text("Tiêu đề (bắt buộc)")
                                .desired_width(ui.available_width())).named(&format!("Tiêu đề {}", kind_name.to_lowercase()));
                            if self.tasks_ui.focus_editor { title.request_focus(); self.tasks_ui.focus_editor = false; }
                        });
                        menu_open |= self.task_properties(ui, pal, &mut editor, files_enabled, &mut requests, !wide);
                        let missing: Vec<_> = editor.task.label_ids.iter().copied().filter(|id| !self.acct.profile.shared_labels.catalog.iter().any(|label| label.id == *id)).collect();
                        if !missing.is_empty() && controls::notice(ui, pal, controls::Tone::Warning, "Một số nhãn không còn trong danh sách.", Some("Gỡ nhãn không còn tồn tại")) {
                            editor.task.label_ids.retain(|id| !missing.contains(id));
                        }
                        self.task_place(ui, pal, &mut editor, &mut sub);
                        self.task_after(ui, pal, &mut editor);
                        ui.add_space(4.0);
                        controls::section_header(ui, pal, "Mô tả", None, None);
                        let hint = if appointment { "Thêm ghi chú cho lịch hẹn" } else { "Thêm ghi chú cho công việc" };
                        let stale = self.tasks_ui.desc_blocks.as_ref().is_none_or(|(owner, blocks)| *owner != nonce || crate::note_blocks::to_markdown(blocks) != editor.task.content.description);
                        if stale {
                            self.tasks_ui.desc_blocks = Some((nonce, crate::note_blocks::from_legacy(&editor.task.content.description, &[])));
                        }
                        if let Some((_, blocks)) = self.tasks_ui.desc_blocks.as_mut() {
                            if editor.task.content.description.is_empty() {
                                ui.label(RichText::new(hint).role(TextRole::Caption).color(pal.text_muted));
                            }
                            super::super::note_block_editor::block_editor(ui, pal, blocks, &mut self.tasks_ui.desc_ui, Id::new(("task_description", nonce)));
                            let text = crate::note_blocks::to_markdown(blocks);
                            if text != editor.task.content.description && !(editor.task.content.description.is_empty() && blocks.iter().all(|block| block.is_empty() && block.kind == crate::note_blocks::BlockKind::Text)) {
                                editor.task.content.description = text;
                            }
                        }
                        if !editor.task.content.checklist.is_empty() {
                            self.task_checklist(ui, pal, &mut editor, nonce);
                        }
                        if !editor.task.attachments.is_empty() {
                            if let Some(jump) = self.task_file_grid(ui, pal, &mut editor, nonce, files_enabled, &mut requests) {
                                source_jump = Some(jump);
                            }
                        }
                        if let Some(source) = editor.task.content.source.clone() {
                            controls::section_header(ui, pal, "Tin gốc", None, None);
                            if super::super::personal_notes::source_card(ui, pal, &self.acct.thread_data.threads, &source, editor.task.content.source_quote.as_deref()) {
                                source_jump = Some(source);
                            }
                        }
                        self.task_subtasks(ui, pal, &editor, &mut sub);
                        self.task_events(ui, pal, &editor, &mut sub);
                    });
                    });
                    if wide {
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.set_width(side_width);
                            ui.add_enabled_ui(editable, |ui| {
                                menu_open |= self.task_adds_column(ui, pal, &mut editor, files_enabled, &mut requests);
                            });
                        });
                    }
                    });
                });
            ui.separator();
            ui.horizontal(|ui| {
                let saved_task = editor.task.id.is_some();
                let status = if self.tasks_ui.loading {
                    ui.spinner();
                    "Đang lưu…"
                } else if editor.operation.is_some() {
                    "Chờ kiểm tra lần lưu trước"
                } else if editor.dirty() && saved_task {
                    "Sẽ tự lưu khi bạn ngừng gõ"
                } else if editor.dirty() {
                    "Có thay đổi chưa lưu"
                } else if saved_task {
                    "Đã lưu · thay đổi được lưu tự động"
                } else {
                    "Ctrl+S để lưu · Esc để đóng"
                };
                ui.label(RichText::new(status).role(TextRole::Caption).color(pal.text_muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = match (editor.operation.is_some(), editor.task.id.is_none(), appointment) {
                        (true, _, _) => "Thử lưu lại",
                        (false, true, true) => "Tạo lịch hẹn",
                        (false, true, false) => "Tạo công việc",
                        (false, false, _) => "Lưu",
                    };
                    if controls::primary_button_hint(ui, pal, label, "Ctrl+S", !self.tasks_ui.loading && !self.task_files_busy()).clicked() { save = true; }
                    if controls::secondary_button(ui, pal, "Hủy", true).clicked() { close = true; }
                });
            });
        });
        close |= pane.closed;
        if pane.action {
            controls::pane_expand(ctx, "task");
        }
        if requests.unlink_source {
            editor.task.content.source = None;
            editor.task.content.source_quote = None;
        }
        if let Some(name) = requests.create_label.take() {
            let color = crate::labels::DEFAULT_LABELS[self.acct.profile.shared_labels.catalog.len() % crate::labels::DEFAULT_LABELS.len()].1;
            let mut created = None;
            if self.change_labels(|labels| {
                created = Some(labels.create(&name, color)?);
                Ok(())
            }) {
                if let Some(id) = created { editor.task.label_ids.push(id); }
                self.tasks_ui.label_query.clear();
            }
        }
        if requests.manage_labels {
            self.open_label_manager(false);
        }
        let duplicate_key = pane.shown && editor.task.id.is_some() && !self.tasks_ui.loading
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::D));
        let mut duplicate = None;
        if requests.duplicate || duplicate_key {
            if editor.dirty() {
                self.show_toast("Hãy lưu thay đổi trước khi nhân bản.");
            } else {
                duplicate = Some(crate::task_work::duplicate_task(&editor.task));
            }
        }
        if requests.copy {
            ctx.copy_text(crate::task_work::task_as_text(&editor.task));
            self.show_toast("Đã sao chép nội dung công việc.");
        }
        if requests.delete {
            self.tasks_ui.confirm_delete = super::personal_tasks::DeleteAsk::new(&[&editor.task]).map(|ask| ask.with_children(&self.tasks_ui.tasks));
        }
        if let Some(mode) = requests.pick {
            self.pick_task_files(mode, None, false);
        }
        let blocking = !self.tasks_ui.loading && !self.task_files_busy();
        if self.tasks_ui.confirm_discard {
            let title = editor.task.content.title.trim();
            let body = if title.is_empty() {
                format!("{kind_name} này có thay đổi chưa lưu. Lần lưu đã gửi vẫn có thể hoàn tất.")
            } else {
                format!("“{}” có thay đổi chưa lưu. Lần lưu đã gửi vẫn có thể hoàn tất.", note_board::preview(title, 60))
            };
            let spec = controls::Confirm {
                title: "Bỏ thay đổi chưa lưu?",
                body: &body,
                confirm: "Bỏ thay đổi",
                cancel: "Tiếp tục sửa",
                danger: true,
                enabled: blocking,
                alternate: Some("Lưu"),
            };
            match controls::dialog(ctx, pal, Id::new(("task_discard", nonce)), &spec) {
                Some(controls::DialogChoice::Confirm) => discard = true,
                Some(controls::DialogChoice::Alternate) => {
                    self.tasks_ui.confirm_discard = false;
                    self.tasks_ui.pending_source = None;
                    save = true;
                }
                Some(controls::DialogChoice::Cancel) => {
                    self.tasks_ui.confirm_discard = false;
                    self.tasks_ui.pending_source = None;
                }
                None => {}
            }
        } else if editor.operation.is_some() && !self.tasks_ui.loading && !self.tasks_ui.pending_dismissed {
            let spec = controls::Confirm {
                title: "Lần lưu trước chưa có kết quả",
                body: "Chưa rõ lần lưu vừa rồi đã hoàn tất hay chưa. Bấm Thử lưu lại để kiểm tra; ứng dụng không tạo bản trùng.",
                confirm: "Thử lưu lại",
                cancel: "Đóng",
                danger: false,
                enabled: blocking,
                alternate: None,
            };
            match controls::dialog(ctx, pal, Id::new(("task_pending_save", nonce)), &spec) {
                Some(controls::DialogChoice::Confirm) => save = true,
                Some(_) => self.tasks_ui.pending_dismissed = true,
                None => {}
            }
        }
        let escape = pane.shown
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        self.tasks_ui.menu_open = menu_open;
        if escape && menu_was_open {
            ctx.memory_mut(|memory| memory.close_popup());
        } else if escape {
            close = true;
        }
        save |= ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::S));
        let stored = editor.task.id.is_some();
        let close_save = close && stored && editor.dirty() && !editor.saving() && !self.tasks_ui.loading;
        save |= close_save;
        let auto = !save && !close && !menu_open && self.task_autosave_due(ctx, &editor);
        let job = if (save || auto) && !self.tasks_ui.loading && !self.task_files_busy() {
            let completes = editor.completes();
            match editor.prepare_save() {
                Ok((token, task)) => {
                    editor.error.clear();
                    self.tasks_ui.pending_dismissed = false;
                    let job = TaskJob::Save { task: Box::new(task), token };
                    let children = if completes { self.open_subtasks(editor.task.id) } else { Vec::new() };
                    if children.is_empty() {
                        self.tasks_ui.autosaving = auto;
                        Some(job)
                    } else {
                        let title = note_board::preview(&editor.task.content.title, 50);
                        self.tasks_ui.pending_dismissed = true;
                        self.tasks_ui.follow_ask = Some(super::FollowAsk::Editor { job, auto, title, children });
                        None
                    }
                }
                Err(_) if auto => None,
                Err(error) => {
                    editor.error = error.to_string();
                    None
                }
            }
        } else {
            None
        };
        let asking = self.tasks_ui.follow_ask.is_some();
        let land_closes = close && stored && self.tasks_ui.autosaving && self.tasks_ui.loading && !editor.edited_since_sent();
        if land_closes {
            self.tasks_ui.autosaving = false;
        }
        let handled = land_closes || (close_save && job.is_some()) || (close && asking);
        if !handled && (close || source_jump.is_some()) {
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
                self.jump_to_task_source(&source);
            }
        } else {
            self.tasks_ui.editor = Some(editor);
        }
        if let Some(job) = job {
            self.send_task_job(job);
        } else if let Some(id) = sub.open {
            self.open_from_detail(id);
        } else if let Some(text) = sub.add_subtask {
            let place = self.tasks_ui.editor.as_ref().and_then(|editor| editor.task.id).map(|parent| super::TaskPlace { list: None, section: None, parent: Some(parent) });
            if let Some(place) = place {
                if let Err(error) = self.save_quick_task(&text, None, false, true, Vec::new(), place) {
                    self.show_toast(error);
                }
            }
        } else if let Some(job) = sub.job {
            if self.tasks_ui.loading {
                self.show_toast("Đang xử lý công việc khác. Thử lại sau giây lát.");
            } else {
                self.send_task_job(job);
            }
        } else if let Some(copy) = duplicate.filter(|_| self.tasks_ui.editor.is_some()) {
            self.install_task_editor(crate::task_editor::TaskEditor::new(copy));
            self.show_toast("Đã tạo bản sao. Bấm Lưu để giữ.");
        } else if let Some(opener) = requests.history {
            if self.tasks_ui.editor.is_some() { self.open_task_history(self.tasks_ui.editor_nonce, opener); }
        }
    }

    /// Open (not repeating, not closed) subtasks of task `parent`, with their revisions.
    fn open_subtasks(&self, parent: Option<i64>) -> Vec<(i64, i64)> {
        let Some(parent) = parent else { return Vec::new(); };
        self.tasks_ui
            .tasks
            .iter()
            .filter(|task| task.content.parent_id == Some(parent) && !task.content.state.terminal() && task.content.repeat == crate::personal_tasks::TaskRepeat::Once)
            .filter_map(|task| task.id.map(|id| (id, task.revision)))
            .collect()
    }

    /// Whether the open (already stored) task should be saved now: its form changed and then
    /// stayed still for [`AUTOSAVE_IDLE`] seconds, nothing else is running and no dialog waits.
    fn task_autosave_due(&mut self, ctx: &egui::Context, editor: &crate::task_editor::TaskEditor) -> bool {
        let now = ctx.input(|input| input.time);
        let form = (editor.task.clone(), editor.start.clone(), editor.due.clone(), editor.file_candidates.clone());
        if self.tasks_ui.autosave_seen.as_ref().is_none_or(|(seen, _, _)| *seen != form) {
            self.tasks_ui.autosave_seen = Some((form, now, false));
        }
        let blocked = editor.task.id.is_none()
            || !editor.dirty()
            || editor.saving()
            || self.tasks_ui.loading
            || self.task_files_busy()
            || self.tasks_ui.confirm_discard
            || self.tasks_ui.confirm_delete.is_some();
        let Some((_, changed_at, tried)) = self.tasks_ui.autosave_seen.as_mut() else { return false; };
        if blocked || *tried {
            return false;
        }
        let waited = now - *changed_at;
        if waited < AUTOSAVE_IDLE {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(AUTOSAVE_IDLE - waited));
            return false;
        }
        *tried = true;
        true
    }

    /// Open task `id` in the detail column in place of the current one, unless it has unsaved
    /// changes.
    fn open_from_detail(&mut self, id: i64) {
        if self.tasks_ui.editor.as_ref().is_some_and(|editor| editor.dirty()) {
            self.show_toast("Hãy lưu hoặc bỏ thay đổi trước khi mở công việc khác.");
            return;
        }
        if self.tasks_ui.loading || self.task_files_busy() {
            self.show_toast("Đang xử lý công việc khác. Thử lại sau giây lát.");
            return;
        }
        if let Some(editor) = self.tasks_ui.editor.take() {
            self.queue_task_file_cleanup(&editor.task.account_id, editor.file_candidates);
        }
        self.clear_task_images();
        self.send_task_job(TaskJob::Open { id });
    }

    /// "Danh sách · Mục" row: which task list (at most one) and section the task is in. A subtask
    /// follows its parent and links to it instead.
    fn task_place(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, editor: &mut TaskEditor, sub: &mut SubRequests) {
        let content = &mut editor.task.content;
        if let Some(parent) = content.parent_id {
            let title = self.tasks_ui.tasks.iter().find(|task| task.id == Some(parent)).map_or_else(|| "việc cha".to_owned(), |task| format!("“{}”", note_board::preview(&task.content.title, 50)));
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Việc con của").role(TextRole::Label).color(pal.text_secondary));
                if controls::text_button(ui, pal, None, &title, true).on_hover_text("Mở việc cha").clicked() {
                    sub.open = Some(parent);
                }
                ui.label(RichText::new("· cùng danh sách với việc cha").role(TextRole::Caption).color(pal.text_muted));
            });
            return;
        }
        let lists: Vec<(i64, String, [u8; 3])> = self.tasks_ui.lists.iter().filter(|list| !list.archived || content.list_id == Some(list.id)).map(|list| (list.id, list.name.clone(), list.color)).collect();
        if lists.is_empty() && content.list_id.is_none() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Danh sách").role(TextRole::Label).color(pal.text_secondary));
            let current = content.list_id.and_then(|id| lists.iter().find(|(other, ..)| *other == id)).map_or("Việc của tôi", |(_, name, _)| name.as_str()).to_owned();
            controls::chip_menu(ui, pal, &current, 0, |ui| {
                ui.set_width(220.0);
                let mine = controls::NavItem { mark: controls::NavMark::Icon(lucide::LIST_CHECKS), text: "Không thuộc danh sách", count: None, alert: false };
                if controls::nav_item(ui, pal, &mine, content.list_id.is_none()).clicked() {
                    content.list_id = None;
                    content.section_id = None;
                    ui.memory_mut(|memory| memory.close_popup());
                }
                for (id, name, color) in &lists {
                    let item = controls::NavItem { mark: controls::NavMark::Dot(rgb(*color)), text: name, count: None, alert: false };
                    if controls::nav_item(ui, pal, &item, content.list_id == Some(*id)).clicked() {
                        if content.list_id != Some(*id) {
                            content.section_id = None;
                        }
                        content.list_id = Some(*id);
                        ui.memory_mut(|memory| memory.close_popup());
                    }
                }
            });
            let sections: Vec<(i64, String)> = self.tasks_ui.sections.iter().filter(|section| Some(section.list_id) == content.list_id).map(|section| (section.id, section.name.clone())).collect();
            if !sections.is_empty() {
                ui.label(RichText::new("Mục").role(TextRole::Label).color(pal.text_secondary));
                let current = content.section_id.and_then(|id| sections.iter().find(|(other, _)| *other == id)).map_or("Chưa xếp mục", |(_, name)| name.as_str()).to_owned();
                controls::chip_menu(ui, pal, &format!("{current} "), 0, |ui| {
                    ui.set_width(200.0);
                    if controls::menu_item(ui, pal, content.section_id.is_none().then_some(lucide::CHECK), "Chưa xếp mục", None, true, false).clicked() {
                        content.section_id = None;
                        ui.memory_mut(|memory| memory.close_popup());
                    }
                    for (id, name) in &sections {
                        if controls::menu_item(ui, pal, (content.section_id == Some(*id)).then_some(lucide::CHECK), name, None, true, false).clicked() {
                            content.section_id = Some(*id);
                            ui.memory_mut(|memory| memory.close_popup());
                        }
                    }
                });
            }
        });
    }

    /// "Sau việc": the tasks this one waits for, each removable, and a chooser to add one.
    fn task_after(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, editor: &mut TaskEditor) {
        let own = editor.task.id;
        let after = &mut editor.task.content.after;
        let tasks = &self.tasks_ui.tasks;
        let query = &mut self.tasks_ui.after_query;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            ui.label(RichText::new("Sau việc").role(TextRole::Label).color(pal.text_secondary));
            let mut remove = None;
            for id in after.iter() {
                let name = tasks.iter().find(|task| task.id == Some(*id)).map_or_else(|| "Công việc đã xóa".to_owned(), |task| note_board::preview(&task.content.title, 30));
                let done = tasks.iter().any(|task| task.id == Some(*id) && task.content.state.terminal());
                let label = if done { format!("{name} ✓") } else { name };
                if controls::removable_chip(ui, pal, &label, None).on_hover_text("Bỏ điều kiện chờ").clicked() {
                    remove = Some(*id);
                }
            }
            if let Some(id) = remove {
                after.retain(|other| *other != id);
            }
            if after.len() < crate::task_lists::MAX_DEPENDENCIES {
                let label = if after.is_empty() { "+ Chờ việc khác xong" } else { "+ Thêm" };
                controls::chip_menu(ui, pal, label, 0, |ui| {
                    ui.set_width(280.0);
                    ui.add(egui::TextEdit::singleline(query).hint_text("Tìm công việc").desired_width(f32::INFINITY)).named("Tìm công việc để chờ");
                    let needle = query.trim().to_lowercase();
                    let candidates = tasks
                        .iter()
                        .filter(|task| task.id.is_some() && task.id != own && !task.id.is_some_and(|id| after.contains(&id)))
                        .filter(|task| !task.content.state.terminal())
                        .filter(|task| own.is_none_or(|own| !task.content.after.contains(&own)))
                        .filter(|task| needle.is_empty() || task.content.title.to_lowercase().contains(&needle))
                        .take(12)
                        .collect::<Vec<_>>();
                    let mut any = false;
                    for task in candidates {
                        any = true;
                        if controls::menu_item(ui, pal, Some(lucide::SQUARE_CHECK), &note_board::preview(&task.content.title, 40), None, true, false).clicked() {
                            if let Some(id) = task.id {
                                after.push(id);
                            }
                            query.clear();
                            ui.memory_mut(|memory| memory.close_popup());
                        }
                    }
                    if !any {
                        ui.label(RichText::new("Không có công việc phù hợp.").role(TextRole::Caption).color(pal.text_muted));
                    }
                });
            }
        });
    }

    /// "Việc con": progress, each subtask (tick, title that opens it, deadline) and the
    /// "Thêm việc con" box. Subtasks are real tasks, one level deep.
    fn task_subtasks(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, editor: &TaskEditor, sub: &mut SubRequests) {
        if editor.task.content.parent_id.is_some() {
            return;
        }
        let Some(id) = editor.task.id else {
            ui.label(RichText::new("Lưu công việc để thêm việc con và bình luận.").role(TextRole::Caption).color(pal.text_muted));
            return;
        };
        let now = chrono::Utc::now().timestamp_millis();
        let kids: Vec<PersonalTask> = self.tasks_ui.tasks.iter().filter(|task| task.content.parent_id == Some(id)).cloned().collect();
        let progress = super::subtask_progress(&self.tasks_ui.tasks, id);
        ui.add_space(4.0);
        controls::section_header(ui, pal, "Việc con", progress.map(|(_, total)| total), None);
        if let Some((done, total)) = progress {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{done}/{total}")).role(TextRole::Caption).color(pal.text_muted));
                controls::progress_bar(ui, pal, done, total);
            });
        }
        let enabled = !self.tasks_ui.loading;
        for kid in &kids {
            ui.horizontal(|ui| {
                let mut done = kid.content.state == TaskState::Completed;
                let title = note_board::preview(&kid.content.title, 80);
                let can = enabled && kid.content.state != TaskState::Cancelled && kid.content.repeat == crate::personal_tasks::TaskRepeat::Once;
                if controls::round_check(ui, pal, &mut done, can, &format!("Hoàn thành việc con: {title}")).changed() {
                    sub.job = completion_job(kid, None, done);
                }
                let text = RichText::new(&title).role(TextRole::Body);
                let text = if kid.content.state.terminal() { text.strikethrough().color(pal.text_muted) } else { text.color(pal.text_primary) };
                if ui.add(egui::Label::new(text).sense(Sense::click()).truncate()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Mở việc con").clicked() {
                    sub.open = kid.id;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let deadline = super::super::task_board::deadline_group(kid, now, &chrono::Local);
                    if let Some((time, tone)) = when_text(kid, deadline, kid.content.state.terminal()) {
                        ui.label(RichText::new(time).role(TextRole::Caption).color(tone_color(pal, tone)));
                    }
                    if let Some(party) = kid.related.first() {
                        ui.label(RichText::new(note_board::preview(&party.display_name, 18)).role(TextRole::Caption).color(pal.text_secondary));
                    }
                });
            });
        }
        let box_id = Id::new(("subtask_add", id));
        let response = ui.add_enabled(
            enabled,
            egui::TextEdit::singleline(&mut self.tasks_ui.subtask_text)
                .id(box_id)
                .hint_text("+ Thêm việc con… vd: Gửi bản nháp mai 9h")
                .desired_width(ui.available_width())
                .margin(Margin::symmetric(8.0, 5.0)),
        ).named("Thêm việc con");
        if std::mem::take(&mut self.tasks_ui.subtask_refocus) {
            response.request_focus();
        }
        if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) && !self.tasks_ui.subtask_text.trim().is_empty() {
            sub.add_subtask = Some(self.tasks_ui.subtask_text.trim().to_owned());
        }
    }

    /// "Bình luận" (notes kept on this machine) and "Hoạt động" (changes recorded on save).
    fn task_events(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, editor: &TaskEditor, sub: &mut SubRequests) {
        let Some(id) = editor.task.id else {
            return;
        };
        ui.add_space(6.0);
        controls::segmented(ui, pal, &mut self.tasks_ui.events_tab, &[(super::EventsTab::Comments, "Bình luận"), (super::EventsTab::Activity, "Hoạt động")]);
        let events = self.tasks_ui.events.as_ref().filter(|(shown, _)| *shown == id).map(|(_, events)| events.clone());
        let Some(events) = events else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Đang tải…").role(TextRole::Caption).color(pal.text_muted));
            });
            return;
        };
        let kind = match self.tasks_ui.events_tab {
            super::EventsTab::Comments => TaskEventKind::Comment,
            super::EventsTab::Activity => TaskEventKind::Activity,
        };
        let shown: Vec<&TaskEvent> = events.iter().filter(|event| event.kind == kind).collect();
        if shown.is_empty() {
            let empty = if kind == TaskEventKind::Comment { "Chưa có bình luận." } else { "Chưa có hoạt động." };
            ui.label(RichText::new(empty).role(TextRole::Caption).color(pal.text_muted));
        }
        let enabled = !self.tasks_ui.loading;
        for event in shown {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 34.0).max(80.0));
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let when = chrono::DateTime::from_timestamp_millis(event.at_ms).map(|t| t.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string()).unwrap_or_default();
                    ui.label(RichText::new(when).role(TextRole::Caption).color(pal.text_muted));
                    ui.add(egui::Label::new(RichText::new(&event.body).role(TextRole::Body).color(pal.text_primary)).wrap());
                });
                if kind == TaskEventKind::Comment && controls::icon_button(ui, pal, lucide::X, "Xóa bình luận", enabled).clicked() {
                    sub.job = Some(TaskJob::DeleteComment { id, event: event.id });
                }
            });
        }
        if kind == TaskEventKind::Comment {
            let response = ui.add_enabled(
                enabled,
                egui::TextEdit::multiline(&mut self.tasks_ui.comment_text)
                    .id(Id::new(("task_comment", id)))
                    .hint_text("Viết bình luận — chỉ lưu trên máy")
                    .desired_rows(2)
                    .desired_width(ui.available_width()),
            ).named("Viết bình luận");
            let send_key = response.has_focus() && ui.input(|input| input.modifiers.command && input.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                ui.label(RichText::new("Ctrl+Enter để gửi").role(TextRole::Caption).color(pal.text_muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = self.tasks_ui.comment_text.trim().to_owned();
                    if (controls::secondary_button(ui, pal, "Gửi", enabled && !text.is_empty()).clicked() || send_key) && !text.is_empty() {
                        sub.job = Some(TaskJob::Comment { id, text });
                    }
                });
            });
        }
    }

    /// Leave the Tasks page for the message a task was made from, when it is loaded once.
    pub(in crate::gui) fn jump_to_task_source(&mut self, source: &crate::personal_notes::MessageSource) {
        self.jump_to_message_source(source, Page::Tasks);
    }

    /// Leave page `from` for the message `source` points at, unless it is not loaded.
    pub(in crate::gui) fn jump_to_message_source(&mut self, source: &crate::personal_notes::MessageSource, from: Page) {
        let thread = self.acct.thread_data.threads.iter().find(|t| t.id == source.thread_id);
        let unavailable = self.acct.thread_data.threads.iter().filter(|thread| thread.id == source.thread_id).take(2).count() > 1 || thread.is_none_or(|thread| {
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
            self.leave_page(from);
            self.jump_to_reminder(&source.thread_id, &source.message_id);
        }
    }

    /// Property tiles under the title ("Nhãn", "Hạn", "Trạng thái"…), then the dashed "Thêm"
    /// row for what is not set yet. Returns true while one of their popovers is open.
    fn task_properties(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, editor: &mut TaskEditor, files_enabled: bool, requests: &mut PaneRequests, adds_inline: bool) -> bool {
        let appointment = editor.task.content.kind == TaskKind::Appointment;
        let shown = prop_shown;
        let tiles: &[Prop] = if appointment {
            &[Prop::Time, Prop::State, Prop::Location, Prop::Remind, Prop::Related, Prop::Labels, Prop::Priority, Prop::Repeat]
        } else {
            &[Prop::Labels, Prop::Due, Prop::Start, Prop::State, Prop::Priority, Prop::Remind, Prop::Repeat, Prop::Location, Prop::Related]
        };
        let adds = add_list(appointment);
        let today = chrono::Local::now().date_naive();
        let now = chrono::Local::now().naive_local();
        let mut open = false;
        let mut env = PropEnv {
            catalog: &self.acct.profile.shared_labels.catalog,
            threads: &self.acct.thread_data.threads,
            send2me: &self.acct.profile.send2me_id,
            label_query: &mut self.tasks_ui.label_query,
            related_query: &mut self.tasks_ui.related_query,
            requests,
            files_enabled,
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            let visible: Vec<Prop> = tiles.iter().copied().filter(|prop| shown(*prop, editor)).collect();
            for prop in visible {
                let parts = tile_parts(prop, editor, env.catalog, pal, today, now);
                let popover = controls::tile_popover(ui, pal, prop.key(), prop.caption(appointment), &parts, |ui| prop_body(ui, pal, prop, editor, &mut env));
                open |= popover.open;
            }
        });
        if adds_inline {
            let missing: Vec<Prop> = adds.iter().copied().filter(|prop| !shown(*prop, editor)).collect();
            if !missing.is_empty() {
                ui.label(RichText::new("Thêm").font(role_font_weighted(TextRole::Caption, Weight::SemiBold)).color(pal.text_muted));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    open |= Self::add_props(ui, pal, &missing, editor, &mut env, &mut self.tasks_ui.focus_check);
                });
            }
        }
        open
    }

    /// The "Thêm vào công việc" column of a wide task window: one dashed add control per
    /// property that is not set yet. Returns true while one of their popovers is open.
    fn task_adds_column(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, editor: &mut TaskEditor, files_enabled: bool, requests: &mut PaneRequests) -> bool {
        let appointment = editor.task.content.kind == TaskKind::Appointment;
        let adds = add_list(appointment);
        let missing: Vec<Prop> = adds.iter().copied().filter(|prop| !prop_shown(*prop, editor)).collect();
        if missing.is_empty() {
            return false;
        }
        let mut env = PropEnv {
            catalog: &self.acct.profile.shared_labels.catalog,
            threads: &self.acct.thread_data.threads,
            send2me: &self.acct.profile.send2me_id,
            label_query: &mut self.tasks_ui.label_query,
            related_query: &mut self.tasks_ui.related_query,
            requests,
            files_enabled,
        };
        let heading = if appointment { "Thêm vào lịch hẹn" } else { "Thêm vào công việc" };
        ui.label(RichText::new(heading).font(role_font_weighted(TextRole::Caption, Weight::SemiBold)).color(pal.text_muted));
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        Self::add_props(ui, pal, &missing, editor, &mut env, &mut self.tasks_ui.focus_check)
    }

    /// Dashed add controls for `missing` properties; Checklist adds a line at once.
    fn add_props(ui: &mut egui::Ui, pal: &ThemePalette, missing: &[Prop], editor: &mut TaskEditor, env: &mut PropEnv, focus_check: &mut Option<usize>) -> bool {
        let mut open = false;
        for &prop in missing {
            if prop == Prop::Checklist {
                if controls::add_chip(ui, pal, prop.add_name()).clicked() {
                    editor.task.content.checklist.push(crate::personal_notes::ChecklistItem { text: String::new(), checked: false });
                    *focus_check = Some(editor.task.content.checklist.len() - 1);
                }
                continue;
            }
            let popover = controls::add_popover(ui, pal, prop.key(), prop.add_name(), |ui| prop_body(ui, pal, prop, editor, env));
            open |= popover.open;
        }
        open
    }

    /// Checklist section: progress, "Ẩn mục đã xong", items that add a line on Enter.
    fn task_checklist(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, editor: &mut TaskEditor, nonce: u64) {
        let progress = editor.task.progress();
        ui.horizontal(|ui| {
            controls::section_header(ui, pal, "Checklist", None, None);
            if let Some((done, total)) = progress {
                ui.label(RichText::new(format!("{done}/{total}")).role(TextRole::Caption).color(pal.text_muted));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let hide = self.tasks_ui.hide_done;
                let any_done = progress.is_some_and(|(done, _)| done > 0);
                let text = if hide { "Hiện mục đã xong" } else { "Ẩn mục đã xong" };
                if controls::text_button(ui, pal, None, text, hide || any_done).clicked() {
                    self.tasks_ui.hide_done = !hide;
                }
            });
        });
        if let Some((done, total)) = progress { controls::progress_bar(ui, pal, done, total); }
        let focus = self.tasks_ui.focus_check.take();
        let hide = self.tasks_ui.hide_done;
        let mut remove = None;
        let mut insert_after = None;
        for (index, item) in editor.task.content.checklist.iter_mut().enumerate() {
            if hide && item.checked && focus != Some(index) {
                continue;
            }
            ui.push_id(index, |ui| { ui.horizontal(|ui| {
                controls::round_check(ui, pal, &mut item.checked, true, "Xong mục checklist");
                let id = Id::new(("task_check_item", nonce, index));
                let text = ui.add(egui::TextEdit::singleline(&mut item.text).id(id).frame(false).hint_text("Việc cần làm").desired_width((ui.available_width() - 40.0).max(48.0))).named("Nội dung checklist");
                if focus == Some(index) { text.request_focus(); }
                if text.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) { insert_after = Some(index); }
                if item.checked && !text.has_focus() {
                    ui.painter().hline(text.rect.x_range(), text.rect.center().y, Stroke::new(1.0_f32, pal.text_muted));
                }
                if controls::icon_button(ui, pal, lucide::X, "Gỡ mục checklist", true).clicked() { remove = Some(index); }
            }); });
        }
        if let Some(index) = remove {
            editor.task.content.checklist.remove(index);
        } else if let Some(index) = insert_after {
            editor.task.content.checklist.insert(index + 1, crate::personal_notes::ChecklistItem { text: String::new(), checked: false });
            self.tasks_ui.focus_check = Some(index + 1);
        }
        if controls::text_button(ui, pal, Some(lucide::PLUS), "Thêm mục · Enter thêm dòng tiếp", true).clicked() {
            editor.task.content.checklist.push(crate::personal_notes::ChecklistItem { text: String::new(), checked: false });
            self.tasks_ui.focus_check = Some(editor.task.content.checklist.len() - 1);
        }
    }

    /// "Tệp đính kèm · N" as a two-column grid ending in the dashed "Thêm hoặc kéo thả tệp"
    /// tile. Returns a conversation file the user asked to open in its chat.
    fn task_file_grid(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, editor: &mut TaskEditor, nonce: u64, files_enabled: bool, requests: &mut PaneRequests) -> Option<crate::personal_notes::MessageSource> {
        use crate::personal_notes::NoteAttachment;
        let count = editor.task.attachments.len();
        controls::section_header(ui, pal, "Tệp đính kèm", Some(count), None);
        let mut remove = None;
        let mut open_file = None;
        let mut view_image = None;
        let mut jump = None;
        let previews = &self.tasks_ui.files.previews;
        let files = &editor.task.attachments;
        controls::tile_grid(ui, count + 1, |ui, index, width| {
            let Some(file) = files.get(index) else {
                let add = controls::add_file_tile(ui, pal, width, "Thêm hoặc kéo thả tệp", files_enabled)
                    .on_hover_text("Chọn tệp, kéo tệp vào ngăn này hoặc dán ảnh bằng Ctrl+V.");
                if add.clicked() { requests.pick = Some(attachments::PickMode::Files); }
                return;
            };
            ui.push_id(("task_attachment", index), |ui| {
                let response = match file {
                    NoteAttachment::Conversation { source } => {
                        let kind = controls::file_kind(&source.display_name, false);
                        let tile = controls::FileTile { kind: &kind, name: &source.display_name, detail: "Tệp trong hội thoại", texture: None };
                        let response = controls::file_tile(ui, pal, width, &tile, true);
                        if response.open { jump = Some(source.clone()); }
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
                if response.remove { remove = Some(index); }
            });
        });
        if let Some(relative) = open_file.filter(|_| self.tasks_ui.files.file_loading.is_none()) {
            if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::ResolveNoteFile { task: true, permit: self.notes_ui.image_work.permit(), account: self.user_uin.clone(), nonce, relative: relative.clone() }).is_ok()) {
                self.tasks_ui.files.file_loading = Some(relative);
            } else { self.tasks_ui.files.error = "Chưa gửi được yêu cầu mở tệp. Hãy thử lại.".into(); }
        }
        if let Some((relative, opener)) = view_image.filter(|_| self.tasks_ui.files.image_loading.is_none()) {
            if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::LoadNoteImage { task: true, permit: self.notes_ui.image_work.permit(), account: self.user_uin.clone(), nonce, relative: relative.clone() }).is_ok()) {
                self.tasks_ui.files.image_loading = Some(relative);
                self.tasks_ui.files.image_opener = Some(opener);
            } else { self.tasks_ui.files.error = "Chưa gửi được yêu cầu mở ảnh. Hãy thử lại.".into(); }
        }
        if let Some(index) = remove {
            if let NoteAttachment::LocalCopy { relative_path, .. } = &editor.task.attachments[index] {
                self.tasks_ui.files.previews.remove(relative_path);
            }
            editor.task.attachments.remove(index);
        }
        jump
    }
}

/// Requests from the detail column's list, subtask and comment parts, applied after drawing.
#[derive(Default)]
struct SubRequests {
    /// Open another task (a subtask or the parent) in the detail column.
    open: Option<i64>,
    /// Title of a new subtask.
    add_subtask: Option<String>,
    /// Tick a subtask, add or delete a comment.
    job: Option<TaskJob>,
}

/// What the pane asked for this frame; applied once it is drawn.
#[derive(Default)]
struct PaneRequests {
    pick: Option<attachments::PickMode>,
    history: Option<Id>,
    create_label: Option<String>,
    manage_labels: bool,
    unlink_source: bool,
    /// "⋯" menu: whole-task actions.
    duplicate: bool,
    copy: bool,
    delete: bool,
}

/// One property of the detail pane, shown as a tile when set and as a "+" chip otherwise.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Prop {
    Labels,
    Due,
    Start,
    Time,
    State,
    Priority,
    Remind,
    Repeat,
    Location,
    Related,
    Checklist,
    Files,
}

impl Prop {
    /// Popover key, shared by the tile and its "+" chip.
    fn key(self) -> &'static str {
        match self {
            Prop::Labels => "task_labels",
            Prop::Due => "task_due",
            Prop::Start => "task_start",
            Prop::Time => "task_time",
            Prop::State => "task_state",
            Prop::Priority => "task_priority",
            Prop::Remind | Prop::Repeat => "task_schedule",
            Prop::Location => "task_location",
            Prop::Related => "task_related",
            Prop::Checklist => "task_checklist",
            Prop::Files => "task_files",
        }
    }

    fn caption(self, appointment: bool) -> &'static str {
        match self {
            Prop::Labels => "Nhãn",
            Prop::Due if appointment => "Kết thúc",
            Prop::Due => "Hạn",
            Prop::Start => "Bắt đầu",
            Prop::Time => "Thời gian · bắt buộc",
            Prop::State => "Trạng thái",
            Prop::Priority => "Ưu tiên",
            Prop::Remind => "Nhắc",
            Prop::Repeat => "Lặp lại",
            Prop::Location => "Địa điểm",
            Prop::Related => "Liên quan",
            Prop::Checklist => "Checklist",
            Prop::Files => "Tệp",
        }
    }

    fn add_name(self) -> &'static str {
        match self {
            Prop::Start => "Ngày bắt đầu",
            Prop::Time => "Thời gian",
            other => other.caption(false),
        }
    }
}

/// Borrowed state the property popovers edit besides the task itself.
struct PropEnv<'a> {
    catalog: &'a [crate::labels::Label],
    threads: &'a [crate::chat::Thread],
    send2me: &'a str,
    label_query: &'a mut String,
    related_query: &'a mut String,
    requests: &'a mut PaneRequests,
    files_enabled: bool,
}

fn priority_color(pal: &ThemePalette, priority: TaskPriority) -> Color32 {
    match priority {
        TaskPriority::Urgent => pal.danger,
        TaskPriority::High => pal.warning,
        TaskPriority::Medium => pal.primary,
        TaskPriority::Low => pal.text_muted,
    }
}

fn remind_text(offset_ms: i64) -> String {
    match offset_ms {
        0 => "Đúng giờ".to_owned(),
        ms if ms % 3_600_000 == 0 => format!("{} giờ trước", ms / 3_600_000),
        ms => format!("{} phút trước", ms / 60_000),
    }
}

/// Value shown inside a property tile.
fn tile_parts(prop: Prop, editor: &TaskEditor, catalog: &[crate::labels::Label], pal: &ThemePalette, today: chrono::NaiveDate, now: chrono::NaiveDateTime) -> Vec<controls::TilePart> {
    use super::super::date_pick;
    use controls::TilePart;
    let content = &editor.task.content;
    match prop {
        Prop::Labels => {
            let attached: Vec<_> = catalog.iter().filter(|label| editor.task.label_ids.contains(&label.id)).collect();
            let mut parts: Vec<TilePart> = attached.iter().take(2).map(|label| TilePart::dot(rgb(label.color), note_board::preview(&label.name, 24))).collect();
            if attached.len() > 2 {
                parts.push(TilePart::text(format!("+{}", attached.len() - 2)));
            }
            if parts.is_empty() {
                parts.push(TilePart::text("Nhãn đã xóa"));
            }
            parts
        }
        Prop::Due => vec![TilePart::text(match date_pick::parse_field(&editor.due) {
            Some(moment) if content.kind == TaskKind::Work => date_pick::deadline_text(moment, now),
            Some(moment) => format!("{} {}", date_pick::day_word(moment.date(), today), moment.format("%H:%M")),
            None => editor.due.clone(),
        })],
        Prop::Start => vec![TilePart::text(match date_pick::parse_field(&editor.start) {
            Some(moment) => format!("{} {}", date_pick::day_word(moment.date(), today), moment.format("%H:%M")),
            None => editor.start.clone(),
        })],
        Prop::Time => vec![TilePart::text(match (date_pick::parse_field(&editor.start), date_pick::parse_field(&editor.due)) {
            (Some(start), Some(end)) if end >= start => date_pick::span_pair(start, end, today),
            (Some(start), _) => format!("{} {} → chọn giờ kết thúc", date_pick::day_word(start.date(), today), start.format("%H:%M")),
            _ => "Chọn giờ bắt đầu và kết thúc".to_owned(),
        })],
        Prop::State => vec![TilePart::text(state_name(content.state))],
        Prop::Priority => vec![TilePart::dot(priority_color(pal, content.priority), priority_name(content.priority))],
        Prop::Remind => vec![TilePart::text(content.remind_before_ms.map(remind_text).unwrap_or_default())],
        Prop::Repeat => vec![TilePart::text(repeat_name(content.repeat))],
        Prop::Location => vec![TilePart::text(note_board::preview(&content.location, 40))],
        Prop::Related => {
            let mut parts: Vec<TilePart> = editor.task.related.iter().take(3).map(|party| TilePart::avatar(&party.display_name)).collect();
            match editor.task.related.as_slice() {
                [only] => parts.push(TilePart::text(note_board::preview(&only.display_name, 28))),
                all if all.len() > 3 => parts.push(TilePart::text(format!("+{}", all.len() - 3))),
                _ => {}
            }
            parts
        }
        Prop::Checklist | Prop::Files => Vec::new(),
    }
}

/// Popover contents of one property.
fn prop_body(ui: &mut egui::Ui, pal: &ThemePalette, prop: Prop, editor: &mut TaskEditor, env: &mut PropEnv) {
    use crate::personal_tasks::TaskRepeat;
    let close = |ui: &mut egui::Ui| ui.memory_mut(|memory| memory.close_popup());
    match prop {
        Prop::Labels => labels_body(ui, pal, env, &mut editor.task.label_ids),
        Prop::Due => {
            let clear = if editor.task.content.kind == TaskKind::Work { Some("Bỏ hạn") } else { None };
            controls::date_editor(ui, pal, "task_due", &mut editor.due, clear);
        }
        Prop::Start => {
            controls::date_editor(ui, pal, "task_start", &mut editor.start, Some("Bỏ ngày bắt đầu"));
        }
        Prop::Time => time_body(ui, pal, editor),
        Prop::State => {
            let once = editor.task.content.repeat == TaskRepeat::Once;
            for state in [TaskState::Todo, TaskState::Doing, TaskState::Waiting, TaskState::Completed, TaskState::Cancelled] {
                let allowed = !state.terminal() || once;
                let icon = (editor.task.content.state == state).then_some(lucide::CHECK);
                if controls::menu_item(ui, pal, icon.or(Some(" ")), state_name(state), None, allowed, false).clicked() {
                    editor.task.content.state = state;
                    close(ui);
                }
            }
            if !once {
                ui.label(RichText::new("Hoàn thành / Đã hủy chỉ áp dụng kỳ đang xem: đổi trong danh sách hoặc lịch.").role(TextRole::Caption).color(pal.text_muted));
            }
        }
        Prop::Priority => {
            for priority in [TaskPriority::Urgent, TaskPriority::High, TaskPriority::Medium, TaskPriority::Low] {
                let icon = if editor.task.content.priority == priority { lucide::CHECK } else { " " };
                if controls::menu_item(ui, pal, Some(icon), priority_name(priority), None, true, false).clicked() {
                    editor.task.content.priority = priority;
                    close(ui);
                }
            }
            ui.label(RichText::new("Cờ màu cũng hiện ở dòng trong danh sách.").role(TextRole::Caption).color(pal.text_muted));
        }
        Prop::Remind | Prop::Repeat => schedule_body(ui, pal, &mut editor.task.content),
        Prop::Location => {
            ui.set_width(280.0);
            let response = ui.add(egui::TextEdit::singleline(&mut editor.task.content.location).hint_text("Thêm địa điểm").desired_width(ui.available_width())).named("Địa điểm");
            if !response.has_focus() && !response.lost_focus() && ui.memory(|memory| memory.focused().is_none()) {
                response.request_focus();
            }
            if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                close(ui);
            }
            if !editor.task.content.location.is_empty() && controls::text_button(ui, pal, None, "Xóa địa điểm", true).clicked() {
                editor.task.content.location.clear();
                close(ui);
            }
        }
        Prop::Related => related_body(ui, pal, env, &mut editor.task.related),
        Prop::Files => {
            let enabled = env.files_enabled;
            if controls::menu_item(ui, pal, Some(lucide::PAPERCLIP), "Tệp trên máy…", None, enabled, false).clicked() {
                env.requests.pick = Some(attachments::PickMode::Files);
                close(ui);
            }
            if controls::menu_item(ui, pal, Some(lucide::IMAGE), "Ảnh…", None, enabled, false).clicked() {
                env.requests.pick = Some(attachments::PickMode::Images);
                close(ui);
            }
            let history = controls::menu_item(ui, pal, Some(lucide::FOLDER_OPEN), "Tệp trong hội thoại…", None, enabled, false);
            if history.clicked() {
                env.requests.history = Some(history.id);
                close(ui);
            }
            ui.label(RichText::new("Có thể kéo tệp vào ngăn hoặc dán ảnh bằng Ctrl+V.").role(TextRole::Caption).color(pal.text_muted));
        }
        Prop::Checklist => {}
    }
}

/// Appointment time: pick the start or the end in one calendar, plus length shortcuts.
fn time_body(ui: &mut egui::Ui, pal: &ThemePalette, editor: &mut TaskEditor) {
    use super::super::date_pick;
    let side_id = Id::new("task_time_side");
    let mut end = ui.data(|data| data.get_temp::<bool>(side_id)).unwrap_or(false);
    controls::segmented(ui, pal, &mut end, &[(false, "Bắt đầu"), (true, "Kết thúc")]);
    ui.data_mut(|data| data.insert_temp(side_id, end));
    if end {
        controls::date_editor(ui, pal, "task_time_end", &mut editor.due, None);
    } else {
        let before = date_pick::parse_field(&editor.start);
        if controls::date_editor(ui, pal, "task_time_start", &mut editor.start, None) {
            if let (Some(before), Some(after), Some(old_end)) = (before, date_pick::parse_field(&editor.start), date_pick::parse_field(&editor.due)) {
                editor.due = date_pick::format_field(old_end + (after - before));
            }
        }
    }
    if let Some(start) = date_pick::parse_field(&editor.start) {
        ui.label(RichText::new("Thời lượng").role(TextRole::Label).color(pal.text_secondary));
        ui.horizontal_wrapped(|ui| {
            for minutes in [30_i64, 60, 90, 120] {
                let target = start + chrono::Duration::minutes(minutes);
                let selected = date_pick::parse_field(&editor.due) == Some(target);
                if controls::filter_chip(ui, pal, selected, &date_pick::span_text(minutes), None).clicked() {
                    editor.due = date_pick::format_field(target);
                }
            }
        });
    }
    ui.label(RichText::new("Lịch hẹn cần cả giờ bắt đầu và giờ kết thúc.").role(TextRole::Caption).color(pal.text_muted));
}

/// Repeat and reminder offset in one popover.
fn schedule_body(ui: &mut egui::Ui, pal: &ThemePalette, content: &mut crate::personal_tasks::TaskContent) {
    use crate::personal_tasks::TaskRepeat;
    ui.set_max_width(320.0);
    ui.label(RichText::new("Lặp lại").role(TextRole::Label).color(pal.text_muted));
    controls::segmented(ui, pal, &mut content.repeat, &[(TaskRepeat::Once, "Một lần"), (TaskRepeat::Daily, "Hằng ngày"), (TaskRepeat::Weekly, "Hằng tuần"), (TaskRepeat::Monthly, "Hằng tháng")]);
    ui.label(RichText::new("Đổi mốc hoặc quy tắc lặp sẽ bắt đầu lịch mới và bỏ trạng thái các kỳ cũ.").role(TextRole::Caption).color(pal.text_muted));
    ui.label(RichText::new("Nhắc trước hạn").role(TextRole::Label).color(pal.text_muted));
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
            let mut minutes = offset / 60_000;
            if ui.add(egui::DragValue::new(&mut minutes).range(0..=i64::MAX / 60_000)).named("Số phút nhắc trước").changed() { content.remind_before_ms = minutes.checked_mul(60_000); }
            ui.label(RichText::new("phút").role(TextRole::Label).color(pal.text_secondary));
        });
    }
    ui.label(RichText::new("Công việc tính theo hạn (hoặc bắt đầu nếu chưa có hạn); lịch hẹn tính theo giờ bắt đầu. Cần bật thông báo và để ứng dụng chạy để nhận nhắc.").role(TextRole::Caption).color(pal.text_muted));
}

/// Label picker: search, checkboxes, "Tạo nhãn “…”" and "Quản lý phân loại…".
fn labels_body(ui: &mut egui::Ui, pal: &ThemePalette, env: &mut PropEnv, label_ids: &mut Vec<i64>) {
    ui.set_width(260.0);
    controls::search_field(ui, pal, env.label_query, "Tìm nhãn", "Tìm nhãn", ui.available_width());
    let query = env.label_query.trim().to_lowercase();
    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
        for label in env.catalog.iter().filter(|label| label.name.to_lowercase().contains(&query)) {
            let mut selected = label_ids.contains(&label.id);
            if shared_labels::label_checkbox(ui, label, &mut selected) {
                label_ids.retain(|id| *id != label.id);
                if selected { label_ids.push(label.id); }
            }
        }
    });
    let exact = env.catalog.iter().any(|label| label.name.trim().to_lowercase() == query);
    if !query.is_empty() && !exact {
        let text = format!("Tạo nhãn “{}”", env.label_query.trim());
        if controls::menu_item(ui, pal, Some(lucide::PLUS), &text, None, true, false).clicked() {
            env.requests.create_label = Some(env.label_query.trim().to_owned());
        }
    } else if env.catalog.is_empty() {
        ui.label(RichText::new("Chưa có nhãn. Gõ tên để tạo nhãn mới.").role(TextRole::Caption).color(pal.text_muted));
    }
    ui.separator();
    if controls::menu_item(ui, pal, Some(lucide::TAG), "Quản lý phân loại…", None, true, false).clicked() {
        env.requests.manage_labels = true;
        ui.memory_mut(|memory| memory.close_popup());
    }
}

/// Related people and groups: search, "Đã chọn · N", then recent chats or search results.
fn related_body(ui: &mut egui::Ui, pal: &ThemePalette, env: &mut PropEnv, related: &mut Vec<RelatedParty>) {
    ui.set_width(300.0);
    controls::search_field(ui, pal, env.related_query, "Tìm tên trong danh bạ và nhóm", "Tìm cá nhân và nhóm liên quan", ui.available_width());
    let query = env.related_query.trim().to_lowercase();
    let mut remove = None;
    let mut add = None;
    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
        if query.is_empty() && !related.is_empty() {
            ui.label(RichText::new(format!("Đã chọn · {}", related.len())).font(role_font_weighted(TextRole::Caption, Weight::SemiBold)).color(pal.text_muted));
            for (index, party) in related.iter().enumerate() {
                let kind = if party.kind == RelatedKind::Group { "Nhóm" } else { "Cá nhân" };
                if party_row(ui, pal, &party.display_name, kind, true).clicked() { remove = Some(index); }
            }
        }
        ui.label(RichText::new(if query.is_empty() { "Gần đây" } else { "Kết quả" }).font(role_font_weighted(TextRole::Caption, Weight::SemiBold)).color(pal.text_muted));
        let mut seen = std::collections::HashSet::new();
        for thread in env.threads.iter()
            .filter(|thread| thread.id != env.send2me && thread.name.to_lowercase().contains(&query))
            .filter(|thread| seen.insert((thread.is_group, thread.id.clone())))
            .take(48)
        {
            let kind = if thread.is_group { RelatedKind::Group } else { RelatedKind::Person };
            let selected = related.iter().any(|party| party.kind == kind && party.id == thread.id);
            if query.is_empty() && selected {
                continue;
            }
            let kind_name = if thread.is_group { "Nhóm" } else { "Cá nhân" };
            if party_row(ui, pal, &thread.name, kind_name, selected).clicked() {
                add = Some((kind, thread.id.clone(), thread.name.clone(), selected));
            }
        }
    });
    if let Some(index) = remove {
        related.remove(index);
    }
    if let Some((kind, id, name, selected)) = add {
        related.retain(|party| !(party.kind == kind && party.id == id));
        if !selected {
            related.push(RelatedParty { kind, id, display_name: name });
        }
    }
    ui.label(RichText::new("Tối đa 48 kết quả từ danh bạ và nhóm đã tải. Nhập tên để thu hẹp.").role(TextRole::Caption).color(pal.text_muted));
}

/// One person or group in the related picker: initials, name, kind and a check when chosen.
fn party_row(ui: &mut egui::Ui, pal: &ThemePalette, name: &str, kind: &str, selected: bool) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, selected, format!("{kind} · {name}")));
    if ui.is_rect_visible(rect) {
        if response.hovered() {
            ui.painter().rect_filled(rect, Rounding::same(6.0), pal.bg_hover);
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(6.0, 5.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        child.spacing_mut().item_spacing.x = 8.0;
        child.style_mut().interaction.selectable_labels = false;
        controls::avatar(&mut child, pal, name, 24.0);
        child.label(RichText::new(note_board::preview(name, 40)).role(TextRole::Label).color(pal.text_primary));
        child.label(RichText::new(kind).role(TextRole::Caption).color(pal.text_muted));
        if selected {
            child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(lucide::CHECK).font(icon_font(15.0)).color(pal.primary_text));
            });
        }
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Whether a task property already has a value, so it shows as a tile instead of an add control.
fn prop_shown(prop: Prop, editor: &TaskEditor) -> bool {
    use crate::personal_tasks::TaskRepeat;
    let content = &editor.task.content;
    let appointment = content.kind == TaskKind::Appointment;
    match prop {
        Prop::Labels => !editor.task.label_ids.is_empty(),
        Prop::Due => !editor.due.trim().is_empty(),
        Prop::Start => !editor.start.trim().is_empty(),
        Prop::Time | Prop::State => true,
        Prop::Priority => !appointment || content.priority != TaskPriority::Medium,
        Prop::Remind => content.remind_before_ms.is_some(),
        Prop::Repeat => content.repeat != TaskRepeat::Once,
        Prop::Location => !content.location.trim().is_empty(),
        Prop::Related => !editor.task.related.is_empty(),
        Prop::Checklist => !content.checklist.is_empty(),
        Prop::Files => false,
    }
}

/// Properties offered as "Thêm" controls, in order.
fn add_list(appointment: bool) -> &'static [Prop] {
    if appointment {
        &[Prop::Labels, Prop::Priority, Prop::Repeat, Prop::Location, Prop::Remind, Prop::Related, Prop::Checklist, Prop::Files]
    } else {
        &[Prop::Labels, Prop::Due, Prop::Start, Prop::Remind, Prop::Repeat, Prop::Location, Prop::Related, Prop::Checklist, Prop::Files]
    }
}
