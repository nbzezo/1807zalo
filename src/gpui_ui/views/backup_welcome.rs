//! Dialog of the first login on a machine that holds nothing of the account: bring a backup back,
//! or start empty. It stays over the main screen until answered; the settings are the later way in.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    div, AnyElement, App, ClickEvent, Context, Div, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::FocusTrapElement;

use super::backup_work::{mark_line, progress_bar, Secret, SecretField};
use super::settings_backup::{backup_status_line, buttons, radio_row, stop_button};
use super::settings_rows::{body, button, caption, card, label, main_button, LINE};
use super::workspace::Workspace;
use crate::app_core::model::backup_page::{
    choice_texts, made_at, welcome_lines, with_drive, BackupPage, Job, Welcome, CHOOSE_EMPTY, CHOOSE_HINTS,
    CHOOSE_TITLE, DONE_NOTE, DONE_TITLE, WELCOME_NOTE, WELCOME_TITLE, WORKING_NOTE, WORKING_TITLE,
};
use crate::auto_backup::{progress_fraction, Destination};
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::paint;
use crate::gpui_ui::components::press::ClickHandler;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, view_size};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::{self, TextRole};

const PAD: f32 = 24.0;
/// Height of the listed copies.
const COPIES: f32 = 220.0;
/// Between two parts of the dialog.
const GAP: f32 = 8.0;

/// What the dialog shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Ask,
    Choose,
    Working,
    Done,
}

pub struct RestoreWelcome {
    workspace: Entity<Workspace>,
    password: Option<SecretField>,
    focus: FocusHandle,
}

impl RestoreWelcome {
    /// Takes the focus.
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self { workspace, password: None, focus }
    }

    fn on_page(
        cx: &Context<Self>,
        change: impl Fn(&mut BackupPage) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let view = cx.entity();
        move |_, _, cx| {
            let workspace = view.read(cx).workspace.clone();
            workspace.update(cx, |work, cx| work.on_backup_page(cx, |page, _| change(page)));
        }
    }

    /// Button that hands a task to the worker, while none runs.
    fn job_button(&self, button: FormButton, job: impl Fn() -> Job + 'static, cx: &Context<Self>) -> FormButton {
        let start = cx.listener(move |view, _: &ClickEvent, _, cx| {
            view.workspace.update(cx, |work, cx| work.start_job(job(), cx));
        });
        button.enabled(self.workspace.read(cx).may_back_up()).on_click(start)
    }

    fn title(text: &'static str) -> Div {
        div().role_text(TextRole::Title).child(text)
    }

    fn ask(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let drive = with_drive();
        let (intro, lines) = welcome_lines(drive);
        let idle = self.workspace.read(cx).may_back_up();
        let connect = main_button("welcome-drive", "Kết nối Google Drive…");
        let connect = drive.then(|| self.job_button(connect, || Job::connect_drive(false), cx));
        const PICK: &str = "Khôi phục từ tệp…";
        let pick = if drive { button("welcome-file", PICK) } else { main_button("welcome-file", PICK) };
        let pick = self.job_button(pick, Job::pick_file, cx);
        let empty = button("welcome-empty", "Bắt đầu mới").enabled(idle);
        let empty = empty.on_click(Self::on_page(cx, BackupPage::start_empty));
        let intro = body(intro).text_color(palette(cx).text_secondary);
        let lines = lines.into_iter().map(|line| mark_line(line, cx).into_any_element());
        let lines = div().flex().flex_col().gap(pt(GAP)).pt(pt(4.0)).children(lines);
        let row = buttons().pt(pt(4.0)).children(connect).child(pick).child(empty);
        [Some(Self::title(WELCOME_TITLE)), Some(intro), Some(lines)]
            .into_iter()
            .flatten()
            .map(IntoElement::into_any_element)
            .chain(backup_status_line(&self.workspace, cx))
            .chain([row.into_any_element(), caption(WELCOME_NOTE, cx).into_any_element()])
            .collect()
    }

    fn restore(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.workspace.update(cx, |work, cx| {
            if !work.may_back_up() {
                return;
            }
            if let Some(job) = work.on_backup_page(cx, |page, _| page.welcome_restore()) {
                let sent = work.start_job(job, cx);
                work.on_backup_page(cx, |page, _| page.welcome_started(sent));
            }
        });
    }

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pal = palette(cx);
        let mut parts = vec![Self::title(CHOOSE_TITLE).into_any_element()];
        let work = self.workspace.read(cx);
        let (page, idle) = (work.backup(), work.may_back_up());
        let (file, picked) = match &page.welcome {
            Some(Welcome::Choose { file, picked }) => (file.as_ref().map(|file| file.title.clone()), *picked),
            _ => (None, 0),
        };
        let (copies, has_source) = (page.copies.clone(), page.welcome_source().is_some());
        let is_file = file.is_some();
        if let Some(name) = file {
            parts.push(body(format!("Tệp: {name}")).text_color(pal.text_secondary).into_any_element());
        } else {
            let saved = self.workspace.update(cx, |work, _| work.saved_backup());
            if let Some(email) = saved.ok().and_then(|view| view.drive_email) {
                let line = label(format!("Đang kết nối: {email}")).text_color(pal.text_secondary);
                parts.push(line.into_any_element());
            }
            let rows = copies.iter().flatten().enumerate().map(|(place, copy)| {
                let (made, about) = choice_texts(copy, place == 0);
                let pick: ClickHandler = Rc::new(Self::on_page(cx, move |page| page.pick_copy(place)));
                radio_row(("welcome-copy", place), made, about, place == picked, pick, window, cx).into_any_element()
            });
            let rows: Vec<_> = rows.collect();
            let list = div().id("welcome-copies").flex().flex_col().flex_none().gap(pt(GAP + 3.0)).max_h(pt(COPIES));
            parts.push(list.overflow_y_scroll().children(rows).into_any_element());
            if copies.as_ref().is_some_and(Vec::is_empty) {
                parts.push(body(CHOOSE_EMPTY).text_color(pal.text_secondary).into_any_element());
            }
        }
        if has_source {
            let secret = (Secret::Restore, "");
            SecretField::keep(&mut self.password, secret, &self.workspace, Self::restore, window, cx);
            const NAME: &str = "Mật khẩu sao lưu";
            parts.push(body(NAME).pt(pt(4.0)).into_any_element());
            parts.extend(self.password.as_ref().map(|field| field.draw(NAME).into_any_element()));
            parts.extend(CHOOSE_HINTS.map(|hint| caption(hint, cx).into_any_element()));
        } else {
            self.password = None;
        }
        parts.extend(backup_status_line(&self.workspace, cx));
        let back = button("welcome-back", "Quay lại").enabled(idle);
        let mut row = buttons().child(back.on_click(Self::on_page(cx, BackupPage::welcome_back)));
        if !is_file && !has_source {
            let list = button("welcome-list", "Tải lại danh sách");
            let list = copies.is_none().then(|| self.job_button(list, || Job::list(Destination::Drive), cx));
            let other = button("welcome-other", "Dùng tài khoản Google khác…");
            row = row.children(list).child(self.job_button(other, || Job::connect_drive(false), cx));
        }
        if has_source {
            let ready = !self.workspace.read(cx).backup().restore_password.is_empty();
            let start = main_button("welcome-restore", "Khôi phục").enabled(ready && idle);
            row = row.child(start.on_click(cx.listener(|view, _, window, cx| view.restore(window, cx))));
        }
        parts.push(row.into_any_element());
        parts
    }

    fn working(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pal = palette(cx);
        let work = self.workspace.read(cx);
        let page = work.backup();
        let (status, steps) = (page.status.clone(), page.restore_steps(work.backup.is_stopping()));
        let done = progress_fraction(&status).map(|done| progress_bar(done, cx).into_any_element());
        let size = type_scale::size(TextRole::Body);
        let steps = steps.map(|(steps, current)| {
            let rows = steps.into_iter().enumerate().map(|(place, step)| {
                let mark = div().flex().flex_none().items_center().justify_center().size(pt(paint::SPINNER));
                let mark = match place.cmp(&current) {
                    std::cmp::Ordering::Less => mark.child(icon(lucide::CHECK, size).text_color(pal.accent_online)),
                    std::cmp::Ordering::Equal => {
                        mark.child(paint::spinner("welcome-step", paint::SPINNER, pal.text_primary))
                    }
                    std::cmp::Ordering::Greater => mark.text_color(pal.text_muted).child("•"),
                };
                let ink = if place > current { pal.text_muted } else { pal.text_primary };
                let row = div().flex().items_center().gap(pt(GAP)).min_h(pt(LINE - 6.0));
                row.child(mark).child(body(step).text_color(ink))
            });
            div().flex().flex_col().gap(pt(4.0)).children(rows).into_any_element()
        });
        let head = [Self::title(WORKING_TITLE), body(status).text_color(pal.text_secondary)];
        let stop = div().flex().child(stop_button(&self.workspace, cx)).into_any_element();
        let note = caption(WORKING_NOTE, cx).pt(pt(4.0)).into_any_element();
        head.map(IntoElement::into_any_element).into_iter().chain(done).chain(steps).chain([note, stop]).collect()
    }

    fn done(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let lines = self.workspace.update(cx, |work, cx| work.restored(cx));
        let made = match &self.workspace.read(cx).backup().welcome {
            Some(Welcome::Done(done)) => made_at(done.created_at),
            _ => String::new(),
        };
        let from = body(format!("Từ bản ngày {made}.")).text_color(palette(cx).text_secondary);
        let lines = lines.into_iter().map(|line| mark_line(line, cx));
        let lines = div().flex().flex_col().gap(pt(GAP)).pt(pt(4.0)).children(lines);
        let again = main_button("welcome-start-again", "Mở lại ứng dụng")
            .on_click(cx.listener(|view, _, _, cx| view.workspace.update(cx, Workspace::start_again)));
        let again = div().flex().pt(pt(4.0)).child(again);
        [Self::title(DONE_TITLE), from, lines, again, caption(DONE_NOTE, cx)].map(IntoElement::into_any_element).into()
    }

    fn page(&self, cx: &App) -> Page {
        match self.workspace.read(cx).backup().welcome {
            None | Some(Welcome::Ask) => Page::Ask,
            Some(Welcome::Choose { .. }) => Page::Choose,
            Some(Welcome::Working) => Page::Working,
            Some(Welcome::Done(_)) => Page::Done,
        }
    }
}

impl Render for RestoreWelcome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.page(cx);
        if page != Page::Choose && self.password.take().is_some() {
            self.focus.focus(window, cx);
        }
        let parts = match page {
            Page::Ask => self.ask(cx),
            Page::Choose => self.choose(window, cx),
            Page::Working => self.working(cx),
            Page::Done => self.done(cx),
        };
        let (width, height) = view_size(window);
        let width = (width - 72.0).clamp(220.0, 420.0);
        let content = div().id("welcome-content").flex().flex_col().gap(pt(GAP));
        let content = content.max_h(pt((height - 96.0).max(160.0))).overflow_y_scroll().children(parts);
        let card = card(cx).w(pt(width + 2.0 * PAD + 2.0)).p(pt(PAD)).occlude().child(content);
        div()
            .id("restore-welcome")
            .role(Role::Dialog)
            .aria_label(WELCOME_TITLE)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(palette(cx).scrim)
            .occlude()
            .track_focus(&self.focus)
            .child(card)
            .focus_trap("restore-welcome-focus", &self.focus)
    }
}
