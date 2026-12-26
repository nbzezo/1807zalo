//! Page "Dung lượng trên Drive": what the file store takes by kind, conversation and month, and
//! the removal of a month from Drive. Its state is in [`crate::app_core::model::drive_storage`].

use super::controls::{self, DialogChoice};
use super::modals::{settings_btn_danger, settings_btn_secondary, settings_card_frame, settings_row_divider};
use super::*;
use crate::app_core::model::drive_storage::*;
use crate::auto_backup::AutoBackupView;
use crate::drive_local::Usage;
use crate::drive_store::Kind;
use crate::storage_manager::format_bytes;

fn kind_color(pal: &ThemePalette, kind: Kind) -> Color32 {
    match kind {
        Kind::Photo => pal.accent_online,
        Kind::Video => pal.primary,
        Kind::Document => pal.warning,
        Kind::Voice => pal.text_muted,
    }
}

impl ZaloGuiApp {
    pub(super) fn drive_storage_page(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32, view: &AutoBackupView) {
        let reporter = self.drive_reporter();
        self.drive_files.storage.load(&reporter);
        if let Some(line) = self.drive_files.storage.progress() {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(RichText::new(line).role(TextRole::Body).color(pal.text_secondary));
                if settings_btn_secondary(ui, "Dừng", pal).clicked() {
                    self.drive_files.storage.stop();
                }
            });
            ui.add_space(8.0);
        }
        let Some(usage) = self.drive_files.storage.usage.clone() else {
            ui.spinner();
            return;
        };
        let total = total(&usage);
        settings_card_frame(pal).show(ui, |ui| {
            ui.set_width(card_w);
            ui.horizontal_wrapped(|ui| {
                let (title, room) = self.drive_files.storage.heading(&usage);
                ui.label(RichText::new(title).role(TextRole::Title).color(pal.text_primary).strong());
                ui.label(RichText::new(room).role(TextRole::Label).color(pal.text_secondary));
            });
            if total == 0 {
                ui.label(RichText::new(EMPTY).role(TextRole::Body).color(pal.text_secondary));
                return;
            }
            ui.add_space(6.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(card_w, 14.0), Sense::hover());
            let gaps = 2.0 * usage.kinds.len().saturating_sub(1) as f32;
            let mut left = rect.left();
            for (kind, bytes) in &usage.kinds {
                let width = ((card_w - gaps) * fraction(*bytes, total)).max(2.0).min(rect.right() - left);
                let part = Rect::from_min_size(Pos2::new(left, rect.top()), Vec2::new(width, rect.height()));
                ui.painter().rect_filled(part, CornerRadius::same(3), kind_color(pal, *kind));
                left += width + 2.0;
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (kind, bytes) in &usage.kinds {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter().rect_filled(dot, CornerRadius::same(3), kind_color(pal, *kind));
                    let label = format!("{} {}", kind_label(*kind), format_bytes(*bytes));
                    ui.label(RichText::new(label).role(TextRole::Caption).color(pal.text_secondary));
                    ui.add_space(10.0);
                }
            });
        });
        if total == 0 {
            return;
        }
        ui.add_space(10.0);
        self.drive_largest_threads(ui, pal, card_w, &usage);
        ui.add_space(10.0);
        let mut remove = None;
        settings_card_frame(pal).show(ui, |ui| {
            ui.set_width(card_w);
            ui.label(RichText::new("Theo tháng gửi").role(TextRole::Body).color(pal.text_primary).strong());
            ui.label(RichText::new(MONTHS_ABOUT).role(TextRole::Caption).color(pal.text_muted));
            ui.add_enabled_ui(self.drive_files.storage.progress().is_none() && view.drive_email.is_some(), |ui| {
                for month in &usage.months {
                    settings_row_divider(ui, card_w, pal);
                    ui.push_id(&month.key, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_width(card_w);
                            let (title, count, size) = month_row(month);
                            ui.label(RichText::new(title).role(TextRole::Body).color(pal.text_primary));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if settings_btn_danger(ui, "Xóa…", pal).clicked() {
                                    remove = Some(month.clone());
                                }
                                ui.add_space(8.0);
                                let size = RichText::new(size).role(TextRole::Body).color(pal.text_primary);
                                ui.label(size.strong());
                                ui.add_space(8.0);
                                ui.label(RichText::new(count).role(TextRole::Label).color(pal.text_secondary));
                            });
                        });
                    });
                }
            });
        });
        if let Some(month) = remove {
            Storage::ask_month(month, &reporter);
        }
        self.drive_month_dialog(ctx, pal);
    }

    fn drive_largest_threads(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32, usage: &Usage) {
        let mut picked = None;
        let split = (self.settings.split_priority_inbox, &self.archived_state.archived_threads);
        let hidden = |id: &str, marked| self.is_thread_hidden(id, marked);
        let (threads, rest) =
            self.drive_files.storage.largest(usage, &self.acct.thread_data.threads, hidden, split);
        settings_card_frame(pal).show(ui, |ui| {
            ui.set_width(card_w);
            ui.label(RichText::new("Tốn nhiều nhất").role(TextRole::Body).color(pal.text_primary).strong());
            ui.label(RichText::new(LARGEST_ABOUT).role(TextRole::Caption).color(pal.text_muted));
            for thread in &threads {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.set_width(card_w);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut choice = thread.choice;
                        let shown = CHOICES.get(choice).map_or("", |(_, label)| *label);
                        egui::ComboBox::from_id_salt(("drive_choice", &thread.id))
                            .width(176.0)
                            .truncate()
                            .selected_text(shown)
                            .show_ui(ui, |ui| {
                                for (place, (_, label)) in CHOICES.into_iter().enumerate() {
                                    ui.selectable_value(&mut choice, place, label);
                                }
                            });
                        if choice != thread.choice {
                            picked = Some((thread.id.clone(), choice));
                        }
                        ui.add_space(8.0);
                        let size = RichText::new(&thread.size).role(TextRole::Body).color(pal.text_primary);
                        ui.label(size.strong());
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                let name = RichText::new(&thread.name).role(TextRole::Body).color(pal.text_primary);
                                ui.add(egui::Label::new(name).truncate());
                                let detail = RichText::new(&thread.about).role(TextRole::Caption);
                                ui.label(detail.color(pal.text_muted));
                            });
                        });
                    });
                });
                let (rect, _) = ui.allocate_exact_size(Vec2::new(card_w, 6.0), Sense::hover());
                ui.painter().rect_filled(rect, CornerRadius::same(3), pal.bg_hover);
                let full = Rect::from_min_size(rect.min, Vec2::new(card_w * thread.part, rect.height()));
                ui.painter().rect_filled(full, CornerRadius::same(3), pal.primary);
            }
            if let Some(line) = rest {
                ui.add_space(6.0);
                ui.label(RichText::new(line).role(TextRole::Caption).color(pal.text_muted));
            }
        });
        if let Some((thread_id, choice)) = picked {
            let reporter = self.drive_reporter();
            self.drive_files.storage.choose(thread_id, choice, &reporter);
        }
    }

    /// The question before a month is removed from Drive.
    fn drive_month_dialog(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(question) = self.drive_files.storage.question() else { return };
        let spec = controls::Confirm {
            title: &question.title,
            body: &question.body,
            confirm: &question.confirm,
            cancel: "Hủy",
            danger: true,
            enabled: true,
            alternate: question.save_first,
        };
        let Some(choice) = controls::dialog(ctx, pal, Id::unique("drive_month_dialog"), &spec) else { return };
        let reporter = self.drive_reporter();
        match choice {
            DialogChoice::Confirm => self.drive_files.storage.delete_month(&reporter),
            DialogChoice::Alternate => {
                self.drive_files.storage.save_month(&self.settings.download_dir, &reporter);
            }
            DialogChoice::Cancel => self.drive_files.storage.asking = None,
        }
    }
}
