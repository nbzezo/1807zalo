//! Right-click menu of a conversation in the list.

use gpui::{AnyElement, App, Context, IntoElement, SharedString, Window};

use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::model::inbox::{is_hidden, is_pinned};
use crate::gpui_ui::components::context_menu::{context_menu, MenuRow, SubMenu};
use crate::gpui_ui::components::menu::{menu_divider, MenuItem};
use crate::gpui_ui::theme::solid;
use crate::login::unix_now;
use crate::ui_core::lucide;
use crate::ui_core::thread_row::mute_choices;
use crate::unread::is_thread_muted;

const WIDTH: f32 = 224.0;
const LABELS_WIDTH: f32 = 156.0;
const FOLDERS_WIDTH: f32 = 168.0;
const MUTE_WIDTH: f32 = 184.0;

impl Workspace {
    /// `row` of the conversation `id`, with its menu.
    pub(super) fn with_menu(&self, id: &str, row: AnyElement, cx: &Context<Self>) -> AnyElement {
        let (view, thread) = (cx.entity().downgrade(), id.to_owned());
        let menu = context_menu(SharedString::from(format!("menu-{id}")), WIDTH, row, move |close, _, cx| {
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
        });
        menu.into_any_element()
    }

    fn menu_rows(&self, id: &str, pick: &dyn Fn(MenuItem, Run) -> MenuItem, cx: &App) -> Vec<MenuRow> {
        let Some(thread) = self.data.threads.iter().find(|thread| thread.id == id) else { return Vec::new() };
        let settings = self.settings.read(cx);
        let now = unix_now();
        let hidden = is_hidden(settings, id, thread.presentation.hidden);
        let unread = self.data.unread_counts.get(id).is_some_and(|count| *count > 0);
        // What the server has to know waits for the worker that talks to it.
        let missing = |item: MenuItem| pick(item, Box::new(|_, _, cx| cx.emit(WorkspaceEvent::Missing)));
        let action = |key: &'static str, glyph, text: &'static str| missing(MenuItem::context(key, text).icon(glyph));
        let line = || MenuRow::from(menu_divider(cx));

        let pinned = is_pinned(thread, &settings.pinned_threads);
        let pin = if pinned { "Bỏ ghim hội thoại" } else { "Ghim hội thoại" };
        let mut rows: Vec<MenuRow> = vec![action("pin", lucide::PIN, pin).into()];
        if settings.split_priority_inbox && !hidden {
            let archived = self.archived.is_archived(id, thread.is_group);
            let text = if archived { "Chuyển sang mục Ưu tiên" } else { "Chuyển sang mục Khác" };
            rows.push(action("archive", lucide::FOLDER_OPEN, text).into());
        }
        rows.push(line());

        let own = self.labels_of(id);
        let catalog = self.labels.as_ref().map_or(&[][..], |labels| labels.catalog.as_slice());
        let mut labels: Vec<AnyElement> = catalog
            .iter()
            .map(|label| {
                let checked = own.iter().any(|own| own.id == label.id);
                let key = ("menu-label", label.id as u64);
                missing(MenuItem::context_dot(key, label.name.clone(), solid(label.color), checked)).into_any_element()
            })
            .collect();
        if !own.is_empty() {
            labels.push(menu_divider(cx).into_any_element());
            labels.push(action("label-none", lucide::X, "Bỏ phân loại").into_any_element());
        }
        labels.push(menu_divider(cx).into_any_element());
        for (key, text) in [("label-add", "+ Thêm phân loại"), ("label-manage", "Quản lý phân loại")] {
            labels.push(missing(MenuItem::context_button(key, text)).into_any_element());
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
            rows.push(action("unmute", lucide::BELL, "Mở lại thông báo").into());
        } else {
            let choices = mute_choices(now).map(|(text, _)| missing(MenuItem::context(text, text)).into_any_element());
            rows.push(MenuRow::Nested(SubMenu {
                glyph: lucide::BELL,
                text: "Tắt thông báo".into(),
                width: MUTE_WIDTH,
                rows: choices.into(),
                on_click: None,
            }));
        }
        let hide = if hidden { "Bỏ ẩn trò chuyện" } else { "Ẩn trò chuyện" };
        rows.push(action("hide", lucide::LOCK, hide).into());
        rows.push(action("schedule", lucide::CLOCK, "Hẹn giờ gửi tin nhắn / Nhắc hẹn").into());
        rows.push(line());
        rows.push(action("delete", lucide::TRASH_2, "Xóa hội thoại").danger().into());
        if thread.is_group {
            rows.push(action("leave", lucide::LOG_OUT, "Rời nhóm").danger().into());
        }
        rows.push(line());
        rows.push(action("report", lucide::BAN, "Báo xấu").into());
        rows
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
