//! Right-click menu of a conversation in the list.

use gpui::{AnyElement, App, Context, IntoElement, SharedString, Window};

use super::chat::send;
use super::incoming::Changed;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_manager::account_epoch;
use crate::app_core::model::inbox::{is_hidden, is_hidden_locked, is_pinned};
use crate::app_core::model::labels::TITLE;
use crate::app_core::model::thread_actions::{hide_thread, mute_thread, open_after_hiding, pin_thread};
use crate::app_core::worker::WorkerCmd;
use crate::gpui_ui::components::context_menu::{context_menu, Close, MenuRow, SubMenu};
use crate::gpui_ui::components::menu::{menu_divider, MenuItem};
use crate::gpui_ui::theme::solid;
use crate::login::unix_now;
use crate::ui_core::lucide;
use crate::ui_core::thread_row::mute_choices;
use crate::unread::is_thread_muted;

pub(super) const WIDTH: f32 = 224.0;
const LABELS_WIDTH: f32 = 156.0;
const FOLDERS_WIDTH: f32 = 168.0;
const MUTE_WIDTH: f32 = 184.0;

impl Workspace {
    /// `row` of the conversation `id`, with its menu.
    pub(super) fn with_menu(&self, id: &str, row: AnyElement, cx: &Context<Self>) -> AnyElement {
        context_menu(SharedString::from(format!("menu-{id}")), WIDTH, row, Self::menu_of(id, cx)).into_any_element()
    }

    /// Rows of the menu of the conversation `id`.
    pub(super) fn menu_of(
        id: &str,
        cx: &Context<Self>,
    ) -> impl Fn(&Close, &mut Window, &mut App) -> Vec<MenuRow> + 'static {
        let (view, thread) = (cx.entity().downgrade(), id.to_owned());
        move |close, _, cx| {
            view.upgrade().map_or_else(Vec::new, |view| {
                // Runs a choice after the menu closed.
                let pick = {
                    let (view, close) = (view.clone(), close.clone());
                    move |item: MenuItem, run: Run| {
                        let (view, close) = (view.clone(), close.clone());
                        item.on_click(move |_, window: &mut Window, cx: &mut App| {
                            close(window, cx);
                            view.update(cx, |view, cx| run(view, window, cx));
                        })
                    }
                };
                view.read(cx).menu_rows(&thread, &pick, cx)
            })
        }
    }

    fn menu_rows(&self, id: &str, pick: &dyn Fn(MenuItem, Run) -> MenuItem, cx: &App) -> Vec<MenuRow> {
        let Some(thread) = self.data.threads.iter().find(|thread| thread.id == id) else { return Vec::new() };
        let settings = self.settings.read(cx);
        let now = unix_now();
        let hidden = is_hidden(settings, id, thread.presentation.hidden);
        let unread = self.data.unread_counts.get(id).is_some_and(|count| *count > 0);
        let line = || MenuRow::from(menu_divider(cx));

        let pinned = is_pinned(thread, &settings.pinned_threads);
        let pin = if pinned { "Bỏ ghim hội thoại" } else { "Ghim hội thoại" };
        let does =
            |key: &'static str, glyph, text: &'static str, run: fn(&mut Workspace, &str, &mut Context<Workspace>)| {
                let of = id.to_owned();
                pick(MenuItem::context(key, text).icon(glyph), Box::new(move |view, _, cx| run(view, &of, cx)))
            };
        let mut rows: Vec<MenuRow> = vec![does("pin", lucide::PIN, pin, Self::toggle_pin).into()];
        if settings.split_priority_inbox && !hidden {
            let archived = self.archived.is_archived(id, thread.is_group);
            let text = if archived { "Chuyển sang mục Ưu tiên" } else { "Chuyển sang mục Khác" };
            rows.push(does("archive", lucide::FOLDER_OPEN, text, Self::toggle_archive).into());
        }
        rows.push(line());

        let own = self.labels_of(id);
        let catalog = self.labels.as_ref().map_or(&[][..], |labels| labels.catalog.as_slice());
        let set_label = |picked: Option<i64>| -> Run {
            let of = id.to_owned();
            Box::new(move |view, _, cx| view.set_label(&of, picked, cx))
        };
        let mut labels: Vec<AnyElement> = catalog
            .iter()
            .map(|label| {
                let checked = own.iter().any(|own| own.id == label.id);
                let key = ("menu-label", label.id as u64);
                let item = MenuItem::context_dot(key, label.name.clone(), solid(label.color), checked);
                pick(item, set_label(Some(label.id))).into_any_element()
            })
            .collect();
        if !own.is_empty() {
            labels.push(menu_divider(cx).into_any_element());
            let none = MenuItem::context("label-none", "Bỏ phân loại").icon(lucide::X);
            labels.push(pick(none, set_label(None)).into_any_element());
        }
        labels.push(menu_divider(cx).into_any_element());
        for (key, text, create) in [("label-add", "+ Thêm phân loại", true), ("label-manage", TITLE, false)] {
            let open: Run = Box::new(move |_, _, cx| cx.emit(WorkspaceEvent::ManageLabels { create }));
            labels.push(pick(MenuItem::context_button(key, text), open).into_any_element());
        }
        rows.push(MenuRow::Nested(SubMenu {
            glyph: lucide::SLIDERS,
            text: "Phân loại".into(),
            width: LABELS_WIDTH,
            rows: labels,
            on_click: None,
        }));

        if !settings.chat_folders.is_empty() {
            let folders = settings.chat_folders.iter().enumerate().map(|(index, folder)| {
                let (name, id, inside) = (folder.name.clone(), id.to_owned(), folder.contains(id));
                let text = if inside { format!("{name}  ✓") } else { name.clone() };
                let item = MenuItem::context(("menu-folder", index), text);
                pick(item, Box::new(move |view, _, cx| view.assign_folder(&name, &id, !inside, cx))).into_any_element()
            });
            rows.push(MenuRow::Nested(SubMenu {
                glyph: lucide::FOLDER_OPEN,
                text: "Thêm vào thư mục hội thoại".into(),
                width: FOLDERS_WIDTH,
                rows: folders.collect(),
                on_click: None,
            }));
        }
        let mark = if unread { "Đánh dấu đã đọc" } else { "Đánh dấu chưa đọc" };
        let (item, of) = (MenuItem::context("unread", mark).icon(lucide::MESSAGE_SQUARE), id.to_owned());
        let turn = move |view: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
            view.mark_unread(&of, !unread, window, cx);
        };
        rows.push(pick(item, Box::new(turn)).into());
        rows.push(line());

        if is_thread_muted(&settings.muted_threads, thread, now) {
            rows.push(does("unmute", lucide::BELL, "Mở lại thông báo", |view, id, cx| view.mute(id, None, cx)).into());
        } else {
            let choices = mute_choices(now).map(|(text, secs)| {
                let of = id.to_owned();
                let run: Run = Box::new(move |view, _, cx| view.mute(&of, Some((text, secs)), cx));
                pick(MenuItem::context(text, text), run).into_any_element()
            });
            rows.push(MenuRow::Nested(SubMenu {
                glyph: lucide::BELL,
                text: "Tắt thông báo".into(),
                width: MUTE_WIDTH,
                rows: choices.into(),
                on_click: None,
            }));
        }
        let hide = if hidden { "Bỏ ẩn trò chuyện" } else { "Ẩn trò chuyện" };
        rows.push(does("hide", lucide::LOCK, hide, Self::toggle_hidden).into());
        let schedule = |view: &mut Workspace, id: &str, cx: &mut Context<Workspace>| {
            if view.open_by_id(id, cx) {
                view.open_schedule(cx);
            }
        };
        rows.push(does("schedule", lucide::CLOCK, "Hẹn giờ gửi tin nhắn / Nhắc hẹn", schedule).into());
        rows.push(line());
        rows.push(does("delete", lucide::TRASH_2, "Xóa hội thoại", Self::ask_to_delete).danger().into());
        if thread.is_group {
            rows.push(does("leave", lucide::LOG_OUT, "Rời nhóm", Self::ask_to_leave).danger().into());
        }
        rows
    }

    pub(super) fn toggle_pin(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(thread) = self.thread(id) else { return };
        let is_group = thread.is_group;
        let pin = !is_pinned(thread, &self.settings.read(cx).pinned_threads);
        let told = self.change_settings(cx, |settings, threads| pin_thread(settings, threads, id, pin));
        cx.emit(WorkspaceEvent::Told(told.to_owned()));
        let (origin, thread_id) = (self.stamp(), id.to_owned());
        self.changed_by_menu(id, WorkerCmd::PinThread { origin, thread_id, is_group, pin }, cx);
    }

    /// Move a conversation between "Ưu tiên" and "Khác".
    fn toggle_archive(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(is_group) = self.thread(id).map(|thread| thread.is_group) else { return };
        let archive = !self.archived.is_archived(id, is_group);
        let (previous_archived, op_seq) = self.archived.begin_toggle(id, is_group, archive);
        let told = if archive { "Đã chuyển sang mục Khác" } else { "Đã chuyển sang mục Ưu tiên" };
        cx.emit(WorkspaceEvent::Told(told.to_owned()));
        let command = WorkerCmd::UpdateArchivedThread {
            uin: self.account.uin.clone(),
            activation_gen: account_epoch(),
            thread_id: id.to_owned(),
            is_group,
            archive,
            previous_archived,
            version: self.archived.version,
            op_seq,
        };
        self.changed_by_menu(id, command, cx);
    }

    /// Turn notices of a conversation off for the named time, or on again.
    fn mute(&mut self, id: &str, time: Option<(&str, i64)>, cx: &mut Context<Self>) {
        let told = match time {
            Some((name, _)) => format!("🔕 Đã tắt thông báo ({name})"),
            None => "Đã mở lại thông báo hội thoại".to_owned(),
        };
        self.set_mute(id, time.map(|(_, secs)| secs), told, cx);
    }

    /// Mute a conversation without end, or no longer.
    pub(super) fn turn_mute(&mut self, id: &str, mute: bool, cx: &mut Context<Self>) {
        let told = if mute {
            "🔕 Đã tắt thông báo hội thoại"
        } else {
            "🔔 Đã bật lại thông báo hội thoại"
        };
        self.set_mute(id, mute.then_some(-1), told.to_owned(), cx);
    }

    fn set_mute(&mut self, id: &str, secs: Option<i64>, told: String, cx: &mut Context<Self>) {
        let Some(is_group) = self.thread(id).map(|thread| thread.is_group) else { return };
        let duration_sec = self
            .change_settings(cx, |settings, threads| mute_thread(settings, threads, (id, is_group), secs, unix_now()));
        cx.emit(WorkspaceEvent::Told(told));
        let (origin, thread_id, mute) = (self.stamp(), id.to_owned(), secs.is_some());
        self.changed_by_menu(id, WorkerCmd::MuteThread { origin, thread_id, is_group, duration_sec, mute }, cx);
    }

    pub(super) fn toggle_hidden(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(marked) = self.thread(id).map(|thread| thread.presentation.hidden) else { return };
        let settings = self.settings.read(cx);
        if is_hidden_locked(settings, &self.unlocked, id, marked) {
            return cx.emit(WorkspaceEvent::AskPinToShow(id.to_owned()));
        }
        let hide = !is_hidden(settings, id, marked);
        self.hide(id, hide, cx);
    }

    /// Hide a conversation, or show it in the list again.
    pub fn hide(&mut self, id: &str, hide: bool, cx: &mut Context<Self>) {
        let Some(is_group) = self.thread(id).map(|thread| thread.is_group) else { return };
        let was_open = self.data.selected().is_some_and(|open| open.id == id);
        let mut unlocked = std::mem::take(&mut self.unlocked);
        let (told, next) = self.change_settings(cx, |settings, threads| {
            let told = hide_thread(settings, threads, &mut unlocked, id, hide);
            (told, open_after_hiding(settings, threads, id).filter(|_| hide && was_open))
        });
        self.unlocked = unlocked;
        if let Some(next) = next {
            self.open_thread(next, cx);
        }
        cx.emit(WorkspaceEvent::Told(told.to_owned()));
        let (origin, thread_id) = (self.stamp(), id.to_owned());
        self.changed_by_menu(id, WorkerCmd::HideThread { origin, thread_id, is_group, hide }, cx);
    }

    /// Store what the menu changed of a conversation and tell the server.
    fn changed_by_menu(&mut self, id: &str, command: WorkerCmd, cx: &mut Context<Self>) {
        self.save(Changed::One(id.to_owned()));
        if !self.stored_only {
            send(command);
        }
        self.refresh(cx);
    }

    /// Add a conversation to a folder by hand, or take it out.
    fn assign_folder(&mut self, name: &str, id: &str, add: bool, cx: &mut Context<Self>) {
        let told = self.settings.update(cx, |settings, cx| {
            let told = settings.chat_folders.iter_mut().find(|folder| folder.name == name)?.assign(id, add);
            settings.save();
            cx.notify();
            Some(told)
        });
        if let Some(told) = told {
            cx.emit(WorkspaceEvent::Told(told));
        }
    }
}

/// What a row of the menu does.
type Run = Box<dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>)>;
