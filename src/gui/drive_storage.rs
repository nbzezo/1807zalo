//! Page "Dung lượng trên Drive": what the file store takes by kind, conversation and month, and
//! the removal of a month from Drive.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::controls::{self, DialogChoice};
use super::drive_files::{in_background, save_in_folder, Ask, DriveFilesEvent};
use super::modals::{settings_btn_danger, settings_btn_secondary, settings_card_frame, settings_row_divider};
use super::*;
use crate::auto_backup::AutoBackupView;
use crate::drive_local::{self, Month, MonthFile, Usage};
use crate::drive_store::{self, Choice, Kind};
use crate::storage_manager::format_bytes;

/// Conversations listed by name.
const LARGEST: usize = 5;

/// What the work behind the page reports.
#[derive(Debug)]
pub enum StorageEvent {
    Usage(Usage, HashMap<String, Choice>),
    /// Bytes used in the Google account and its limit.
    Room(Result<(u64, Option<u64>), String>),
    /// The files of the month the user wants to remove.
    Month(Month, Vec<MonthFile>),
    Progress(String),
    /// The month was saved to this folder.
    Saved(Result<PathBuf, String>),
    Deleted(Result<usize, String>),
}

/// State of the page.
#[derive(Default)]
pub(super) struct Storage {
    asked: bool,
    usage: Option<Usage>,
    choices: HashMap<String, Choice>,
    room: Option<Result<(u64, Option<u64>), String>>,
    /// The month whose removal waits for an answer.
    asking: Option<(Month, Arc<Vec<MonthFile>>)>,
    running: Option<(String, Arc<AtomicBool>)>,
}

impl Drop for Storage {
    fn drop(&mut self) {
        if let Some((_, cancelled)) = &self.running {
            cancelled.store(true, Ordering::SeqCst);
        }
    }
}

fn month_title(key: &str) -> String {
    match key.split_once('-') {
        Some((year, month)) => format!("tháng {}/{year}", month.trim_start_matches('0')),
        None => "không rõ tháng".to_owned(),
    }
}

fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Photo => "Ảnh",
        Kind::Video => "Video",
        Kind::Document => "Tài liệu",
        Kind::Voice => "Ghi âm",
    }
}

fn kind_color(pal: &ThemePalette, kind: Kind) -> Color32 {
    match kind {
        Kind::Photo => pal.accent_online,
        Kind::Video => pal.primary,
        Kind::Document => pal.warning,
        Kind::Voice => pal.text_muted,
    }
}

/// Part of `whole` that `part` makes up.
fn fraction(part: u64, whole: u64) -> f32 {
    if whole == 0 { 0.0 } else { (part as f64 / whole as f64).min(1.0) as f32 }
}

/// Save the files of a month that are not here to `dir`; it stops at the first problem.
async fn save_month(
    files: &[MonthFile],
    download_dir: &str,
    folder: &str,
    cancelled: &Arc<AtomicBool>,
    progress: &dyn Fn(usize, usize),
) -> Result<PathBuf, String> {
    let dir = worker::download_folder(download_dir).await?.join(folder);
    tokio::fs::create_dir_all(&dir).await.map_err(|e| format!("Không tạo được thư mục: {e}"))?;
    let missing: Vec<&MonthFile> = files.iter().filter(|file| !file.here).collect();
    for (done, file) in missing.iter().enumerate() {
        if cancelled.load(Ordering::SeqCst) {
            return Err(crate::local_backup::CANCELLED.to_owned());
        }
        progress(done, missing.len());
        let mut ask = Ask::message("", &file.msg_id);
        ask.cancelled = cancelled.clone();
        let (kind, hint, ts) = (file.kind, file.text.clone(), file.ts);
        let name = move |head: &[u8], _: &_| worker::stored_file_name(head, kind, &hint, "", ts);
        save_in_folder(ask, dir.clone(), name).await?.ok_or("Tệp không còn trên Google Drive")?;
    }
    Ok(dir)
}

impl ZaloGuiApp {
    pub(super) fn reset_drive_storage(&mut self) {
        if self.drive_files.storage.running.is_none() {
            self.drive_files.storage = Storage::default();
        }
    }

    fn load_drive_storage(&mut self) {
        self.drive_files.storage.asked = true;
        self.drive_store_job("gui::drive_storage", |conn| {
            Ok(DriveFilesEvent::Storage(StorageEvent::Usage(drive_local::usage(conn)?, drive_store::choices(conn)?)))
        });
        self.drive_storage_work(|uin, _, _| async move {
            let room = match worker::connected_drive(&uin) {
                Ok(drive) => drive.room().await,
                Err(e) => Err(e),
            };
            StorageEvent::Room(room.map_err(|e| crate::local_backup::user_message(&e)))
        }, &Arc::default());
    }

    /// Run `work` with the account, a flag that stops it and a way to show its progress.
    fn drive_storage_work<F: std::future::Future<Output = StorageEvent>>(
        &self,
        work: impl FnOnce(String, Arc<AtomicBool>, Box<dyn Fn(String)>) -> F + Send + 'static,
        cancelled: &Arc<AtomicBool>,
    ) {
        let (uin, tx, ctx) = (self.user_uin.clone(), self.event_tx.clone(), self.repaint_ctx.clone());
        let cancelled = cancelled.clone();
        in_background(move || async move {
            let account = uin.clone();
            let send = move |event| {
                let _ = tx.send(GuiEvent::DriveFiles { uin: uin.clone(), event: DriveFilesEvent::Storage(event) });
                ctx.request_repaint();
            };
            let send = std::rc::Rc::new(send);
            let progress = { let send = send.clone(); Box::new(move |line| send(StorageEvent::Progress(line))) };
            let done = work(account, cancelled, progress).await;
            send(done);
        });
    }

    pub(super) fn on_drive_storage_event(&mut self, event: StorageEvent) {
        let storage = &mut self.drive_files.storage;
        match event {
            StorageEvent::Usage(usage, choices) => (storage.usage, storage.choices) = (Some(usage), choices),
            StorageEvent::Room(room) => storage.room = Some(room),
            StorageEvent::Month(month, files) => storage.asking = Some((month, Arc::new(files))),
            StorageEvent::Progress(line) => {
                if let Some((shown, _)) = &mut storage.running {
                    *shown = line;
                }
            }
            StorageEvent::Saved(done) => {
                storage.running = None;
                match done {
                    Ok(dir) => self.show_toast(format!("Đã tải về {}. Giờ bạn có thể xóa khỏi Drive", dir.display())),
                    Err(error) => self.report_fetch_error(error),
                }
            }
            StorageEvent::Deleted(done) => {
                storage.running = None;
                storage.asked = false;
                match done {
                    Ok(count) => {
                        self.show_toast(format!("Đã xóa {count} tệp khỏi Google Drive"));
                        self.retry_drive_files();
                    }
                    Err(error) if error == crate::local_backup::CANCELLED => {
                        self.show_toast("Đã dừng. Các tệp còn lại vẫn nằm trên Drive");
                    }
                    Err(error) => self.show_error_toast(format!("Chưa xóa hết khỏi Drive: {error}"), None),
                }
                self.on_drive_files_event(&self.user_uin.clone(), DriveFilesEvent::Local);
            }
        }
    }

    fn save_drive_month(&mut self, month: &Month, files: Arc<Vec<MonthFile>>) {
        let cancelled = Arc::new(AtomicBool::new(false));
        self.drive_files.storage.running = Some(("Đang chuẩn bị tải về…".into(), cancelled.clone()));
        let (dir, folder) = (self.settings.download_dir.clone(), format!("1807zalo Drive {}", month.key));
        self.drive_storage_work(move |_, cancelled, show| async move {
            let progress = |done, total| show(format!("Đang tải về máy: {done}/{total} tệp"));
            StorageEvent::Saved(save_month(&files, &dir, &folder, &cancelled, &progress).await)
        }, &cancelled);
    }

    fn delete_drive_month(&mut self, files: Arc<Vec<MonthFile>>) {
        let cancelled = Arc::new(AtomicBool::new(false));
        self.drive_files.storage.running = Some(("Đang xóa khỏi Drive…".into(), cancelled.clone()));
        let uin = self.user_uin.clone();
        self.drive_storage_work(move |_, cancelled, show| async move {
            let total = files.len();
            let progress = |done| show(format!("Đang xóa khỏi Drive: {done}/{total} tệp"));
            let db = PathBuf::from(crate::store::db_path_for_account(&uin));
            let deleted = match worker::connected_drive(&uin) {
                Ok(drive) => drive_local::delete_files(&drive, &db, &files, &cancelled, &progress).await,
                Err(e) => Err(e),
            };
            StorageEvent::Deleted(deleted.map(|()| total).map_err(|e| crate::local_backup::user_message(&e)))
        }, &cancelled);
    }

    pub(super) fn drive_storage_page(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32, view: &AutoBackupView) {
        if !self.drive_files.storage.asked {
            self.load_drive_storage();
        }
        if let Some((line, cancelled)) = &self.drive_files.storage.running {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(RichText::new(line).role(TextRole::Body).color(pal.text_secondary));
                if settings_btn_secondary(ui, "Dừng", pal).clicked() {
                    cancelled.store(true, Ordering::SeqCst);
                }
            });
            ui.add_space(8.0);
        }
        let Some(usage) = self.drive_files.storage.usage.clone() else {
            ui.spinner();
            return;
        };
        let total: u64 = usage.kinds.iter().map(|(_, bytes)| bytes).sum();
        settings_card_frame(pal).show(ui, |ui| {
            ui.set_width(card_w);
            ui.horizontal_wrapped(|ui| {
                let title = format!("Kho tệp: {}", format_bytes(total));
                ui.label(RichText::new(title).role(TextRole::Title).color(pal.text_primary).strong());
                let room = match &self.drive_files.storage.room {
                    None => "Đang xem dung lượng còn trống…".to_owned(),
                    Some(Ok((used, Some(limit)))) => {
                        format!("Google Drive còn trống {} / {}", format_bytes(limit.saturating_sub(*used)), format_bytes(*limit))
                    }
                    Some(Ok((used, None))) => format!("Google Drive đã dùng {}, không giới hạn", format_bytes(*used)),
                    Some(Err(error)) => format!("Chưa xem được dung lượng còn trống: {error}"),
                };
                ui.label(RichText::new(room).role(TextRole::Label).color(pal.text_secondary));
            });
            if total == 0 {
                ui.label(RichText::new("Chưa có tệp nào trên Drive.").role(TextRole::Body).color(pal.text_secondary));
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
            let detail = "Xóa khỏi Drive để lấy lại chỗ trống.";
            ui.label(RichText::new(detail).role(TextRole::Caption).color(pal.text_muted));
            ui.add_enabled_ui(self.drive_files.storage.running.is_none() && view.drive_email.is_some(), |ui| {
                for month in &usage.months {
                    settings_row_divider(ui, card_w, pal);
                    ui.push_id(&month.key, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_width(card_w);
                            let title = month_title(&month.key).replacen('t', "T", 1);
                            ui.label(RichText::new(title).role(TextRole::Body).color(pal.text_primary));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if settings_btn_danger(ui, "Xóa…", pal).clicked() {
                                    remove = Some(month.clone());
                                }
                                ui.add_space(8.0);
                                let size = RichText::new(format_bytes(month.bytes)).role(TextRole::Body).color(pal.text_primary);
                                ui.label(size.strong());
                                ui.add_space(8.0);
                                let count = format!("{} tệp", month.files);
                                ui.label(RichText::new(count).role(TextRole::Label).color(pal.text_secondary));
                            });
                        });
                    });
                }
            });
        });
        if let Some(month) = remove {
            let media = crate::storage_manager::media_account_dir(&self.user_uin);
            self.drive_store_job("gui::drive_storage_month", move |conn| {
                let files = drive_local::month_files(conn, &media, &month.key)?;
                Ok(DriveFilesEvent::Storage(StorageEvent::Month(month, files)))
            });
        }
        self.drive_month_dialog(ctx, pal);
    }

    fn drive_largest_threads(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32, usage: &Usage) {
        let mut picked = None;
        let most = usage.threads.first().map_or(0, |thread| thread.bytes);
        settings_card_frame(pal).show(ui, |ui| {
            ui.set_width(card_w);
            ui.label(RichText::new("Tốn nhiều nhất").role(TextRole::Body).color(pal.text_primary).strong());
            let detail = "Chọn Không lưu để dừng tải tệp mới. Tệp đã lên Drive vẫn giữ.";
            ui.label(RichText::new(detail).role(TextRole::Caption).color(pal.text_muted));
            for thread in usage.threads.iter().take(LARGEST) {
                let known = self.acct.thread_data.threads.iter().find(|known| known.id == thread.thread_id);
                let hidden = known.is_some_and(|known| known.presentation.hidden);
                let name = if self.is_thread_hidden(&thread.thread_id, hidden) {
                    "Cuộc trò chuyện đã ẩn"
                } else {
                    known.map(|known| known.name.as_str()).filter(|name| !name.is_empty()).unwrap_or(&thread.name)
                };
                let name = if name.is_empty() { "Cuộc trò chuyện không rõ tên" } else { name };
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.set_width(card_w);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let saved = self.drive_files.storage.choices.get(&thread.thread_id).copied();
                        let saved = saved.filter(|choice| *choice != Choice::Later);
                        let mut choice = saved;
                        let options =
                            [(None, "Theo cài đặt chung"), (Some(Choice::Always), "Luôn lưu"), (Some(Choice::Never), "Không lưu")];
                        let shown = options.iter().find(|(value, _)| *value == saved).map_or("", |(_, label)| *label);
                        egui::ComboBox::from_id_salt(("drive_choice", &thread.thread_id))
                            .width(176.0)
                            .truncate()
                            .selected_text(shown)
                            .show_ui(ui, |ui| {
                                for (value, label) in options {
                                    ui.selectable_value(&mut choice, value, label);
                                }
                            });
                        if choice != saved {
                            picked = Some((thread.thread_id.clone(), choice));
                        }
                        ui.add_space(8.0);
                        let size = RichText::new(format_bytes(thread.bytes)).role(TextRole::Body).color(pal.text_primary);
                        ui.label(size.strong());
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let kind = if thread.is_group { "Nhóm" } else { "Cá nhân" };
                            let other = &self.archived_state.archived_threads;
                            let tab = match crate::chat::is_thread_archived_in_set(&thread.thread_id, thread.is_group, other) {
                                _ if !self.settings.split_priority_inbox => "",
                                true => " · Khác",
                                false => " · Ưu tiên",
                            };
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                let name = RichText::new(name).role(TextRole::Body).color(pal.text_primary);
                                ui.add(egui::Label::new(name).truncate());
                                let detail = RichText::new(format!("{kind}{tab}")).role(TextRole::Caption);
                                ui.label(detail.color(pal.text_muted));
                            });
                        });
                    });
                });
                let (rect, _) = ui.allocate_exact_size(Vec2::new(card_w, 6.0), Sense::hover());
                ui.painter().rect_filled(rect, CornerRadius::same(3), pal.bg_hover);
                let full = Rect::from_min_size(rect.min, Vec2::new(card_w * fraction(thread.bytes, most), rect.height()));
                ui.painter().rect_filled(full, CornerRadius::same(3), pal.primary);
            }
            let rest = usage.threads.iter().skip(LARGEST);
            let (count, bytes) = rest.fold((0u64, 0u64), |(count, bytes), thread| (count + 1, bytes + thread.bytes));
            if count > 0 {
                ui.add_space(6.0);
                let line = format!("Và {count} cuộc trò chuyện khác: {}", format_bytes(bytes));
                ui.label(RichText::new(line).role(TextRole::Caption).color(pal.text_muted));
            }
        });
        if let Some((thread_id, choice)) = picked {
            self.choose_drive_files(&thread_id, choice);
            match choice {
                Some(choice) => self.drive_files.storage.choices.insert(thread_id, choice),
                None => self.drive_files.storage.choices.remove(&thread_id),
            };
        }
    }

    /// The question before a month is removed from Drive.
    fn drive_month_dialog(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some((month, files)) = self.drive_files.storage.asking.clone() else { return };
        let here = files.iter().filter(|file| file.here).count();
        let gone = files.len() - here;
        let lost = match (gone, here) {
            (0, _) => "Các tệp này còn trên máy và vẫn được giữ.".to_owned(),
            (gone, 0) => format!("{gone} tệp không còn trên máy và sẽ mất hẳn nếu Zalo đã hết hạn."),
            (gone, here) => {
                format!("{gone} tệp không còn trên máy và sẽ mất hẳn nếu Zalo đã hết hạn. {here} tệp còn trên máy vẫn được giữ.")
            }
        };
        let size = format_bytes(month.bytes);
        let body = format!(
            "{} tệp · {size}\n\n{lost}\n\nTin nhắn không bị xóa, chỉ không mở được tệp nữa. Máy khác dùng chung kho này cũng mất các tệp đó.",
            files.len()
        );
        let title = format!("Xóa tệp {} khỏi Drive?", month_title(&month.key));
        let confirm = format!("Xóa {} tệp", files.len());
        let spec = controls::Confirm {
            title: &title,
            body: &body,
            confirm: &confirm,
            cancel: "Hủy",
            danger: true,
            enabled: true,
            alternate: (gone > 0).then_some("Tải về máy trước"),
        };
        let Some(choice) = controls::dialog(ctx, pal, Id::unique("drive_month_dialog"), &spec) else { return };
        self.drive_files.storage.asking = None;
        match choice {
            DialogChoice::Confirm => self.delete_drive_month(files),
            DialogChoice::Alternate => self.save_drive_month(&month, files),
            DialogChoice::Cancel => {}
        }
    }
}
