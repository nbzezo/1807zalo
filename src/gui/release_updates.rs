use super::*;
use crate::app_core::model::updates::{self as model, Updates};

/// Render release notes as titled sections of bulleted entries: the bold lead sits on
/// its own line and the explanation wraps under it with a hanging indent.
pub(super) fn render_notes(ui: &mut egui::Ui, body: &str, pal: &ThemePalette) {
    let sections = crate::release_notes::sections(body);
    if sections.is_empty() {
        ui.label(
            RichText::new(model::NO_NOTES)
                .role(TextRole::Body)
                .color(pal.text_secondary),
        );
        return;
    }
    for (index, section) in sections.iter().enumerate() {
        if index > 0 {
            ui.add_space(12.0);
        }
        if section.heading.is_empty() {
            for item in &section.items {
                ui.add(
                    egui::Label::new(
                        RichText::new(&item.text)
                            .role(TextRole::Body)
                            .color(pal.text_secondary),
                    )
                    .wrap(),
                );
            }
            continue;
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&section.heading)
                    .role(TextRole::Label)
                    .family(font_family_semibold())
                    .color(pal.primary_hover),
            );
            ui.label(
                RichText::new(format!("· {}", section.items.len()))
                    .role(TextRole::Label)
                    .color(pal.text_muted),
            );
        });
        ui.add_space(6.0);
        for item in &section.items {
            render_note_item(ui, item, pal);
            ui.add_space(6.0);
        }
    }
}

fn render_note_item(ui: &mut egui::Ui, item: &crate::release_notes::NoteItem, pal: &ThemePalette) {
    ui.horizontal_top(|ui| {
        ui.add_space(4.0);
        ui.label(RichText::new("•").role(TextRole::Body).color(pal.primary_hover));
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.set_max_width(ui.available_width());
            if let Some(title) = &item.title {
                ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .role(TextRole::Body)
                            .family(font_family_semibold())
                            .color(pal.text_primary),
                    )
                    .wrap(),
                );
            }
            if !item.text.is_empty() {
                let color = if item.title.is_some() { pal.text_secondary } else { pal.text_primary };
                ui.add(
                    egui::Label::new(RichText::new(&item.text).role(TextRole::Body).color(color))
                        .wrap(),
                );
            }
        });
    });
}

impl ZaloGuiApp {
    pub(super) fn is_in_call(&self) -> bool {
        self.active_call.as_ref().is_some_and(ActiveCall::is_live)
    }

    /// Close and start again, as the new release if there is one.
    pub(super) fn relaunch(&mut self, ctx: &egui::Context) {
        self.relaunch_on_exit = true;
        self.allow_quit = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Download the new release and put it in place, once the notes are stored. One in place already only starts.
    pub(super) fn install_update(&mut self, ctx: &egui::Context) {
        if self.is_in_call() {
            return self.show_toast(model::CALL_FIRST);
        }
        if self.updated_program.is_some() {
            if self.flush_all_personal_notes() {
                self.relaunch(ctx);
            }
            return;
        }
        if self.flush_all_personal_notes() && self.updates.install(&mut self.settings) {
            self.settings.save_global();
        }
    }

    pub(super) fn update_checked(&mut self, result: Result<UpdateCheckResult, String>, silent: bool) {
        let told = self.updates.checked(result, silent, &mut self.settings);
        if told.store_settings {
            self.settings.save_global();
        }
        if let Some(info) = self.updates.newer().filter(|_| told.announce) {
            crate::updater::notify_os_new_update(&info.latest_version, &info.current_version, &info.release_notes);
        }
        if let Some(text) = told.text {
            self.show_toast(text);
        }
    }

    fn render_current_release(&mut self, ctx: &egui::Context, pal: &ThemePalette) -> bool {
        let version = model::VERSION;
        let release = Updates::current_notes(&self.settings).map(|(release, new)| (release.clone(), new));
        let auto = release.as_ref().is_some_and(|(_, new)| *new);
        let release = release.map(|(release, _)| release);
        if !self.updates.notes_open && !auto {
            return false;
        }
        if self.lock.locked
            || self.account_switch_in_flight
            || (!self.updates.notes_open
                && auto
                && (self.ime_active || ctx.egui_wants_keyboard_input() || self.updates.downloading))
        {
            return false;
        }
        self.updates.notes_open = true;
        let mut open = true;
        let mut close = false;
        egui::Window::new(format!("Có gì mới trong phiên bản {version}"))
            .id(Id::unique("installed_release_notes")).open(&mut open).collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(560.0_f32.min((ctx.content_rect().width() - 32.0).max(120.0)))
            .show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                if ui.button("Đóng").clicked() { close = true; }
                let tallest = (ctx.content_rect().height() - 180.0).max(48.0);
                egui::ScrollArea::vertical().max_height(tallest).min_scrolled_height(tallest).show(ui, |ui| {
                    if let Some(release) = &release {
                        render_notes(ui, &release.body, pal);
                        if ui.button("Xem trên GitHub").clicked() && crate::app_core::desktop::open_external_url(&release.url).is_err() { self.show_toast(model::PAGE_NOT_OPENED); }
                    } else { ui.label(model::NOTES_NOT_KEPT); }
                });
            });
        if release.is_some() && self.settings.viewed_release_versions.insert(version.into()) {
            self.settings.save_global();
        }
        close |= ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape));
        self.updates.notes_open = open && !close;
        true
    }

    pub(super) fn render_update_notification_modal(
        &mut self,
        ctx: &egui::Context,
        pal: &ThemePalette,
    ) {
        if self.render_current_release(ctx, pal) {
            return;
        }
        if !self.updates.open || self.lock.locked || self.account_switch_in_flight {
            return;
        }
        if self.updates.waits && (self.ime_active || ctx.egui_wants_keyboard_input()) {
            return;
        }
        self.updates.waits = false;
        let Some(info) = self.updates.newer().cloned() else {
            self.updates.open = false;
            return;
        };
        let mut open = true;
        let mut later = false;
        let mut skip = false;
        let mut download = false;
        let screen = ctx.content_rect();
        let scrim = egui::Area::new(Id::unique("update_modal_backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::hover());
                ui.painter().rect_filled(rect, CornerRadius::ZERO, pal.scrim);
            });
        let card = egui::Window::new("Đã có phiên bản mới")
            .id(Id::unique("update_modal_card"))
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(560.0_f32.min((screen.width() - 32.0).max(120.0)))
            .show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.label(Updates::versions(&info));
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            self.updates.can_install(),
                            egui::Button::new("Cập nhật ngay"),
                        )
                        .clicked()
                    {
                        download = true;
                    }
                    if ui
                        .add_enabled(!self.updates.downloading, egui::Button::new("Để sau"))
                        .clicked()
                    {
                        later = true;
                    }
                    if ui
                        .add_enabled(
                            !self.updates.downloading,
                            egui::Button::new("Bỏ qua bản này"),
                        )
                        .clicked()
                    {
                        skip = true;
                    }
                    if ui.button("Xem trên GitHub").clicked()
                        && crate::app_core::desktop::open_external_url(&info.html_url).is_err()
                    {
                        self.show_toast(model::PAGE_NOT_OPENED);
                    }
                });
                if info.expected_sha256.is_none() {
                    ui.label(model::NO_CHECKSUM);
                }
                if self.updates.downloading {
                    ui.spinner();
                    if let Some(line) = self.updates.download_line() {
                        ui.label(line);
                    }
                    ui.label(model::CHECKED_FIRST);
                }
                if !self.updates.status.is_empty() {
                    ui.label(&self.updates.status);
                }
                ui.separator();
                ui.label(RichText::new("Có gì mới?").role(TextRole::Title));
                let tallest = (screen.height() - 300.0).max(48.0);
                egui::ScrollArea::vertical()
                    .id_salt("update_modal_notes_scroll")
                    .max_height(tallest)
                    .min_scrolled_height(tallest)
                    .show(ui, |ui| render_notes(ui, &info.release_notes, pal));
            });
        if let Some(card) = &card {
            keep_card_above_scrim(ctx, &scrim.response, &card.response);
        }
        if download {
            self.install_update(ctx);
        }
        if skip {
            self.updates.skip(&mut self.settings);
            self.settings.save_global();
        }
        let escape = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape));
        if !self.updates.downloading && (!open || later || skip || escape) {
            self.updates.open = false;
        }
    }
}
