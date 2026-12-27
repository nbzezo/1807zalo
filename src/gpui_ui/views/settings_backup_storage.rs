//! What the page about room shows for Google Drive: what chat files take by kind, conversation and
//! month, and the removal of a month.

use gpui::{
    div, relative, AnyElement, App, ClickEvent, Context, Div, Hsla, IntoElement, ParentElement, Styled, Window,
};

use super::backup_work::working_mark;
use super::settings::SettingsWindow;
use super::settings_backup::{buttons, running_text, usable};
use super::settings_rows::{act, body, button, caption, card, divider, label, LINE};
use crate::app_core::model::drive_storage::{
    fraction, kind_label, month_row, total, LargeThread, Storage, CHOICES, EMPTY, LARGEST_ABOUT, MONTHS_ABOUT,
};
use crate::auto_backup::AutoBackupView;
use crate::drive_local::{Month, Usage};
use crate::drive_store::Kind;
use crate::gpui_ui::components::dialog::{Dialog, DialogChoice};
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::select::Select;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt};
use crate::storage_manager::format_bytes;
use crate::ui_core::type_scale::TextRole;

fn kind_color(kind: Kind, cx: &App) -> Hsla {
    let pal = palette(cx);
    match kind {
        Kind::Photo => pal.accent_online,
        Kind::Video => pal.primary,
        Kind::Document => pal.warning,
        Kind::Voice => pal.text_muted,
    }
}

impl SettingsWindow {
    fn on_storage<R>(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Storage) -> R) -> R {
        self.on_work(cx, |work, cx| work.on_drive_files(cx, |files, _| change(&mut files.storage)))
    }

    pub(super) fn drive_storage(&self, view: &AutoBackupView, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.on_work(cx, |work, _| work.measure_files());
        let storage = &self.workspace.read(cx).drive.files.storage;
        let (running, usage) = (storage.progress().map(str::to_owned), storage.usage.clone());
        let is_running = running.is_some();
        let running = running.map(|line| {
            let stop = button("storage-stop", "Dừng")
                .on_click(cx.listener(|view, _, _, cx| view.on_storage(cx, |storage| storage.stop())));
            let line = body(line).text_color(palette(cx).text_secondary);
            buttons().child(working_mark(cx)).child(line).child(stop)
        });
        let page = div().flex().flex_col().gap(pt(16.0)).children(running);
        let Some(usage) = usage else { return page.child(working_mark(cx)) };
        let page = page.child(self.kinds(&usage, cx));
        if total(&usage) == 0 {
            return page;
        }
        let months = self.months(&usage, cx);
        page.child(self.largest(&usage, window, cx)).child(usable(!is_running && view.drive_email.is_some(), months))
    }

    fn kinds(&self, usage: &Usage, cx: &Context<Self>) -> Div {
        let pal = palette(cx);
        let all = total(usage);
        let (title, room) = self.workspace.read(cx).drive.files.storage.heading(usage);
        let title = div().role_text(TextRole::Title).text_color(pal.text_primary).child(title);
        let head = running_text(Some(title.into_any_element()), &room, TextRole::Label, pal.text_secondary);
        let card = card(cx).child(head);
        if all == 0 {
            return card.child(body(EMPTY).text_color(pal.text_secondary).pt(pt(6.0)));
        }
        let parts = usage.kinds.iter().map(|(kind, bytes)| {
            let part = div().h_full().min_w(pt(2.0)).rounded(pt(3.0)).bg(kind_color(*kind, cx));
            part.flex_basis(relative(fraction(*bytes, all))).flex_shrink(1.0)
        });
        let names = usage.kinds.iter().map(|(kind, bytes)| {
            let dot = div().flex_none().size(pt(10.0)).rounded(pt(3.0)).bg(kind_color(*kind, cx));
            let name = caption(format!("{} {}", kind_label(*kind), format_bytes(*bytes)), cx);
            div().flex().items_center().gap(pt(8.0)).child(dot).child(name.text_color(pal.text_secondary))
        });
        let bar = div().flex().gap(pt(2.0)).w_full().h(pt(14.0)).children(parts);
        card.child(div().pt(pt(12.0)).child(bar))
            .child(buttons().pt(pt(12.0)).min_h(pt(12.0 + LINE)).gap(pt(18.0)).children(names))
    }

    fn largest(&self, usage: &Usage, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (threads, rest) = self.workspace.read(cx).largest_threads(usage, cx);
        let rows: Vec<_> = threads.into_iter().map(|thread| self.large_thread(thread, window, cx)).collect();
        let rest = rest.map(|rest| caption(rest, cx).pt(pt(12.0)));
        card(cx)
            .child(body("Tốn nhiều nhất"))
            .child(caption(LARGEST_ABOUT, cx).pt(pt(6.0)))
            .children(rows)
            .children(rest)
    }

    fn large_thread(&self, thread: LargeThread, _: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let id = thread.id.clone();
        let pick = act(cx, move |view, place: usize, _, cx| {
            view.on_work(cx, |work, cx| {
                work.on_drive_files(cx, |files, reporter| files.storage.choose(id.clone(), place, reporter));
            });
        });
        let id = gpui::SharedString::from(format!("drive-choice-{}", thread.id));
        let names = CHOICES.map(|(_, name)| name);
        let choice = Select::new(id, format!("Lưu tệp của {}", thread.name), names, thread.choice, 176.0, pick);
        let name = div().flex().flex_col().flex_1().min_w_0().gap(pt(1.0));
        let name = name.child(body(thread.name).truncate()).child(caption(thread.about, cx));
        let row = div().flex().items_center().gap(pt(16.0)).child(name).child(body(thread.size)).child(choice.filled());
        let bar = div().h_full().w(relative(thread.part)).rounded(pt(3.0)).bg(pal.primary);
        let bar = div().w_full().h(pt(6.0)).rounded(pt(3.0)).bg(pal.bg_hover).child(bar);
        div().pt(pt(12.0)).child(row).child(div().pt(pt(6.0)).child(bar))
    }

    fn months(&self, usage: &Usage, cx: &mut Context<Self>) -> Div {
        let head = card(cx).child(body("Theo tháng gửi")).child(caption(MONTHS_ABOUT, cx).pt(pt(6.0)));
        let rows = usage.months.iter().map(|month| {
            let row = self.month(month, cx);
            div().child(divider(cx)).child(row)
        });
        let rows: Vec<_> = rows.collect();
        head.children(rows)
    }

    fn month(&self, month: &Month, cx: &mut Context<Self>) -> Div {
        let (title, files, size) = month_row(month);
        let asked = month.clone();
        let remove = cx.listener(move |view, _: &ClickEvent, _, cx| {
            view.on_work(cx, |work, cx| {
                work.on_drive_files(cx, |_, reporter| Storage::ask_month(asked.clone(), reporter));
            });
        });
        let id = gpui::SharedString::from(format!("month-{}", month.key));
        let remove = FormButton::soft_danger(id, "Xóa…").role(TextRole::Label).height(LINE).on_click(remove);
        let files = label(files).text_color(palette(cx).text_secondary);
        let row = div().flex().items_center().gap(pt(16.0)).child(body(title).flex_1().min_w_0());
        row.child(files).child(body(size)).child(remove)
    }

    /// The question before a month is removed from Drive.
    pub(super) fn month_question(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(question) = self.workspace.read(cx).drive.files.storage.question() else {
            if self.backup_view.month.take().is_some() {
                self.focus_handle().focus(window, cx);
            }
            return None;
        };
        let focus = self.backup_view.month.get_or_insert_with(|| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            focus
        });
        let focus = focus.clone();
        let answer = cx.listener(|view, choice: &DialogChoice, _, cx| {
            let folder = view.settings.read(cx).download_dir.clone();
            view.on_work(cx, |work, cx| {
                work.on_drive_files(cx, |files, reporter| match choice {
                    DialogChoice::Confirm => files.storage.delete_month(reporter),
                    DialogChoice::Alternate => files.storage.save_month(&folder, reporter),
                    DialogChoice::Cancel => files.storage.asking = None,
                });
            });
        });
        let dialog = Dialog::new(&focus, question.title, question.body, question.confirm, "Hủy", {
            move |choice, window, cx| answer(&choice, window, cx)
        });
        let dialog = dialog.danger();
        let dialog = match question.save_first {
            Some(text) => dialog.alternate(text),
            None => dialog,
        };
        Some(dialog.into_any_element())
    }
}
