use super::*;
use super::controls;
use crate::app_core::model::labels::{self as model, LabelChange, LabelManager, LabelRow, StoredLabels};
use crate::labels::{Label, LabelSet, Labels};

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
    form: LabelManager,
    opened: bool,
    return_focus: Option<egui::Id>,
}

impl SharedLabelsUi {
    /// Close the manager. Returns what had the focus before it.
    pub fn close(&mut self) -> Option<egui::Id> {
        self.manager_open = false;
        self.opened = false;
        self.form.keep();
        self.return_focus.take()
    }
}

impl ZaloGuiApp {
    pub(super) fn open_label_manager(&mut self, create: bool) {
        self.acct.profile.shared_labels.manager_open = true;
        self.refresh_label_usage();
        if create && self.acct.profile.shared_labels.ready {
            let labels = &mut self.acct.profile.shared_labels;
            labels.form.add(labels.catalog.len());
        }
    }

    /// Install label counts read for `account`, if the label panel still belongs to it.
    pub(super) fn apply_label_usage(&mut self, account: &str, usage: std::collections::HashMap<i64, usize>) {
        if self.acct.profile.shared_labels.ready && self.acct.profile.shared_labels.account == account {
            self.acct.profile.shared_labels.form.usage = usage;
        }
    }

    /// Re-read "N mục" for each label off the UI thread; a failure leaves the old counts.
    pub(super) fn refresh_label_usage(&mut self) {
        if !self.acct.profile.shared_labels.ready || self.acct.profile.shared_labels.account != self.user_uin {
            return;
        }
        self.request_store_read(crate::store_reads::StoreReadKind::LabelUsage);
    }

    pub(super) fn load_shared_labels(&mut self) {
        if self.account_switch_in_flight {
            return;
        }
        if self.acct.profile.shared_labels.account == self.user_uin {
            return;
        }
        self.acct.profile.shared_labels = SharedLabelsUi {
            account: self.user_uin.clone(),
            ..Default::default()
        };
        if !crate::account_manager::is_safe_uin(&self.user_uin) {
            return;
        }
        let result = (|| -> anyhow::Result<()> {
            let store = crate::store::MessageStore::open(&crate::store::db_path_for_account(
                &self.user_uin,
            ))?;
            let labels = LabelSet::load(&store.conn, &self.user_uin, &self.settings)?;
            self.acct.profile.shared_labels.catalog = labels.catalog;
            self.acct.profile.shared_labels.threads = labels.threads;
            self.acct.profile.shared_labels.folders = labels.folders;
            self.acct.profile.shared_labels.ready = true;
            Ok(())
        })();
        if let Err(error) = result {
            self.acct.profile.shared_labels.form.error = model::load_failed(&error.to_string());
            self.show_error_toast(self.acct.profile.shared_labels.form.error.clone(), None);
        }
        self.acct.thread_data.thread_list_cache = None;
    }

    /// Store what the manager asks for.
    fn manage_labels(&mut self, change: LabelChange) {
        if self.change_labels(|labels| change.run(labels)) {
            self.acct.profile.shared_labels.form.saved(&change);
        }
    }

    pub(super) fn change_labels(
        &mut self,
        change: impl FnOnce(&Labels<'_>) -> anyhow::Result<()>,
    ) -> bool {
        if !self.acct.profile.shared_labels.ready
            || self.acct.profile.shared_labels.account != self.user_uin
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
            StoredLabels::read(&labels)
        })();
        match result {
            Ok(StoredLabels { set: LabelSet { catalog, threads, folders }, usage }) => {
                self.acct.profile.shared_labels.form.usage = usage;
                self.invalidate_notes();
                model::keep_known(&mut self.acct.profile.shared_labels.selected, &catalog);
                if let Some(share) = &mut self.acct.dialogs.share {
                    model::keep_known(&mut share.labels, &catalog);
                }
                self.acct.profile.shared_labels.catalog = catalog;
                self.acct.profile.shared_labels.threads = threads;
                self.acct.profile.shared_labels.folders = folders;
                self.acct.profile.shared_labels.form.error.clear();
                self.acct.thread_data.thread_list_cache = None;
                true
            }
            Err(error) => {
                self.acct.profile.shared_labels.form.error = model::save_failed(&error.to_string());
                self.show_error_toast(self.acct.profile.shared_labels.form.error.clone(), None);
                false
            }
        }
    }

    pub(super) fn thread_label_ids(&self, thread: &str) -> &[i64] {
        self.acct.profile.shared_labels
            .threads
            .get(thread)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub(super) fn render_label_filter(&mut self, ui: &mut egui::Ui, share: Option<&mut Vec<i64>>) {
        let forward = share.is_some();
        let selected = share.unwrap_or(&mut self.acct.profile.shared_labels.selected);
        let before = selected.clone();
        let mut manage = false;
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
                for label in &self.acct.profile.shared_labels.catalog {
                    let mut active = selected.contains(&label.id);
                    if label_checkbox(ui, label, &mut active) {
                        if active {
                            selected.push(label.id);
                        } else {
                            selected.retain(|id| *id != label.id);
                        }
                    }
                }
                if ui.button(model::TITLE).clicked() {
                    manage = true;
                    ui.close();
                }
            });
        if *selected != before {
            self.acct.thread_data.thread_list_cache = None;
        }
        if manage {
            self.open_label_manager(false);
        }
    }

    pub(super) fn render_label_manager(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        if !self.acct.profile.shared_labels.manager_open || self.acct.profile.shared_labels.account != self.user_uin {
            return;
        }
        if !self.acct.profile.shared_labels.opened {
            self.acct.profile.shared_labels.opened = true;
            self.acct.profile.shared_labels.return_focus = ctx.memory(|memory| memory.focused());
        }
        let mut open = true;
        let width = (ctx.content_rect().width() - 32.0).clamp(120.0, 480.0);
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("shared_label_manager_scrim"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, response) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(rect, egui::CornerRadius::ZERO, pal.scrim);
                if response.clicked() && self.acct.profile.shared_labels.form.deleting().is_none() { open = false; }
            });
        egui::Window::new(model::TITLE).id(egui::Id::unique(("shared_label_manager", &self.user_uin)))
            .title_bar(false).collapsible(false).resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .min_width(width).max_width(width)
            .frame(egui::Frame::new().fill(pal.bg_elevated).stroke(egui::Stroke::new(1.0_f32, pal.border)).corner_radius(egui::CornerRadius::same(12))
                .inner_margin(egui::Margin::same(16)).shadow(ctx.global_style().visuals.popup_shadow).stroke_inside())
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(model::TITLE).font(role_font_weighted(TextRole::Title, Weight::SemiBold)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::icon_button(ui, pal, lucide::X, "Đóng (Esc)", true).clicked() { open = false; }
                    });
                });
                if !self.acct.profile.shared_labels.ready {
                    ui.label(RichText::new(&self.acct.profile.shared_labels.form.error).role(TextRole::Label).color(pal.danger_text));
                    if controls::secondary_button(ui, pal, "Thử lại", true).clicked() {
                        self.acct.profile.shared_labels.account.clear(); self.load_shared_labels();
                        self.acct.profile.shared_labels.manager_open = true;
                    }
                    return;
                }
                ui.label(RichText::new(model::ABOUT)
                    .role(TextRole::Label).color(pal.text_secondary));
                let catalog = self.acct.profile.shared_labels.catalog.clone();
                egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 260.0).max(80.0))
                    .show(ui, |ui| {
                        if catalog.is_empty() && self.acct.profile.shared_labels.form.row() != Some(LabelRow::New) {
                            ui.label(RichText::new(model::NONE_YET).role(TextRole::Label).color(pal.text_muted));
                        }
                        for (index, label) in catalog.iter().enumerate() {
                            ui.push_id(label.id, |ui| {
                                if self.acct.profile.shared_labels.form.row() == Some(LabelRow::Of(label.id)) {
                                    self.label_edit_row(ui, pal);
                                    return;
                                }
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let (handle, grip) = ui.allocate_exact_size(egui::vec2(14.0, 30.0), egui::Sense::click_and_drag());
                                    let grip = grip.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("Kéo để sắp xếp");
                                    ui.painter().text(handle.center(), egui::Align2::CENTER_CENTER, lucide::GRIP_VERTICAL, icon_font(13.0), pal.text_muted);
                                    if grip.drag_started() { grip.dnd_set_drag_payload(label.id); }
                                    let (swatch, _) = ui.allocate_exact_size(egui::vec2(12.0, 18.0), egui::Sense::hover());
                                    ui.painter().circle_filled(swatch.center(), 5.0, rgb(label.color));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 0.0;
                                        if controls::icon_button(ui, pal, lucide::TRASH_2, &format!("Xóa phân loại {}", label.name), true).clicked() {
                                            self.acct.profile.shared_labels.form.ask_to_delete(label.id);
                                        }
                                        if controls::icon_button(ui, pal, lucide::PENCIL, &format!("Sửa phân loại {}", label.name), true).clicked() {
                                            self.acct.profile.shared_labels.form.edit(label);
                                        }
                                        for (icon, text, destination) in [(lucide::CHEVRON_DOWN, "Xuống", (index + 1 < catalog.len()).then_some(index + 1)),
                                            (lucide::CHEVRON_UP, "Lên", index.checked_sub(1))] {
                                            if destination.is_some() && controls::icon_button(ui, pal, icon, &format!("{text}: {}", label.name), true).clicked() {
                                                if let Some(change) = destination.and_then(|to| model::moved(&catalog, label.id, to)) {
                                                    self.manage_labels(change);
                                                }
                                            }
                                        }
                                        let count = self.acct.profile.shared_labels.form.count(label.id);
                                        ui.add_space(6.0);
                                        ui.label(RichText::new(format!("{count} mục")).role(TextRole::Caption).color(pal.text_muted));
                                        ui.add_space(6.0);
                                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                            let name = ui.add(egui::Label::new(RichText::new(&label.name).role(TextRole::Body).color(pal.text_primary)).truncate().sense(egui::Sense::click()));
                                            if let Some(from) = grip.dnd_release_payload::<i64>().or_else(|| name.dnd_release_payload::<i64>()) {
                                                if let Some(change) = model::moved(&catalog, *from, index) {
                                                    self.manage_labels(change);
                                                }
                                            }
                                            if name.double_clicked() {
                                                self.acct.profile.shared_labels.form.edit(label);
                                            }
                                        });
                                    });
                                });
                            });
                        }
                        if self.acct.profile.shared_labels.form.row() == Some(LabelRow::New) {
                            ui.push_id("new_label", |ui| self.label_edit_row(ui, pal));
                        }
                    });
                if !self.acct.profile.shared_labels.form.error.is_empty() {
                    ui.label(RichText::new(&self.acct.profile.shared_labels.form.error).role(TextRole::Label).color(pal.danger_text));
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let can_add = self.acct.profile.shared_labels.form.row().is_none();
                    if controls::text_button(ui, pal, Some(lucide::PLUS), model::ADD, can_add).clicked() {
                        self.acct.profile.shared_labels.form.add(catalog.len());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::primary_button(ui, pal, "Xong", true).clicked() { open = false; }
                    });
                });
            });
        let asked = self.acct.profile.shared_labels.form.deleting();
        let question = self.acct.profile.shared_labels.form.question(&self.acct.profile.shared_labels.catalog);
        if let Some((id, (title, body))) = asked.zip(question) {
            let spec = controls::Confirm { title: &title, body: &body, confirm: "Xóa phân loại", cancel: "Hủy", danger: true, enabled: true, alternate: None };
            match controls::confirm_dialog(ctx, pal, egui::Id::unique(("shared_label_delete", id)), &spec) {
                Some(true) => self.manage_labels(LabelChange::Delete(id)),
                Some(false) => {
                    self.acct.profile.shared_labels.form.keep();
                }
                None => {}
            }
        }
        if !open {
            if let Some(id) = self.acct.profile.shared_labels.close() {
                ctx.memory_mut(|memory| memory.request_focus(id));
            }
        }
    }

    /// Inline edit row of the label manager: name, "Màu" swatches, Hủy and Lưu (or Thêm).
    fn label_edit_row(&mut self, ui: &mut egui::Ui, pal: &ThemePalette) {
        egui::Frame::new().fill(pal.bg_input_track).corner_radius(egui::CornerRadius::same(10)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let name = ui.add(egui::TextEdit::singleline(&mut self.acct.profile.shared_labels.form.name).hint_text(model::NAME).desired_width(ui.available_width())).named(model::NAME);
            let submit = name.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if ui.memory(|memory| memory.focused().is_none()) { name.request_focus(); }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new("Màu").role(TextRole::Label).color(pal.text_muted));
                for (name, color) in crate::labels::DEFAULT_LABELS {
                    let selected = self.acct.profile.shared_labels.form.color == color;
                    let (rect, response) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, format!("Màu như {name}")));
                    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.painter().circle_filled(rect.center(), 8.0, rgb(color));
                    if selected {
                        ui.painter().circle_stroke(rect.center(), 10.5, egui::Stroke::new(2.0_f32, pal.primary));
                    }
                    if response.clicked() { self.acct.profile.shared_labels.form.color = color; }
                }
                ui.color_edit_button_srgb(&mut self.acct.profile.shared_labels.form.color).on_hover_text("Màu khác");
            });
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let valid = self.acct.profile.shared_labels.form.is_ready();
                    if controls::primary_button(ui, pal, self.acct.profile.shared_labels.form.save_text(), valid).clicked() || (submit && valid) {
                        if let Some(change) = self.acct.profile.shared_labels.form.typed() {
                            self.manage_labels(change);
                        }
                    }
                    if controls::secondary_button(ui, pal, "Hủy", true).clicked() {
                        self.acct.profile.shared_labels.form.cancel();
                    }
                });
            });
        });
    }

    /// Esc through the overlay stack: keep the label asked about, or close the label manager and
    /// give focus back.
    pub(super) fn close_label_manager(&mut self, ctx: &egui::Context) {
        let labels = &mut self.acct.profile.shared_labels;
        if labels.form.keep() || !labels.manager_open {
            return;
        }
        if let Some(id) = labels.close() {
            ctx.memory_mut(|memory| memory.request_focus(id));
        }
    }
}
