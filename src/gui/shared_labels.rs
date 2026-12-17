use super::*;
use crate::labels::{Label, LabelTarget, Labels};

pub(super) fn label_checkbox(ui: &mut egui::Ui, label: &Label, active: &mut bool) -> bool {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 18.0), egui::Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 4.0, rgb(label.color));
        outlined_checkbox(ui, active, &label.name).changed()
    })
    .inner
}

#[derive(Default)]
pub(super) struct SharedLabelsUi {
    account: String,
    pub ready: bool,
    pub catalog: Vec<Label>,
    pub threads: HashMap<String, Vec<i64>>,
    pub folders: HashMap<String, Vec<i64>>,
    pub selected: Vec<i64>,
    pub manager_open: bool,
    editing: Option<i64>,
    name: String,
    color: [u8; 3],
    error: String,
    confirm_delete: Option<i64>,
    opened: bool,
    return_focus: Option<egui::Id>,
}

impl ZaloGuiApp {
    pub(super) fn open_label_manager(&mut self, create: bool) {
        self.shared_labels.manager_open = true;
        if create && self.shared_labels.ready {
            self.shared_labels.editing = None;
            self.shared_labels.name.clear();
            self.shared_labels.error.clear();
            self.shared_labels.color = crate::labels::DEFAULT_LABELS[0].1;
        }
    }

    pub(super) fn load_shared_labels(&mut self) {
        if self.account_switch_in_flight {
            return;
        }
        if self.shared_labels.account == self.user_uin {
            return;
        }
        self.shared_labels = SharedLabelsUi {
            account: self.user_uin.clone(),
            color: crate::labels::DEFAULT_LABELS[0].1,
            ..Default::default()
        };
        self.forward_category.clear();
        if !crate::account_manager::is_safe_uin(&self.user_uin) {
            return;
        }
        let result = (|| -> anyhow::Result<()> {
            let store = crate::store::MessageStore::open(&crate::store::db_path_for_account(
                &self.user_uin,
            ))?;
            let labels = Labels::new(&store.conn, &self.user_uin)?;
            let folders: Vec<_> = self
                .settings
                .chat_folders
                .iter()
                .map(|f| (f.name.clone(), f.labels.clone()))
                .collect();
            labels.migrate_legacy(&self.settings.thread_labels, &folders)?;
            self.shared_labels.catalog = labels.list()?;
            self.shared_labels.threads = labels.links(LabelTarget::Thread)?;
            self.shared_labels.folders = labels.links(LabelTarget::Folder)?;
            self.shared_labels.ready = true;
            Ok(())
        })();
        if let Err(error) = result {
            self.shared_labels.error = format!("Không thể tải phân loại: {error}");
            self.show_toast(self.shared_labels.error.clone());
        }
        self.thread_list_cache = None;
    }

    pub(super) fn change_labels(
        &mut self,
        change: impl FnOnce(&Labels<'_>) -> anyhow::Result<()>,
    ) -> bool {
        if !self.shared_labels.ready
            || self.shared_labels.account != self.user_uin
            || self.account_switch_in_flight
        {
            return false;
        }
        let result = (|| -> anyhow::Result<_> {
            let store = crate::store::MessageStore::open(&crate::store::db_path_for_account(
                &self.user_uin,
            ))?;
            let labels = Labels::new(&store.conn, &self.user_uin)?;
            change(&labels)?;
            Ok((
                labels.list()?,
                labels.links(LabelTarget::Thread)?,
                labels.links(LabelTarget::Folder)?,
            ))
        })();
        match result {
            Ok((catalog, threads, folders)) => {
                self.invalidate_notes();
                self.shared_labels
                    .selected
                    .retain(|id| catalog.iter().any(|l| l.id == *id));
                self.forward_category
                    .retain(|id| catalog.iter().any(|l| l.id == *id));
                self.shared_labels.catalog = catalog;
                self.shared_labels.threads = threads;
                self.shared_labels.folders = folders;
                self.shared_labels.error.clear();
                self.thread_list_cache = None;
                true
            }
            Err(error) => {
                self.shared_labels.error = format!("Không thể lưu phân loại: {error}");
                self.show_toast(self.shared_labels.error.clone());
                false
            }
        }
    }

    pub(super) fn thread_label_ids(&self, thread: &str) -> &[i64] {
        self.shared_labels
            .threads
            .get(thread)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub(super) fn render_label_filter(&mut self, ui: &mut egui::Ui, forward: bool) {
        let selected = if forward {
            &mut self.forward_category
        } else {
            &mut self.shared_labels.selected
        };
        let before = selected.clone();
        egui::ComboBox::from_id_salt(("shared_label_filter", forward))
            .selected_text(if selected.is_empty() {
                "Phân loại".to_string()
            } else {
                format!("Phân loại ({})", selected.len())
            })
            .show_ui(ui, |ui| {
                if ui.selectable_label(selected.is_empty(), "Tất cả").clicked() {
                    selected.clear();
                }
                for label in &self.shared_labels.catalog {
                    let mut active = selected.contains(&label.id);
                    if label_checkbox(ui, label, &mut active) {
                        if active {
                            selected.push(label.id);
                        } else {
                            selected.retain(|id| *id != label.id);
                        }
                    }
                }
                if ui.button("Quản lý phân loại").clicked() {
                    self.shared_labels.manager_open = true;
                    ui.close_menu();
                }
            });
        if *selected != before {
            self.thread_list_cache = None;
        }
    }

    pub(super) fn render_label_manager(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        if !self.shared_labels.manager_open || self.shared_labels.account != self.user_uin {
            return;
        }
        if !self.shared_labels.opened {
            self.shared_labels.opened = true;
            self.shared_labels.return_focus = ctx.memory(|memory| memory.focused());
        }
        let mut open = true;
        let width = (ctx.screen_rect().width() - 32.0).clamp(120.0, 460.0);
        egui::Window::new("Quản lý phân loại").id(egui::Id::new(("shared_label_manager", &self.user_uin)))
            .open(&mut open).collapsible(false)
            .default_width(width).max_width(width).vscroll(true)
            .max_height((ctx.screen_rect().height() - 32.0).max(120.0)).show(ctx, |ui| {
                if !self.shared_labels.ready {
                    ui.label(&self.shared_labels.error);
                    if ui.button("Thử lại").clicked() {
                        self.shared_labels.account.clear(); self.load_shared_labels();
                        self.shared_labels.manager_open = true;
                    }
                    return;
                }
                ui.label(RichText::new("Dùng chung cho hội thoại, Ghi chú và Task.")
                    .role(TextRole::Label).color(pal.text_secondary));
                let catalog = self.shared_labels.catalog.clone();
                egui::ScrollArea::vertical().max_height((ctx.screen_rect().height() - 280.0).max(80.0))
                    .show(ui, |ui| {
                        for (index, label) in catalog.iter().enumerate() {
                            ui.push_id(label.id, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    let (swatch, _) = ui.allocate_exact_size(egui::vec2(12.0, 18.0), egui::Sense::hover());
                                    ui.painter().circle_filled(swatch.center(), 4.0, rgb(label.color));
                                    let name = ui.add(egui::Label::new(&label.name).sense(egui::Sense::click_and_drag()));
                                    let name = name.on_hover_text("Kéo để sắp xếp hoặc dùng nút Lên và Xuống");
                                    if name.drag_started() { name.dnd_set_drag_payload(label.id); }
                                    if let Some(from) = name.dnd_release_payload::<i64>() {
                                        let mut order: Vec<_> = catalog.iter().map(|l| l.id).collect();
                                        if let Some(old) = order.iter().position(|id| *id == *from) {
                                            order.remove(old); order.insert(index, *from);
                                            self.change_labels(|labels| labels.reorder(&order));
                                        }
                                    }
                                    if ui.button("Sửa").named(&format!("Sửa phân loại {}", label.name)).clicked() {
                                        self.shared_labels.editing = Some(label.id);
                                        self.shared_labels.name = label.name.clone();
                                        self.shared_labels.color = label.color;
                                        self.shared_labels.error.clear();
                                    }
                                    for (text, destination) in [("Lên", index.checked_sub(1)),
                                        ("Xuống", (index + 1 < catalog.len()).then_some(index + 1))] {
                                        if ui.add_enabled(destination.is_some(), egui::Button::new(text))
                                            .named(&format!("{text}: {}", label.name)).clicked() {
                                            if let Some(destination) = destination {
                                                let mut order: Vec<_> = catalog.iter().map(|l| l.id).collect();
                                                order.swap(index, destination);
                                                self.change_labels(|labels| labels.reorder(&order));
                                            }
                                        }
                                    }
                                    if ui.button("Xóa").named(&format!("Xóa phân loại {}", label.name)).clicked() { self.shared_labels.confirm_delete = Some(label.id); }
                                });
                            });
                        }
                    });
                ui.separator();
                if self.shared_labels.editing.is_some() {
                    ui.label("Sửa phân loại");
                    if ui.button("Tạo phân loại khác").clicked() {
                        self.shared_labels.editing = None; self.shared_labels.name.clear();
                    }
                } else { ui.label("Thêm phân loại"); }
                ui.label("Tên phân loại");
                ui.add(egui::TextEdit::singleline(&mut self.shared_labels.name).desired_width(ui.available_width())).named("Tên phân loại");
                ui.horizontal_wrapped(|ui| {
                    ui.label("Màu");
                    ui.color_edit_button_srgb(&mut self.shared_labels.color);
                    for (index, channel) in ["R", "G", "B"].iter().enumerate() {
                        ui.add(egui::DragValue::new(&mut self.shared_labels.color[index]).range(0..=255)
                            .prefix(format!("{channel}: "))).named(&format!("Màu {channel}"));
                    }
                });
                if !self.shared_labels.error.is_empty() {
                    ui.label(RichText::new(&self.shared_labels.error).role(TextRole::Label).color(pal.text_primary));
                }
                if ui.button("Lưu").clicked() {
                    let name = self.shared_labels.name.clone();
                    let color = self.shared_labels.color;
                    let editing = self.shared_labels.editing;
                    if self.change_labels(|labels| match editing {
                        Some(id) => labels.edit(id, &name, color),
                        None => labels.create(&name, color).map(|_| ()),
                    }) {
                        self.shared_labels.name.clear(); self.shared_labels.editing = None;
                    }
                }
                if let Some(id) = self.shared_labels.confirm_delete {
                    ui.separator();
                    let name = catalog.iter().find(|l| l.id == id).map(|l| l.name.as_str()).unwrap_or("");
                    ui.label(format!("Xóa phân loại “{name}” khỏi hội thoại, Ghi chú, Task và bộ lọc thư mục? Nội dung và nhãn khác được giữ lại."));
                    ui.horizontal(|ui| {
                        if ui.button("Hủy").clicked() { self.shared_labels.confirm_delete = None; }
                        if ui.button("Xác nhận xóa").clicked() && self.change_labels(|labels| labels.delete(id)) {
                            self.shared_labels.confirm_delete = None;
                            if self.shared_labels.editing == Some(id) {
                                self.shared_labels.editing = None; self.shared_labels.name.clear();
                            }
                        }
                    });
                }
            });
        self.shared_labels.manager_open = open;
        if !open {
            self.shared_labels.opened = false;
            if let Some(id) = self.shared_labels.return_focus.take() {
                ctx.memory_mut(|memory| memory.request_focus(id));
            }
        }
    }

    pub(super) fn handle_label_manager_escape(&mut self, ctx: &egui::Context) {
        if self.shared_labels.manager_open
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.shared_labels.manager_open = false;
            self.shared_labels.opened = false;
            if let Some(id) = self.shared_labels.return_focus.take() {
                ctx.memory_mut(|memory| memory.request_focus(id));
            }
        }
    }
}
