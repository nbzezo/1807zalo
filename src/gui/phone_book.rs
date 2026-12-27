//! "Danh bạ của bạn": the imported address book on the Contacts page, and its names in the rest
//! of the window. Storage and queue rules live in [`crate::contact_book`]; lookups and imports run
//! on the worker.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::controls;
use super::*;
use crate::chat::FriendshipStatus;
use crate::contact_book::{self, AddressBook, BookGroup, BookSource, PhoneBookEvent};
use crate::contact_import::display_phone;

const ROW_HEIGHT: f32 = 60.0;
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum LoadState {
    #[default]
    Missing,
    Loading,
    Loaded,
    Failed,
}

/// Query, data revision, friends and known friendship states a [`PhoneBookState::view`] is for.
type ViewKey = (String, u64, usize, usize);

/// Rows of the page: group and index in the address book.
type Rows = Arc<Vec<(BookGroup, usize)>>;

/// Address book of the active account.
#[derive(Default)]
pub(crate) struct PhoneBookState {
    load: LoadState,
    pub(super) book: AddressBook,
    rev: u64,
    /// Set to stop the import that is running.
    importing: Option<(BookSource, Arc<AtomicBool>)>,
    confirm_clear: bool,
    view: Option<(ViewKey, Rows)>,
}

/// What a row asks for.
enum RowAction {
    Chat(usize),
    AddFriend(usize),
}

impl ZaloGuiApp {
    /// Read the address book of the active account once.
    pub(super) fn ensure_phone_book(&mut self) {
        if self.acct.phone_book.load == LoadState::Missing
            && self.is_logged_in
            && !self.local_wipe_pending
            && crate::account_manager::is_safe_uin(&self.user_uin)
        {
            self.acct.phone_book.load = LoadState::Loading;
            self.phone_book_job(|_| Ok(()));
        }
    }

    /// Run a change on the store writer, then read the address book again.
    fn phone_book_job(&self, change: impl FnOnce(&mut rusqlite::Connection) -> anyhow::Result<()> + Send + 'static) {
        let origin = self.stamp();
        let tx = self.event_tx.clone();
        let ctx = self.repaint_ctx.clone();
        crate::store_jobs::shared().submit_with_reply(
            crate::store::db_path_for_account(&origin.uin),
            "gui::phone_book",
            move |st| {
                change(&mut st.conn)?;
                AddressBook::read(&st.conn)
            },
            move |result| {
                let event = PhoneBookEvent::Loaded(result.map_err(|e| e.to_string()));
                if tx.send(GuiEvent::PhoneBook { origin, event }).is_err() {
                    crate::logger::log_error("gui::phone_book", "GUI event channel closed");
                }
                worker::wake_phone_book_queue();
                ctx.request_repaint();
            },
        );
    }

    pub(super) fn apply_phone_book_event(&mut self, origin: &crate::account_manager::AccountStamp, event: PhoneBookEvent) {
        if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) {
            return;
        }
        match event {
            PhoneBookEvent::Loaded(Ok(book)) => {
                let state = &mut self.acct.phone_book;
                state.book = book;
                state.load = LoadState::Loaded;
                state.rev = state.rev.wrapping_add(1);
                self.acct.thread_data.thread_list_cache = None;
            }
            PhoneBookEvent::Loaded(Err(_)) => {
                if self.acct.phone_book.load == LoadState::Loaded {
                    self.show_error_toast("Chưa lưu được thay đổi của danh bạ, hãy thử lại".to_owned(), None);
                } else {
                    self.acct.phone_book.load = LoadState::Failed;
                }
            }
            PhoneBookEvent::Imported(result) => {
                self.acct.phone_book.importing = None;
                match result {
                    Ok(Some(done)) => self.show_toast(done.toast()),
                    Ok(None) => {}
                    Err(error) => self.show_error_toast(error, None),
                }
            }
        }
    }

    fn start_phone_book_import(&mut self, source: BookSource) {
        let cancelled = Arc::new(AtomicBool::new(false));
        let cmd = WorkerCmd::ImportPhoneBook { origin: self.stamp(), source, cancelled: cancelled.clone() };
        if WORKER_TX.get().is_some_and(|tx| tx.send(cmd).is_ok()) {
            self.acct.phone_book.importing = Some((source, cancelled));
        }
    }

    pub(super) fn render_phone_book(&mut self, ui: &mut egui::Ui, pal: &ThemePalette) {
        self.ensure_phone_book();
        self.phone_book_header(ui, pal);
        ui.add_space(14.0);
        match self.acct.phone_book.load {
            LoadState::Missing | LoadState::Loading => {
                ui.label(RichText::new("Đang đọc danh bạ…").role(TextRole::Body).color(pal.text_muted));
                return;
            }
            LoadState::Failed => {
                ui.label(RichText::new("Không đọc được danh bạ đã nhập.").role(TextRole::Body).color(pal.danger));
                if controls::secondary_button(ui, pal, "Thử lại", true).clicked() {
                    self.acct.phone_book.load = LoadState::Missing;
                }
                return;
            }
            LoadState::Loaded => {}
        }
        if self.acct.phone_book.book.entries().is_empty() {
            ui.label(RichText::new("Chưa nhập liên hệ nào.").role(TextRole::Body).color(pal.text_muted));
            return;
        }
        let view = self.phone_book_view();
        if view.is_empty() {
            ui.label(RichText::new("Không có liên hệ nào khớp tìm kiếm.").role(TextRole::Body).color(pal.text_muted));
            return;
        }
        let mut action = None;
        for group in BookGroup::ALL {
            let rows: Vec<usize> = view.iter().filter(|(g, _)| *g == group).map(|&(_, i)| i).collect();
            if rows.is_empty() {
                continue;
            }
            ui.label(
                RichText::new(format!("{} ({})", group.title(), rows.len())).role(TextRole::Body).color(pal.text_primary).strong(),
            );
            ui.add_space(6.0);
            for index in rows {
                if let Some(asked) = self.phone_book_row(ui, pal, group, index) {
                    action = Some(asked);
                }
            }
            ui.add_space(16.0);
        }
        match action {
            Some(RowAction::Chat(index)) => {
                if let Some(entry) = self.acct.phone_book.book.entries().get(index) {
                    let name = [&entry.zalo_name, &entry.name].into_iter().find(|n| !n.is_empty()).cloned();
                    let profile = crate::chat::PhoneLookupResult {
                        user_id: entry.user_id.clone(),
                        display_name: name.unwrap_or_else(|| display_phone(&entry.phone)),
                        zalo_name: entry.zalo_name.clone(),
                        phone: display_phone(&entry.phone),
                        avatar: entry.avatar.clone(),
                        ..Default::default()
                    };
                    self.open_chat_with_profile(profile);
                    self.leave_page(Page::Contacts);
                }
            }
            Some(RowAction::AddFriend(index)) => {
                if let Some(entry) = self.acct.phone_book.book.entries().get(index) {
                    let name = if entry.zalo_name.is_empty() { &entry.name } else { &entry.zalo_name };
                    let (user_id, name) = (entry.user_id.clone(), name.clone());
                    self.send_friend_request(user_id, name);
                }
            }
            None => {}
        }
    }

    /// Entries that match the search, by group and name.
    fn phone_book_view(&mut self) -> Rows {
        let friends = &self.acct.profile.friend_ids;
        let statuses = &self.acct.thread_data.friend_status_map;
        let state = &self.acct.phone_book;
        let known_friends = statuses.values().filter(|s| **s == FriendshipStatus::Friend).count();
        let key: ViewKey = (self.contacts_search_query.clone(), state.rev, friends.len(), known_friends);
        if let Some((_, view)) = state.view.as_ref().filter(|(k, _)| *k == key) {
            return view.clone();
        }
        let is_friend = |id: &str| friends.contains(id) || statuses.get(id) == Some(&FriendshipStatus::Friend);
        let view = Arc::new(state.book.rows(&key.0, is_friend));
        self.acct.phone_book.view = Some((key, view.clone()));
        view
    }

    fn phone_book_header(&mut self, ui: &mut egui::Ui, pal: &ThemePalette) {
        let mut start = None;
        egui::Frame::new()
            .fill(pal.bg_sidebar)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(20, 16))
            .stroke_inside()
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(contact_book::ABOUT)
                    .role(TextRole::Label)
                    .color(pal.text_secondary),
                );
                ui.add_space(10.0);
                if let Some((source, cancelled)) = self.acct.phone_book.importing.clone() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(source.progress_text()).role(TextRole::Label).color(pal.text_primary));
                        if source == BookSource::Google && controls::secondary_button(ui, pal, "Hủy", true).clicked() {
                            cancelled.store(true, Ordering::SeqCst);
                        }
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        if crate::drive_backup::Credentials::built_in().is_some()
                            && controls::primary_button(ui, pal, "Nhập từ Google", true).clicked()
                        {
                            start = Some(BookSource::Google);
                        }
                        if controls::secondary_button(ui, pal, "Nhập tệp .vcf / .csv", true).clicked() {
                            start = Some(BookSource::File);
                        }
                    });
                }
                if !self.acct.phone_book.book.entries().is_empty() {
                    ui.add_space(10.0);
                    self.phone_book_progress(ui, pal);
                }
            });
        if let Some(source) = start {
            self.start_phone_book_import(source);
        }
    }

    fn phone_book_progress(&mut self, ui: &mut egui::Ui, pal: &ThemePalette) {
        let book = &self.acct.phone_book.book;
        let (waiting, queue) = (book.waiting(), book.queue);
        let (now, today) = contact_book::clock();
        ui.label(RichText::new(book.progress_text(now, today)).role(TextRole::Label).color(pal.text_primary));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if waiting > 0 {
                let label = if queue.paused { "Tiếp tục dò" } else { "Tạm dừng dò" };
                if controls::text_button(ui, pal, None, label, true).clicked() {
                    let paused = !queue.paused;
                    self.acct.phone_book.book.queue.paused = paused;
                    self.phone_book_job(move |conn| contact_book::set_paused(conn, paused));
                }
                ui.add_space(12.0);
            }
            if !self.acct.phone_book.confirm_clear {
                if controls::text_button(ui, pal, None, "Xóa danh bạ đã nhập", true).clicked() {
                    self.acct.phone_book.confirm_clear = true;
                }
                return;
            }
            ui.label(RichText::new("Xóa mọi tên và số đã nhập khỏi máy này?").role(TextRole::Label).color(pal.text_primary));
            if controls::danger_button(ui, pal, "Xóa", true).clicked() {
                self.acct.phone_book.confirm_clear = false;
                self.phone_book_job(contact_book::clear);
            }
            if controls::secondary_button(ui, pal, "Hủy", true).clicked() {
                self.acct.phone_book.confirm_clear = false;
            }
        });
    }

    fn phone_book_row(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, group: BookGroup, index: usize) -> Option<RowAction> {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return None;
        }
        let entry = self.acct.phone_book.book.entries().get(index)?;
        let thread = self.acct.thread_data.threads.iter().find(|t| t.id == entry.user_id && !t.id.is_empty());
        let contact_book::RowText { name, detail } = self.acct.phone_book.book.row_text(
            entry,
            thread.map(|t| (t.name.as_str(), t.presentation.contact_name)),
            self.settings.prefer_phone_book_names,
        );
        let avatar = Some(entry.avatar.as_str()).filter(|a| !a.is_empty());
        let status = self.acct.thread_data.friend_status_map.get(&entry.user_id).copied().unwrap_or_default();
        paint_user_avatar(
            ui.painter(),
            (Pos2::new(rect.left() + 26.0, rect.center().y), 21.0),
            &name,
            false,
            avatar,
            &self.sticker_textures,
            &mut self.loading_stickers,
        );
        let mut action = None;
        let mut buttons = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("phone_book_row", index))
                .max_rect(rect.shrink2(Vec2::new(8.0, 0.0)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        if group.can_add_friend() {
            let (label, enabled) = match status {
                FriendshipStatus::OutgoingPending => ("Đã gửi lời mời", false),
                FriendshipStatus::IncomingPending => ("Đồng ý kết bạn", true),
                _ => ("Kết bạn", true),
            };
            if controls::primary_button(&mut buttons, pal, label, enabled).clicked() {
                action = Some(RowAction::AddFriend(index));
            }
        }
        if group.can_message()
            && controls::secondary_button(&mut buttons, pal, "Nhắn tin", true).clicked()
        {
            action = Some(RowAction::Chat(index));
        }
        let text_left = rect.left() + 60.0;
        let text_right = if group.can_message() { buttons.min_rect().left() } else { rect.right() };
        let text_w = (text_right - 10.0 - text_left).max(20.0);
        for (text, role, color, dy) in [(&name, TextRole::Body, pal.text_primary, -10.0), (&detail, TextRole::Caption, pal.text_secondary, 10.0)] {
            let font = role_font(role);
            let text = workspace::fit_text_to_width(ui, text, &font, text_w);
            ui.painter().text(Pos2::new(text_left, rect.center().y + dy), egui::Align2::LEFT_CENTER, text, font, color);
        }
        ui.painter().line_segment(
            [Pos2::new(text_left, rect.bottom()), Pos2::new(rect.right() - 8.0, rect.bottom())],
            Stroke::new(1.0_f32, pal.border.linear_multiply(0.45)),
        );
        action
    }
}
