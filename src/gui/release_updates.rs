use super::*;

pub(super) fn render_notes(ui: &mut egui::Ui, body: &str, pal: &ThemePalette) {
    let groups = crate::release_notes::groups(body);
    if groups.is_empty() {
        ui.label("Chưa có mô tả cho phiên bản này. Có thể xem trang phát hành trên GitHub.");
    }
    for (heading, lines) in groups {
        ui.label(
            RichText::new(heading)
                .role(TextRole::Label)
                .strong()
                .color(pal.text_primary),
        );
        for line in lines {
            ui.label(
                RichText::new(line)
                    .role(TextRole::Body)
                    .color(pal.text_primary),
            );
        }
        ui.add_space(8.0);
    }
}

impl ZaloGuiApp {
    pub(super) fn cache_release_notes(&mut self, info: &UpdateCheckResult) {
        let release = crate::release_notes::CachedRelease {
            version: info.latest_version.clone(),
            body: info.release_notes.clone(),
            url: info.html_url.clone(),
        };
        if self
            .settings
            .release_notes_cache
            .iter()
            .any(|cached| cached == &release)
        {
            return;
        }
        self.settings
            .release_notes_cache
            .retain(|cached| cached.version != release.version);
        self.settings.release_notes_cache.push(release);
        self.settings.save_global();
    }

    fn render_current_release(&mut self, ctx: &egui::Context, pal: &ThemePalette) -> bool {
        let version = env!("CARGO_PKG_VERSION");
        let release = self
            .settings
            .release_notes_cache
            .iter()
            .find(|release| release.is_installed(version))
            .cloned();
        let auto = release.is_some() && !self.settings.viewed_release_versions.contains(version);
        if !self.current_release_open && !auto {
            return false;
        }
        if self.app_locked
            || self.account_switch_in_flight
            || (!self.current_release_open
                && auto
                && (self.ime_active || ctx.wants_keyboard_input() || self.update_downloading))
        {
            return false;
        }
        self.current_release_open = true;
        let mut open = true;
        let mut close = false;
        egui::Window::new(format!("Có gì mới trong phiên bản {version}"))
            .id(Id::new("installed_release_notes")).open(&mut open).collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(560.0_f32.min((ctx.screen_rect().width() - 32.0).max(120.0)))
            .show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                if ui.button("Đóng").clicked() { close = true; }
                egui::ScrollArea::vertical().max_height((ctx.screen_rect().height() - 180.0).max(48.0)).show(ui, |ui| {
                    if let Some(release) = &release {
                        render_notes(ui, &release.body, pal);
                        if ui.button("Xem trên GitHub").clicked() && messages::open_external_url(&release.url).is_err() { self.show_toast("Chưa mở được trang phát hành. Hãy thử lại."); }
                    } else { ui.label("Chưa lưu ghi chú cho phiên bản đang dùng. Hãy kiểm tra cập nhật khi có kết nối mạng."); }
                });
            });
        if release.is_some() && self.settings.viewed_release_versions.insert(version.into()) {
            self.settings.save_global();
        }
        close |= ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape));
        self.current_release_open = open && !close;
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
        if !self.update_modal_open || self.app_locked || self.account_switch_in_flight {
            return;
        }
        if self.update_modal_deferred && (self.ime_active || ctx.wants_keyboard_input()) {
            return;
        }
        self.update_modal_deferred = false;
        let Some(info) = self.update_info.clone().filter(|info| info.has_update) else {
            self.update_modal_open = false;
            return;
        };
        let mut open = true;
        let mut later = false;
        let mut skip = false;
        let mut download = false;
        let screen = ctx.screen_rect();
        egui::Area::new(Id::new("update_modal_backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::hover());
                ui.painter().rect_filled(rect, Rounding::ZERO, pal.scrim);
            });
        egui::Window::new("Đã có phiên bản mới")
            .id(Id::new("update_modal_card"))
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(560.0_f32.min((screen.width() - 32.0).max(120.0)))
            .show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.label(format!(
                    "Đang dùng: v{} · Phiên bản mới: v{}",
                    info.current_version, info.latest_version
                ));
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !self.update_downloading
                                && info.download_url.is_some()
                                && info.asset_name.is_some()
                                && info.expected_sha256.is_some(),
                            egui::Button::new("Cập nhật ngay"),
                        )
                        .clicked()
                    {
                        download = true;
                    }
                    if ui
                        .add_enabled(!self.update_downloading, egui::Button::new("Để sau"))
                        .clicked()
                    {
                        later = true;
                    }
                    if ui
                        .add_enabled(
                            !self.update_downloading,
                            egui::Button::new("Bỏ qua bản này"),
                        )
                        .clicked()
                    {
                        skip = true;
                    }
                    if ui.button("Xem trên GitHub").clicked()
                        && messages::open_external_url(&info.html_url).is_err()
                    {
                        self.show_toast("Chưa mở được trang phát hành. Hãy thử lại.");
                    }
                });
                if info.expected_sha256.is_none() {
                    ui.label("Thiếu mã xác thực SHA-256; chưa thể tự cập nhật.");
                }
                if self.update_downloading {
                    ui.spinner();
                    if let Some((done, total)) = self.update_progress {
                        ui.label(format!(
                            "Đang tải: {} / {}",
                            crate::storage_manager::format_bytes(done),
                            crate::storage_manager::format_bytes(total)
                        ));
                    }
                    ui.label("Ứng dụng sẽ xác thực tệp trước khi cài và khởi động lại.");
                }
                if !self.update_status.is_empty() {
                    ui.label(&self.update_status);
                }
                ui.separator();
                ui.label(RichText::new("Có gì mới?").role(TextRole::Title));
                egui::ScrollArea::vertical()
                    .id_salt("update_modal_notes_scroll")
                    .max_height((screen.height() - 300.0).max(48.0))
                    .show(ui, |ui| render_notes(ui, &info.release_notes, pal));
            });
        if download {
            if !self.flush_all_personal_notes() {
                return;
            }
            if let (Some(download_url), Some(asset_name)) =
                (info.download_url.clone(), info.asset_name.clone())
            {
                self.cache_release_notes(&info);
                self.update_downloading = WORKER_TX.get().is_some_and(|tx| {
                    tx.send(WorkerCmd::DownloadAndApplyUpdate {
                        release_notes: crate::release_notes::CachedRelease {
                            version: info.latest_version.clone(),
                            body: info.release_notes.clone(),
                            url: info.html_url.clone(),
                        },
                        download_url,
                        asset_name,
                        target_version: info.latest_version.clone(),
                        expected_sha256: info.expected_sha256.clone(),
                    })
                    .is_ok()
                });
                if self.update_downloading {
                    self.update_progress = Some((0, info.asset_size));
                } else {
                    self.update_status = "Chưa gửi được yêu cầu cập nhật. Hãy thử lại.".into();
                }
            }
        }
        if skip {
            self.settings.skipped_update_version = info.latest_version;
            self.settings.save_global();
            self.update_banner_dismissed = true;
        }
        let escape = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape));
        if !self.update_downloading && (!open || later || skip || escape) {
            self.update_modal_open = false;
        }
    }
}
