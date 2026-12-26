//! Chat files on Google Drive in the interface: the line under a file, the question for a
//! conversation in "Khác", its choice in the info panel and the settings card. Its state and texts
//! are in [`crate::app_core::model::drive_files`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::modals::{
    settings_btn_danger, settings_btn_primary, settings_btn_secondary, settings_card_frame,
    settings_pill_btn, settings_radio_row, settings_row_divider, settings_scroll_anchor,
    settings_toggle_row,
};
use super::*;
use crate::app_core::drive_files::{fetch_to_play, in_background, locked, Ask, DriveFilesEvent};
use crate::app_core::model::backup_page::Job;
use crate::app_core::model::drive_files::*;
use crate::auto_backup::AutoBackupView;
use crate::drive_store::{Choice, FileStore};

/// Egui data slot with the [`FileMarks`] of the open chat.
const MARKS: &str = "drive_file_marks";
/// Egui data slot with the [`ChatLines`] of the open chat, for the document cards.
const LINES: &str = "drive_file_lines";

/// What can be done with the files of the open chat.
pub(super) fn marks(ctx: &egui::Context) -> Arc<FileMarks> {
    ctx.data(|d| d.get_temp(Id::unique(MARKS))).unwrap_or_default()
}

/// Whether the file of this message in the open chat is on Drive.
pub(super) fn is_on_drive(ctx: &egui::Context, msg_id: &str) -> bool {
    marks(ctx).is_on_drive(msg_id)
}

fn color(pal: &ThemePalette, tone: Tone) -> Color32 {
    match tone {
        Tone::Muted => pal.text_muted,
        Tone::Working => pal.link_text,
        Tone::Warning => pal.warning_fg,
    }
}

/// Icon and line, for a row that has no room for the button's label.
pub(super) fn status_text(pal: &ThemePalette, status: &Status) -> RichText {
    RichText::new(format!("{} {}", status.glyph, status.line)).role(TextRole::Caption).color(color(pal, status.tone))
}

/// The lines of the open chat, and the messages whose card already shows its line.
pub(super) struct ChatLines {
    pub(super) files: FileLines,
    in_card: Mutex<HashSet<String>>,
}

/// Lines of the open chat.
pub(super) fn lines(ctx: &egui::Context) -> Option<Arc<ChatLines>> {
    ctx.data(|d| d.get_temp::<Arc<ChatLines>>(Id::unique(LINES)))
}

/// A change of the settings picked on the card.
type Change = Box<dyn FnOnce(&mut FileStore)>;

/// Last row of a document card: where the file is and what can be done about it.
pub(super) fn card_line(ui: &mut egui::Ui, pal: &ThemePalette, msg_id: &str) -> Option<FileLineAction> {
    let lines = lines(ui.ctx())?;
    let status = lines.files.status(&[msg_id])?;
    locked(&lines.in_card).insert(msg_id.to_owned());
    let mut action = None;
    ui.add_space(6.0);
    let (line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, CornerRadius::ZERO, pal.border);
    ui.add_space(4.0);
    let row = Vec2::new(ui.available_width(), 28.0);
    ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if let Some(offer) = status.offer {
            let (ink, fill) = if offer.stops() {
                (pal.text_primary, pal.bg_elevated)
            } else {
                (pal.primary_hover, pal.soft_tint(pal.primary))
            };
            let label = match offer {
                Offer::Upload | Offer::Large => format!("{} {}", lucide::CLOUD_UPLOAD, offer.label()),
                _ => offer.label().to_owned(),
            };
            let button = egui::Button::new(RichText::new(label).role(TextRole::Label).color(ink).strong())
                .fill(fill)
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(0.0, 28.0));
            if ui.add(button).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                action = Some(offer.action(status.ids.clone()));
            }
            if offer == Offer::Large {
                let skip = RichText::new(SKIP).role(TextRole::Label).color(pal.text_secondary);
                if ui.add(egui::Button::new(skip).frame(false)).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    action = Some(FileLineAction::Skip(status.ids.clone()));
                }
            }
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let line = egui::Label::new(status_text(pal, &status));
            ui.add(line.truncate().show_tooltip_when_elided(false)).on_hover_text(status.hint());
        });
    });
    action
}

impl ChatLines {
    /// Draw the state of the files of `ids`, the messages of one row, below them. Their buttons to
    /// upload only show under the pointer: a chat can be full of pictures.
    pub(super) fn show(&self, ui: &mut egui::Ui, pal: &ThemePalette, ids: &[&str], outgoing: bool) -> Option<FileLineAction> {
        if ids.iter().any(|id| locked(&self.in_card).contains(*id)) {
            return None;
        }
        let status = self.files.below(ids)?;
        let hovered = ui.rect_contains_pointer(ui.min_rect().expand2(Vec2::new(0.0, 24.0)));
        let mut action = None;
        let align = if outgoing { Align::Max } else { Align::Min };
        ui.with_layout(Layout::top_down(align), |ui| {
            ui.set_max_width(ui.available_width() - 16.0);
            let margin = if outgoing { Margin::same(2) } else { Margin { left: 44, right: 2, top: 2, bottom: 2 } };
            egui::Frame::new().inner_margin(margin).show(ui, |ui| {
                if status.offer == Some(Offer::Large) {
                    ui.label(status_text(pal, &status));
                    ui.label(RichText::new(LARGE_HINT).role(TextRole::Caption).color(pal.text_muted));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if settings_btn_primary(ui, "Lưu lên Drive", pal).clicked() {
                            action = Some(FileLineAction::Upload(status.ids.clone()));
                        }
                        if settings_btn_secondary(ui, SKIP, pal).clicked() {
                            action = Some(FileLineAction::Skip(status.ids.clone()));
                        }
                    });
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label(status_text(pal, &status));
                    let Some(offer) = status.offer.filter(|offer| hovered || *offer != Offer::Upload) else { return };
                    let label = RichText::new(offer.label()).role(TextRole::Caption).color(pal.link_text).strong();
                    let link = ui.add(egui::Label::new(label).sense(Sense::click()));
                    if link.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        action = Some(offer.action(status.ids.clone()));
                    }
                });
            });
        });
        action
    }
}

impl ZaloGuiApp {
    /// Settings of the store while it is on and its Drive is connected.
    pub(super) fn active_store(&mut self) -> Option<FileStore> {
        if !self.is_logged_in || self.user_uin.is_empty() {
            return None;
        }
        self.saved_backup().ok().filter(AutoBackupView::keeps_files).map(|view| view.files)
    }

    pub(super) fn drive_reporter(&self) -> Reporter {
        self.drive_reporter_for(&self.user_uin)
    }

    pub(super) fn drive_reporter_for(&self, uin: &str) -> Reporter {
        Reporter::new(uin, GuiTx::new(self.event_tx.clone(), UiWaker::from(&self.repaint_ctx)))
    }

    pub(super) fn reset_drive_files(&mut self) {
        self.repaint_ctx.data_mut(|d| d.remove::<Arc<FileMarks>>(Id::unique(MARKS)));
        self.drive_files = DriveFiles::default();
    }

    /// Hand the current tabs to the uploader when they changed.
    pub(super) fn publish_drive_inbox(&mut self) {
        if self.is_logged_in {
            let (split, other) = (self.settings.split_priority_inbox, &self.archived_state.archived_threads);
            self.drive_files.publish_tabs(&self.user_uin, split, self.archived_ui_rev, other);
        }
    }

    pub(super) fn on_drive_files_event(&mut self, uin: &str, event: DriveFilesEvent) {
        if uin != self.user_uin {
            return;
        }
        let (on, reporter) = (self.active_store().is_some(), self.drive_reporter());
        let news = self.drive_files.came(event, on, &reporter);
        let marks = self.drive_files.marks().clone();
        self.repaint_ctx.data_mut(|d| d.insert_temp(Id::unique(MARKS), marks));
        for news in news {
            match news {
                News::Told(told) => self.tell_download(told),
                News::Picture { key, url } => self.retry_picture(key, url),
                News::Other(DriveFilesEvent::Playback { url, stopped, result }) => {
                    let wanted = self.acct.dialogs.videos.ended(&url, &stopped, result.is_ok());
                    match result {
                        Ok(path) if wanted => self.play_video_file(&path),
                        Err(error) if error != crate::local_backup::CANCELLED => {
                            self.tell_download(crate::app_core::model::downloads::not_fetched(error));
                        }
                        Ok(_) | Err(_) => {}
                    }
                }
                News::Other(_) => {}
            }
        }
    }

    fn retry_picture(&mut self, key: String, url: String) {
        self.failed_stickers.remove(&key);
        self.loading_stickers.remove(&key);
        // The server's picture of a pixel or two, which stands for "none".
        if self.sticker_textures.get(&key).is_some_and(|tex| tex.resolution()[0].min(tex.resolution()[1]) <= 2) {
            self.sticker_textures.remove(&key);
        }
        self.request_sticker_image(key, url);
        self.repaint_ctx.request_repaint();
    }

    /// The user asked for a picture that did not load: from Drive when it is there, else from
    /// Zalo again.
    pub(super) fn ask_picture_again(&mut self, key: String, url: String) {
        if !self.drive_reporter().ask_picture(key.clone(), url.clone()) {
            self.retry_picture(key, url);
        }
    }

    /// Get a video or voice message to `target`: from Drive, else from Zalo. `then` runs once it
    /// is there.
    pub(super) fn fetch_playback(&self, ask: Ask, target: PathBuf, max: u64, then: impl FnOnce(&Path) + Send + 'static) {
        let (uin, tx, ctx) = (self.user_uin.clone(), self.event_tx.clone(), self.repaint_ctx.clone());
        in_background(move || async move {
            let (url, stopped) = (ask.wanted.url.clone(), ask.cancelled.clone());
            let result = fetch_to_play(ask, &target, max).await;
            if result.is_ok() {
                then(&target);
            }
            let event = DriveFilesEvent::Playback { url, stopped, result: result.map(|()| target) };
            let _ = tx.send(GuiEvent::DriveFiles { uin, event });
            ctx.request_repaint();
        });
    }

    /// Lines for the files of the open conversation, read again when something changed. `None` in
    /// an app without Google Drive.
    pub(super) fn drive_file_lines(
        &mut self,
        ctx: &egui::Context,
        thread_id: &str,
        is_group: bool,
        version: u64,
    ) -> Option<Arc<ChatLines>> {
        let store = self.active_store();
        let usable = store.is_some() || (self.is_logged_in && crate::drive_backup::Credentials::built_in().is_some());
        self.publish_drive_inbox();
        let thread = OpenThread { id: thread_id, is_group, version };
        let reporter = self.drive_reporter();
        let files = usable.then(|| self.drive_files.lines(store, thread, &reporter)).flatten();
        let lines = files.map(|files| Arc::new(ChatLines { files, in_card: Mutex::default() }));
        ctx.data_mut(|d| match &lines {
            Some(lines) => {
                d.insert_temp(Id::unique(LINES), lines.clone());
            }
            None => d.remove::<Arc<ChatLines>>(Id::unique(LINES)),
        });
        lines
    }

    pub(super) fn on_file_line(&mut self, action: FileLineAction) {
        let (on, reporter) = (self.active_store().is_some(), self.drive_reporter());
        if let Some(told) = self.drive_files.act(action, on, &reporter) {
            self.show_toast(told);
        }
    }

    /// The question after "Lưu lên Drive" while the store is off.
    pub(super) fn drive_setup_dialog(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        if !self.drive_files.asks_setup() {
            return;
        }
        let view = self.saved_backup().unwrap_or_default();
        let (body, confirm) = setup_question(&view, self.settings.split_priority_inbox);
        let spec = super::controls::Confirm {
            title: SETUP_TITLE,
            body: &body,
            confirm,
            cancel: "Để sau",
            danger: false,
            enabled: true,
            alternate: None,
        };
        let Some(yes) = super::controls::confirm_dialog(ctx, pal, Id::unique("drive_setup_dialog"), &spec) else { return };
        let reporter = self.drive_reporter();
        if self.drive_files.setup_answered(yes, &reporter) {
            self.open_backup_settings(is_ready(&view));
        }
    }

    /// Go on with what [`Self::drive_setup_dialog`] began once a backup is on Drive.
    pub(super) fn finish_drive_setup(&mut self) {
        if self.backup_operation.is_some() || !self.is_logged_in {
            return;
        }
        let Ok(view) = self.saved_backup() else { return };
        if self.drive_files.may_turn_on(&view) {
            self.start_backup_job(Job::keep_files(false));
        }
    }

    /// Bring the file of a message back from Drive to stay on this machine.
    pub(super) fn fetch_and_keep(&mut self, msg_id: &str, title: &str, ts: i64) {
        self.show_toast(FETCHING_HERE);
        self.drive_reporter().fetch_and_keep(msg_id, title, ts);
    }

    /// Keep the copy of a message's file on this machine for good, or let it go in time.
    pub(super) fn keep_message_file(&mut self, msg_id: &str, keep: bool) {
        let told = self.drive_reporter().keep(msg_id, keep);
        self.show_toast(told);
    }

    /// Drive can be used again: go on with everything that waits.
    pub(super) fn retry_drive_files(&mut self) {
        let reporter = self.drive_reporter();
        self.drive_files.retry(&reporter);
    }

    /// The question at the top of a conversation whose files wait for a decision.
    pub(super) fn drive_question_strip(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, thread_id: &str, is_group: bool) {
        let store = self.active_store();
        let thread = OpenThread { id: thread_id, is_group, version: 0 };
        let Some(question) = self.drive_files.question(store.as_ref(), thread) else { return };
        let mut choice = None;
        egui::Frame::new()
            .fill(pal.soft_tint(pal.primary))
            .inner_margin(Margin::symmetric(16, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(lucide::CLOUD).role(TextRole::Title).color(pal.link_text));
                    ui.label(RichText::new(question.title).role(TextRole::Body).color(pal.text_primary).strong());
                });
                ui.label(RichText::new(Question::DETAIL).role(TextRole::Caption).color(pal.text_secondary));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    for (label, answer) in Question::ANSWERS {
                        let button = if answer == Choice::Always { settings_btn_primary } else { settings_btn_secondary };
                        if button(ui, label, pal).clicked() {
                            choice = Some(answer);
                        }
                    }
                });
            });
        if choice.is_some() {
            self.drive_reporter().choose(thread_id, choice);
        }
    }

    /// Section of the info panel: the choice of this conversation and what it holds.
    pub(super) fn drive_files_section(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, thread_id: &str, is_group: bool) {
        let Some(store) = self.active_store() else { return };
        let thread = OpenThread { id: thread_id, is_group, version: 0 };
        let Some(section) = self.drive_files.section(&store, thread) else { return };
        let (mut picked, mut send) = (None, false);
        egui::Frame::new().inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
            let width = ui.available_width();
            ui.label(
                RichText::new(format!("{} {}", lucide::CLOUD, ThreadSection::TITLE))
                    .role(TextRole::Body)
                    .color(pal.text_primary)
                    .strong(),
            );
            ui.add_space(4.0);
            for (value, title, detail) in section.choices {
                let chosen = section.choice == value;
                if settings_radio_row(ui, width, chosen, title, Some(detail), pal) && !chosen {
                    picked = Some(value);
                }
            }
            ui.add_space(6.0);
            for (label, value) in &section.facts {
                ui.horizontal(|ui| {
                    ui.set_width(width);
                    ui.label(RichText::new(*label).role(TextRole::Label).color(pal.text_secondary));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(value).role(TextRole::Label).color(pal.text_primary).strong());
                    });
                });
            }
            if let Some(button) = section.button() {
                ui.add_space(6.0);
                send = settings_btn_primary(ui, button, pal).clicked();
            }
        });
        if send {
            let reporter = self.drive_reporter();
            self.drive_files.upload_waiting(store, thread_id, section.scope, &reporter);
            self.show_toast(UPLOADING_ALL);
        }
        if let Some(choice) = picked {
            self.drive_reporter().choose(thread_id, choice);
        }
    }

    /// Settings of the store, below those of the backup.
    pub(super) fn drive_files_card(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32, view: &AutoBackupView, idle: bool) {
        if !shows_card(view) {
            return;
        }
        let store = &view.files;
        let mut change: Option<Change> = None;
        settings_card_frame(pal).show(ui, |ui| {
            ui.set_width(card_w);
            ui.add_enabled_ui(idle, |ui| {
                let mut on = store.enabled;
                if settings_toggle_row(ui, card_w, STORE_TITLE, Some(STORE_ABOUT), &mut on, pal).changed() {
                    if on {
                        self.start_backup_job(Job::keep_files(false));
                    } else {
                        stop_uploading();
                        change = Some(Box::new(|s| s.enabled = false));
                    }
                }
                self.drive_start_over(ui, pal, card_w);
                if !store.enabled {
                    return;
                }
                settings_row_divider(ui, card_w, pal);
                self.drive_totals_row(ui, pal, card_w, view);
                settings_row_divider(ui, card_w, pal);
                settings_scroll_anchor(ui, "Khi nào tải lên");
                heading(ui, pal, "Khi nào tải lên", WHEN_ABOUT);
                if let Some(when) = pills(ui, pal, store.when, &WHEN) {
                    change = Some(Box::new(move |s| s.when = when));
                }
                settings_row_divider(ui, card_w, pal);
                settings_scroll_anchor(ui, "Cuộc trò chuyện nào");
                heading(ui, pal, "Cuộc trò chuyện nào", WHO_ABOUT);
                let (first, second) = rule_names(self.settings.split_priority_inbox);
                ui.label(RichText::new(first).role(TextRole::Label).color(pal.text_secondary));
                if let Some(rule) = pills(ui, pal, store.priority, &RULES) {
                    change = Some(Box::new(move |s| s.priority = rule));
                }
                ui.add_space(6.0);
                ui.label(RichText::new(second).role(TextRole::Label).color(pal.text_secondary));
                if let Some(rule) = ui.push_id("other", |ui| pills(ui, pal, store.other, &RULES)).inner {
                    change = Some(Box::new(move |s| s.other = rule));
                }
                settings_row_divider(ui, card_w, pal);
                settings_scroll_anchor(ui, "Tệp lớn");
                heading(ui, pal, "Tệp lớn hơn", LARGE_ABOUT);
                if let Some(size) = pills(ui, pal, store.large_mb, &SIZES) {
                    change = Some(Box::new(move |s| s.large_mb = size));
                }
                ui.add_space(6.0);
                if let Some(large) = pills(ui, pal, store.large, &LARGE) {
                    change = Some(Box::new(move |s| s.large = large));
                }
                settings_row_divider(ui, card_w, pal);
                settings_scroll_anchor(ui, "Loại tệp");
                ui.label(RichText::new("Loại tệp").role(TextRole::Body).color(pal.text_primary).strong());
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (label, kind) in KINDS {
                        let mut on = store.wants(kind);
                        let label = RichText::new(label).role(TextRole::Body).color(pal.text_primary);
                        if ui.checkbox(&mut on, label).changed() {
                            change = Some(Box::new(move |s| s.set_wanted(kind, on)));
                        }
                        ui.add_space(12.0);
                    }
                });
                settings_row_divider(ui, card_w, pal);
                settings_scroll_anchor(ui, "Giữ bản trên máy sau khi đã lên Drive");
                heading(ui, pal, "Giữ bản trên máy sau khi đã lên Drive", KEEP_ABOUT);
                if let Some(keep) = pills(ui, pal, store.keep, &KEEP) {
                    sweep_now();
                    change = Some(Box::new(move |s| s.keep = keep));
                }
                ui.add_space(6.0);
                let detail = format!("{} {KEEP_NOTE}", lucide::INFO);
                ui.label(RichText::new(detail).role(TextRole::Caption).color(pal.text_muted));
                if self.drive_files.wants_backup(store) {
                    ui.add_space(6.0);
                    let (title, detail) = (NEEDS_BACKUP, NEEDS_BACKUP_ABOUT);
                    if super::backup_page::button_row(ui, pal, card_w, title, detail, "Sao lưu ngay") {
                        self.start_backup_job(Job::backup(false));
                    }
                }
            });
        });
        if let Some(change) = change {
            if self.change_backup(|c| change(&mut c.files)) {
                self.drive_files.changed();
                settings_changed();
            }
        }
        ui.add_space(10.0);
    }

    fn drive_totals_row(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32, view: &AutoBackupView) {
        self.publish_drive_inbox();
        let reporter = self.drive_reporter();
        let row = self.drive_files.totals(view, &reporter);
        settings_scroll_anchor(ui, "Dung lượng trên Drive");
        ui.label(RichText::new(row.title).role(TextRole::Body).color(pal.text_primary).strong());
        ui.add_space(2.0);
        ui.label(RichText::new(row.detail).role(TextRole::Caption).color(pal.text_muted));
        ui.add_space(6.0);
        let (mut send, mut manage) = (false, false);
        ui.horizontal(|ui| {
            ui.set_width(card_w);
            ui.add_enabled_ui(row.can_send, |ui| {
                send = settings_btn_secondary(ui, row.button, pal).clicked();
            });
            ui.add_enabled_ui(row.can_manage, |ui| {
                manage = settings_btn_secondary(ui, "Quản lý dung lượng…", pal).clicked();
            });
        });
        if send && row.reconnect {
            self.start_backup_job(Job::connect_drive(false));
        } else if send {
            self.drive_files.send_all(&reporter);
            self.show_toast(UPLOADING_ALL);
        }
        if manage {
            self.open_drive_storage();
        }
    }

    /// Way out when the store on Drive cannot be used from here.
    fn drive_start_over(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32) {
        let Some(reason) = self.local_backup.files_refused.clone() else { return };
        settings_row_divider(ui, card_w, pal);
        ui.label(RichText::new(&reason).role(TextRole::Body).color(pal.warning_fg));
        ui.add_space(4.0);
        ui.label(RichText::new(START_OVER_ABOUT).role(TextRole::Caption).color(pal.text_muted));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            self.enter_other_password(ui, pal, &reason);
            if settings_btn_danger(ui, "Bắt đầu kho mới", pal).clicked() {
                self.start_backup_job(Job::keep_files(true));
            }
            if settings_btn_secondary(ui, "Để sau", pal).clicked() {
                self.local_backup.files_refused = None;
            }
        });
    }
}

fn heading(ui: &mut egui::Ui, pal: &ThemePalette, title: &str, detail: &str) {
    ui.label(RichText::new(title).role(TextRole::Body).color(pal.text_primary).strong());
    ui.add_space(2.0);
    ui.label(RichText::new(detail).role(TextRole::Caption).color(pal.text_muted));
    ui.add_space(6.0);
}

fn pills<T: Copy + PartialEq>(ui: &mut egui::Ui, pal: &ThemePalette, current: T, options: &[(T, &str)]) -> Option<T> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for (value, label) in options {
            if settings_pill_btn(ui, label, *value == current, pal).clicked() {
                picked = Some(*value);
            }
        }
    });
    picked.filter(|value| *value != current)
}
