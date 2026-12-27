//! Page of the settings about backups: their state, the setup in two steps, the stored copies and
//! their restore. The work itself is in `backup_work`.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, ClickEvent, Context, Div, FocusHandle, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::FocusTrapElement;

use super::backup_work::{progress_bar, tone_color, working_mark, Secret, SecretField};
use super::settings::SettingsWindow;
use super::settings_rows::{
    body, button, caption, card, danger_button, divider, label, main_button, parted, pill, ring, LINE,
};
use super::workspace::Workspace;
use crate::app_core::model::backup_page::{
    copies_about, copy_texts, password_button, password_title, password_warning, period_about, place_name, with_drive,
    BackupPage, Job, StateButton, StateCard, Step, Task, DRIVE_ABOUT, INTRO, MEDIA_ABOUT, MEDIA_TITLE, NOTED,
    PASSWORD_ABOUT, PASSWORD_CHANGED, PASSWORD_HINT, PASSWORD_LABEL, RESTORE_HINT, RESTORE_RULES, SIGN_IN_FIRST,
    TURN_OFF_ABOUT,
};
use crate::auto_backup::{progress_fraction, AutoBackupView, BackupCopy, Destination, Period};
use crate::gpui_ui::components::check_box::faint_check_box;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, soft_stroke, soft_tint, view_size};
use crate::login::unix_now;
use crate::ui_core::lucide;
use crate::ui_core::type_scale::{self, TextRole};

/// Between a title and the line about it.
const ABOUT_GAP: f32 = 8.0;
/// Between two cards of the page.
const CARD_GAP: f32 = 16.0;
/// Width that the text of a row leaves to its button.
const BUTTON_ROOM: f32 = 120.0;

/// What the page about backups keeps while it is open.
#[derive(Default)]
pub(super) struct BackupView {
    password: Option<SecretField>,
    restore: Option<SecretField>,
    /// Of the question before a copy is restored.
    asks: Option<FocusHandle>,
    /// Of the question before a month is removed from Drive.
    pub(super) month: Option<FocusHandle>,
}

/// One of several choices below each other: its name with a line about it.
pub(super) fn radio_row(
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
    about: impl Into<SharedString>,
    chosen: bool,
    pick: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let (pal, title) = (palette(cx), title.into());
    let circle = div().flex().flex_none().items_center().justify_center().w(pt(18.0)).h(pt(20.0));
    let text = div().flex().flex_col().flex_1().min_w_0().gap(pt(2.0)).child(body(title.clone()));
    Press::new(id, title)
        .toggle(Role::RadioButton, chosen)
        .radius(6.0)
        .on_click(Some(pick))
        .render(window, cx)
        .w_full()
        .min_h(pt(LINE))
        .gap(pt(10.0))
        .hover(|style| style.bg(pal.bg_hover))
        .child(circle.child(ring(chosen, 8.0, cx)))
        .child(text.child(caption(about, cx)))
}

/// Card at the top of the page: icon, state in one line, what it means, and the way forward.
fn state_card(
    (glyph, color): (&'static str, Hsla),
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    actions: impl IntoElement,
    cx: &App,
) -> Div {
    let pal = palette(cx);
    let mark = icon(glyph, type_scale::size(TextRole::Heading)).text_color(color);
    let mark = div().flex_none().p(pt(10.0)).rounded(pt(10.0)).bg(soft_tint(&pal, color)).child(mark);
    let title = div().role_text(TextRole::Title).child(title.into());
    let detail = body(detail).text_color(pal.text_secondary).pt(pt(ABOUT_GAP));
    let texts = div().flex_1().min_w_0().child(title).child(detail).child(div().pt(pt(14.0)).child(actions));
    card(cx).pt(pt(15.0)).pb(pt(21.0)).child(div().flex().items_start().gap(pt(14.0)).child(mark).child(texts))
}

/// Buttons next to each other, below each other where there is no room.
pub(super) fn buttons() -> Div {
    div().flex().flex_wrap().items_center().gap(pt(8.0))
}

/// What lies in a card, faded and without answering while a task runs.
pub(super) fn usable(idle: bool, content: impl IntoElement) -> Div {
    let cover = div().absolute().inset_0().occlude();
    let press = |key: &str| matches!(key, "enter" | "space");
    div().relative().w_full().child(content).when(!idle, |el| {
        el.opacity(0.5)
            .child(cover)
            .capture_key_down(move |event, _, cx| {
                if press(&event.keystroke.key) {
                    cx.stop_propagation();
                }
            })
            .capture_key_up(move |event, _, cx| {
                if press(&event.keystroke.key) {
                    cx.stop_propagation();
                }
            })
    })
}

/// `rows` in a card, which keeps its look while a task runs.
pub(super) fn usable_rows(idle: bool, rows: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    card(cx).child(usable(idle, parted(div().flex().flex_col(), rows, cx)))
}

/// `lead` with `text` right after it, which goes on below both when it is long.
/// The space after the last word of a line takes no room.
pub(super) fn running_text(lead: Option<AnyElement>, text: &str, role: TextRole, ink: Hsla) -> Div {
    let space = type_scale::size(role) * 0.28;
    let lead = div().flex().items_center().h(pt(LINE)).when(lead.is_some(), |el| el.pr(pt(8.0))).children(lead);
    let words = text.split_whitespace().map(|word| div().max_w_full().pr(pt(space)).child(word.to_owned()));
    let words: Vec<_> = words.collect();
    div().flex().flex_wrap().items_center().mr(pt(-space)).role_text(role).text_color(ink).child(lead).children(words)
}

impl SettingsWindow {
    /// Ask the main screen for something that may change what the page shows.
    pub(super) fn on_work<R>(
        &self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Workspace, &mut Context<Workspace>) -> R,
    ) -> R {
        self.workspace.update(cx, change)
    }

    fn on_page(
        cx: &Context<Self>,
        change: impl Fn(&mut BackupPage, &str) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let view = cx.entity();
        move |_, _, cx| {
            let workspace = view.read(cx).workspace.clone();
            workspace.update(cx, |work, cx| work.on_backup_page(cx, &change));
        }
    }

    /// Button that hands a task to the worker.
    pub(super) fn job_button(
        &self,
        button: FormButton,
        job: impl Fn() -> Job + 'static,
        cx: &Context<Self>,
    ) -> FormButton {
        let start = cx.listener(move |view, _: &ClickEvent, _, cx| {
            view.on_work(cx, |work, cx| work.start_job(job(), cx));
        });
        button.enabled(self.is_idle(cx)).on_click(start)
    }

    pub(super) fn is_idle(&self, cx: &App) -> bool {
        self.workspace.read(cx).may_back_up()
    }

    /// One setting with its button at the right edge.
    pub(super) fn button_row(
        &self,
        title: &'static str,
        detail: impl Into<SharedString>,
        button: FormButton,
        cx: &App,
    ) -> Div {
        let width = (self.card - BUTTON_ROOM).max(140.0);
        let texts = div().w(pt(width)).flex_none().child(body(title)).child(caption(detail, cx).pt(pt(ABOUT_GAP)));
        let row = div().relative().flex().items_center().justify_between().child(self.anchor(title));
        row.child(texts).child(button)
    }

    pub(super) fn backup(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.uin.is_empty() || self.workspace.read(cx).is_stored_only() {
            return vec![body(SIGN_IN_FIRST).text_color(palette(cx).text_secondary).into_any_element()];
        }
        let view = match self.on_work(cx, |work, _| work.saved_backup()) {
            Ok(view) => view,
            Err(reason) => return vec![self.unreadable(&reason, cx).into_any_element()],
        };
        let step = self.workspace.read(cx).backup().step;
        if step != Step::Password {
            self.backup_view.password = None;
        }
        let parts = match step {
            Step::Home => self.backup_home(&view, window, cx),
            Step::Place => self.backup_place(&view, window, cx),
            Step::Password => self.backup_password(&view, window, cx),
            Step::Found => {
                let title = self.step_title("Khôi phục dữ liệu cũ", Step::Place, cx);
                let copies = self.copies(false, cx).into_any_element();
                let parts = [Some(title.into_any_element()), self.status_line(cx), Some(copies)];
                parts.into_iter().flatten().collect()
            }
        };
        let asks = self.workspace.read(cx).backup().restore.is_some();
        let page = div().relative().flex().flex_col().gap(pt(CARD_GAP)).children(parts);
        let page = page.child(self.anchor("Trạng thái sao lưu")).when(asks, |el| el.opacity(0.5));
        vec![page.into_any_element()]
    }

    fn unreadable(&self, reason: &str, cx: &mut Context<Self>) -> Div {
        let again = main_button("backup-again", "Thiết lập lại").on_click(Self::on_page(cx, BackupPage::set_up_again));
        let mark = (lucide::ALERT_TRIANGLE, palette(cx).warning);
        let detail = BackupPage::unreadable(reason);
        let card = state_card(mark, "Cần thiết lập lại sao lưu", detail, buttons().child(again), cx);
        div().flex().flex_col().gap(pt(CARD_GAP)).child(card).children(self.status_line(cx))
    }

    /// Progress or result of the last task, next to where it was started.
    pub(super) fn status_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        backup_status_line(&self.workspace, cx)
    }

    fn step_title(&self, title: &'static str, back: Step, cx: &mut Context<Self>) -> Div {
        let button = button("backup-back", "Quay lại").letter(lucide::CHEVRON_LEFT).enabled(self.is_idle(cx));
        let button = button.on_click(Self::on_page(cx, move |page, _| page.open(back)));
        let title = div().role_text(TextRole::Title).child(title);
        div().flex().items_center().gap(pt(12.0)).child(button).child(title)
    }

    fn backup_home(&mut self, view: &AutoBackupView, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let idle = self.is_idle(cx);
        let pending = self.on_work(cx, |work, cx| work.is_restore_pending(cx));
        let page = self.workspace.read(cx).backup();
        let working = page.is_big_task() && self.workspace.read(cx).is_backing_up();
        let mut parts = Vec::new();
        if working {
            parts.push(self.working_card(cx).into_any_element());
        } else if pending {
            let failed = page.failed;
            parts.push(self.pending_card(cx).into_any_element());
            parts.extend(self.status_line(cx).filter(|_| failed));
            return parts;
        } else {
            parts.push(self.state(view, cx).into_any_element());
            parts.extend(self.status_line(cx));
        }
        if !view.enabled {
            if !working {
                let rows = INTRO.map(|(title, about)| {
                    div().child(body(title)).child(caption(about, cx).pt(pt(ABOUT_GAP))).into_any_element()
                });
                parts.push(super::settings_rows::rows(rows, cx).into_any_element());
            }
            return parts;
        }
        parts.push(self.backup_settings(view, idle, window, cx).into_any_element());
        parts.extend(self.drive_card(view, idle, window, cx));
        if idle && !self.workspace.read(cx).backup().copies_asked {
            let destination = view.destination;
            self.on_work(cx, |work, cx| work.start_job(Job::list(destination), cx));
        }
        parts.push(self.copies(true, cx).into_any_element());
        parts
    }

    fn working_card(&self, cx: &mut Context<Self>) -> Div {
        let page = self.workspace.read(cx).backup();
        let ((title, detail), done) = (page.working(), progress_fraction(&page.status));
        let mark = match done {
            Some(done) => progress_bar(done, cx).into_any_element(),
            None => working_mark(cx).into_any_element(),
        };
        let stop = div().flex().pt(pt(12.0)).child(stop_button(&self.workspace, cx));
        let actions = div().w_full().child(mark).child(stop);
        state_card((lucide::CLOUD, palette(cx).link_text), title, detail, actions, cx)
    }

    /// A restore waits for the next start.
    fn pending_card(&self, cx: &mut Context<Self>) -> Div {
        let detail = self.workspace.read(cx).backup().pending_detail();
        let again = main_button("backup-start-again", "Mở lại ngay")
            .on_click(cx.listener(|view, _, _, cx| view.on_work(cx, Workspace::start_again)));
        let discard =
            button("backup-discard", "Hủy khôi phục").on_click(Self::on_page(cx, BackupPage::discard_pending));
        let actions = buttons().child(again).child(discard);
        let mark = (lucide::REFRESH, palette(cx).link_text);
        state_card(mark, "Còn một bước để khôi phục xong", detail, actions, cx)
    }

    fn state(&self, view: &AutoBackupView, cx: &mut Context<Self>) -> Div {
        let state = StateCard::of(view, unix_now());
        let first = main_button("backup-state", state.button.label());
        let actions = match state.button {
            StateButton::SetUp => {
                let idle = self.is_idle(cx);
                let set_up = first.enabled(idle).on_click(Self::on_page(cx, |page, _| page.choose_place(false)));
                let find = button("backup-find", "Khôi phục dữ liệu cũ…").enabled(idle);
                let find = find.on_click(Self::on_page(cx, |page, _| page.choose_place(true)));
                buttons().child(set_up).child(find)
            }
            StateButton::Reconnect => buttons().child(self.job_button(first, || Job::connect_drive(true), cx)),
            StateButton::Backup(_) => {
                let storage = state.shows_storage(view).then(|| {
                    let show = cx.listener(|view, _: &ClickEvent, _, cx| view.show_drive_storage(cx));
                    button("backup-storage", "Quản lý dung lượng…").on_click(show)
                });
                buttons().child(self.job_button(first, || Job::backup(false), cx)).children(storage)
            }
        };
        state_card((state.glyph, tone_color(state.tone, cx)), state.title, state.detail, actions, cx)
    }

    /// Pills with how often a backup runs by itself.
    fn periods(
        current: Period,
        pick: impl Fn(&mut BackupPage, &str, Period) + Clone + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pills = Period::ALL.map(|period| {
            let pick = pick.clone();
            let click = Self::on_page(cx, move |page, uin| {
                if period != current {
                    pick(page, uin, period);
                }
            });
            pill(period.label(), period == current, None, click, window, cx).h(pt(LINE)).into_any_element()
        });
        buttons().children(pills)
    }

    fn backup_settings(&self, view: &AutoBackupView, idle: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pick = |page: &mut BackupPage, uin: &str, period| {
            page.change(uin, |c| c.period = period);
        };
        let period = div()
            .relative()
            .child(self.anchor("Chu kỳ sao lưu"))
            .child(body("Chu kỳ sao lưu"))
            .child(caption(period_about(view.period), cx).pt(pt(ABOUT_GAP)))
            .child(Self::periods(view.period, pick, window, cx).pt(pt(12.0)));
        let destination = view.destination;
        let place = button("backup-place", "Thay đổi…").on_click(Self::on_page(cx, move |page, _| {
            page.choose_place(false);
            page.destination = Some(destination);
        }));
        let place = self.button_row("Nơi lưu bản sao lưu", place_name(view), place, cx);
        let media = (view.destination == Destination::Folder || view.include_media).then(|| {
            let change = |view: &mut Self, on: bool, _: &mut Window, cx: &mut Context<Self>| {
                view.on_work(cx, |work, cx| {
                    work.on_backup_page(cx, |page, uin| page.change(uin, |c| c.include_media = on));
                });
            };
            self.toggle_row(MEDIA_TITLE, Some(MEDIA_ABOUT), view.include_media, change, cx)
        });
        let password =
            button("backup-password", "Đổi…").on_click(Self::on_page(cx, |page, _| page.open(Step::Password)));
        let password = self.button_row("Mật khẩu sao lưu", PASSWORD_ABOUT, password, cx);
        let rows =
            [Some(period.into_any_element()), Some(place.into_any_element()), media, Some(password.into_any_element())];
        usable_rows(idle, rows.into_iter().flatten(), cx)
    }

    /// The stored backups, each with its restore button. `files`: with the buttons for single files.
    fn copies(&self, files: bool, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let idle = self.is_idle(cx);
        let page = self.workspace.read(cx).backup();
        let (copies, none) = (page.copies.clone(), page.no_copies(idle));
        let title = div().relative().child(self.anchor("Các bản sao lưu")).child(body("Các bản sao lưu"));
        let mut list = card(cx).child(title.child(caption(copies_about(), cx).pt(pt(ABOUT_GAP))));
        for (place, copy) in copies.iter().flatten().enumerate() {
            list = list.child(divider(cx)).child(self.copy_row(place, copy, idle, cx));
        }
        let none = none.map(|none| body(none).text_color(pal.text_secondary).pt(pt(14.0)));
        list = list.children(none);
        if !files {
            return list;
        }
        let save = self.job_button(button("backup-save", "Lưu thêm một bản ra tệp…"), Job::save_copy, cx);
        let pick = self.job_button(button("backup-pick", "Khôi phục từ tệp…"), Job::pick_file, cx);
        let again = copies.is_none().then(|| {
            let again = button("backup-list", "Tải lại danh sách").enabled(idle);
            again.on_click(Self::on_page(cx, |page, _| page.forget_copies()))
        });
        list.child(divider(cx)).child(buttons().child(save).child(pick).children(again))
    }

    fn copy_row(&self, place: usize, copy: &BackupCopy, idle: bool, cx: &mut Context<Self>) -> Div {
        let (made, size) = copy_texts(copy);
        let asked = copy.clone();
        let restore = FormButton::filled(("backup-restore", place), "Khôi phục…").role(TextRole::Label).height(LINE);
        let restore = restore.enabled(idle).on_click(Self::on_page(cx, move |page, _| page.ask_restore(&asked)));
        let size = label(size).text_color(palette(cx).text_secondary);
        let texts = div().flex().flex_1().min_w_0().items_center().gap(pt(8.0)).child(body(made)).child(size);
        div().flex().items_center().child(texts).child(restore)
    }

    fn backup_place(&self, view: &AutoBackupView, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pal = palette(cx);
        let idle = self.is_idle(cx);
        let page = self.workspace.read(cx).backup();
        let (chosen, finding, connected) = (page.chosen_place(), page.finding, view.drive_email.is_some());
        let (title, next, folder) =
            (page.place_title(view.enabled), page.place_button(connected), page.folder_choice());
        let title = self.step_title(title, Step::Home, cx);
        let choice =
            |place: Destination, (name, about): (&'static str, &'static str), window: &mut Window, cx: &mut _| {
                let pick: ClickHandler = Rc::new(Self::on_page(cx, move |page, _| page.destination = Some(place)));
                radio_row(name, name, about, chosen == place, pick, window, cx).into_any_element()
            };
        let drive = with_drive().then(|| choice(Destination::Drive, ("Google Drive", DRIVE_ABOUT), window, cx));
        let folder = choice(Destination::Folder, folder, window, cx);
        let places = usable_rows(idle, drive.into_iter().chain([folder]), cx);
        let go_on = cx.listener(move |view, _: &ClickEvent, _, cx| {
            view.on_work(cx, |work, cx| {
                if let Some(job) = work.on_backup_page(cx, |page, uin| page.go_on(uin, connected)) {
                    work.start_job(job, cx);
                }
            });
        });
        let mut row = buttons().child(main_button("backup-next", next).enabled(idle).on_click(go_on));
        if chosen == Destination::Drive && connected {
            let other = button("backup-other-drive", "Dùng tài khoản Google khác…");
            let leave = button("backup-disconnect", "Ngắt kết nối");
            row = row.child(self.job_button(other, || Job::connect_drive(false), cx)).child(self.job_button(
                leave,
                Job::disconnect_drive,
                cx,
            ));
        }
        let email = view.drive_email.as_ref().filter(|_| chosen == Destination::Drive);
        let email = email.map(|email| label(format!("Đang kết nối: {email}")).text_color(pal.text_secondary));
        let next = div().flex().flex_col().gap(pt(12.0)).child(row).children(email);
        let off = (view.enabled && !finding).then(|| {
            let off = danger_button("backup-off", "Tắt sao lưu trên máy này").enabled(idle);
            let off = off.on_click(Self::on_page(cx, BackupPage::turn_off));
            let off = div().flex().pt(pt(10.0)).child(off);
            div().pt(pt(8.0)).child(caption(TURN_OFF_ABOUT, cx)).child(off).into_any_element()
        });
        let parts = [Some(title.into_any_element()), self.status_line(cx), Some(places.into_any_element())];
        parts.into_iter().flatten().chain([next.into_any_element()]).chain(off).collect()
    }

    fn backup_password(
        &mut self,
        view: &AutoBackupView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let pal = palette(cx);
        let changing = view.enabled;
        let secret = (Secret::New, PASSWORD_HINT);
        let slot = &mut self.backup_view.password;
        SecretField::keep(slot, secret, &self.workspace, |_: &mut Self, _, _| {}, window, cx);
        let idle = self.is_idle(cx);
        let page = self.workspace.read(cx).backup();
        let (shown, noted, period, lacks) = (page.show_password, page.noted, page.period, page.password_lacks());
        let title = self.step_title(password_title(changing), if changing { Step::Home } else { Step::Place }, cx);
        let field = self.backup_view.password.as_ref().map(|field| {
            field.show(shown, window, cx);
            div().w(pt((self.card - 90.0).min(420.0))).child(field.draw(PASSWORD_LABEL))
        });
        let show = button("backup-show", if shown { "Ẩn" } else { "Hiện" });
        let show = show.on_click(Self::on_page(cx, move |page, _| page.show_password = !shown));
        let warning = div()
            .p(pt(9.0))
            .rounded(pt(8.0))
            .border(pt(1.0))
            .border_color(soft_stroke(&pal, pal.warning_border))
            .bg(pal.warning_bg)
            .child(body(password_warning(changing)).text_color(pal.warning_fg));
        let note: ClickHandler = Rc::new(Self::on_page(cx, move |page, _| page.noted = !noted));
        let noted = faint_check_box("backup-noted", NOTED, noted, note, window, cx).role_text(TextRole::Body);
        let first = div()
            .child(body(PASSWORD_LABEL))
            .child(div().flex().items_center().gap(pt(8.0)).pt(pt(12.0)).children(field).child(show))
            .child(div().pt(pt(16.0)).child(warning))
            .child(div().flex().items_center().pt(pt(14.0)).min_h(pt(44.0)).child(noted));
        let periods = (!changing).then(|| {
            let pick = |page: &mut BackupPage, _: &str, period| page.period = period;
            let pills = Self::periods(period, pick, window, cx).pt(pt(12.0));
            div().child(body("Chu kỳ sao lưu")).child(pills).into_any_element()
        });
        let rows = usable_rows(idle, [first.into_any_element()].into_iter().chain(periods), cx);
        let take = cx.listener(move |view, _: &ClickEvent, _, cx| {
            let used = view.on_work(cx, |work, cx| {
                let job = work.on_backup_page(cx, |page, uin| page.use_password(uin, changing));
                job.map(|job| work.start_job(job, cx)).is_some()
            });
            if used && changing {
                view.told(PASSWORD_CHANGED, cx);
            }
        });
        let save = main_button("backup-use-password", password_button(changing));
        let save = save.enabled(idle && lacks.is_empty()).on_click(take);
        let last = buttons().child(save).child(label(lacks).text_color(pal.text_secondary));
        let parts = [Some(title.into_any_element()), self.status_line(cx), Some(rows.into_any_element())];
        parts.into_iter().flatten().chain([last.into_any_element()]).collect()
    }

    /// Restore the copy asked about.
    fn restore(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.on_work(cx, |work, cx| {
            if !work.may_back_up() {
                return;
            }
            if let Some(job) = work.on_backup_page(cx, |page, _| page.start_restore()) {
                work.start_job(job, cx);
            }
        });
    }

    /// The question before a copy is restored, over the whole window.
    pub(super) fn restore_question(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let page = self.workspace.read(cx).backup();
        let Some(title) = page.restore.as_ref().map(|choice| format!("Khôi phục {}?", choice.title)) else {
            if self.backup_view.asks.take().is_some() {
                self.focus_handle().focus(window, cx);
            }
            self.backup_view.restore = None;
            return None;
        };
        let failed = page.failed.then(|| page.status.clone());
        let secret = (Secret::Restore, "");
        SecretField::keep(&mut self.backup_view.restore, secret, &self.workspace, Self::restore, window, cx);
        let ready = !self.workspace.read(cx).backup().restore_password.is_empty() && self.is_idle(cx);
        let field = self.backup_view.restore.as_ref()?;
        let focus = self.backup_view.asks.get_or_insert_with(|| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            focus
        });
        let focus = focus.clone();
        let pal = palette(cx);
        let width = (view_size(window).0 - 24.0).clamp(260.0, 420.0);
        let rules = RESTORE_RULES.map(|rule| body(format!("•  {rule}")));
        let drop = || Self::on_page(cx, |page, _| page.drop_restore());
        let cancel = button("restore-cancel", "Hủy").on_click(drop());
        let start = main_button("restore-start", "Khôi phục").enabled(ready);
        let start = start.on_click(cx.listener(|view, _, window, cx| view.restore(window, cx)));
        let field = div().pt(pt(6.0)).child(field.draw("Mật khẩu sao lưu"));
        let card = card(cx)
            .w(pt(width + 40.0))
            .p(pt(19.0))
            .occlude()
            .child(div().role_text(TextRole::Title).child(title.clone()))
            .child(div().flex().flex_col().gap(pt(8.0)).pt(pt(14.0)).children(rules))
            .child(body("Mật khẩu sao lưu").pt(pt(16.0)))
            .child(field)
            .child(caption(RESTORE_HINT, cx).pt(pt(10.0)))
            .children(failed.map(|why| body(why).text_color(pal.danger_text).pt(pt(12.0))))
            .child(div().flex().gap(pt(8.0)).pt(pt(20.0)).child(start).child(cancel));
        let leave = drop();
        let cover = div().id("restore-question").role(Role::Dialog).aria_label(title).absolute().inset_0().flex();
        let cover = cover
            .items_center()
            .justify_center()
            .occlude()
            .track_focus(&focus)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(move |event, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    leave(&ClickEvent::default(), window, cx);
                }
            });
        Some(cover.child(card).focus_trap("restore-question-focus", &focus).into_any_element())
    }
}

/// "Dừng" for the running task.
pub(super) fn stop_button<V: 'static>(workspace: &gpui::Entity<Workspace>, cx: &Context<V>) -> FormButton {
    let stopping = workspace.read(cx).backup.is_stopping();
    let workspace = workspace.clone();
    let stop = move |_: &ClickEvent, _: &mut Window, cx: &mut App| workspace.update(cx, Workspace::stop_job);
    button("backup-stop", "Dừng").enabled(!stopping).on_click(stop)
}

/// Progress or result of the last task.
pub(super) fn backup_status_line<V: 'static>(
    workspace: &gpui::Entity<Workspace>,
    cx: &mut Context<V>,
) -> Option<AnyElement> {
    let (pal, work) = (palette(cx), workspace.read(cx));
    let (page, busy) = (work.backup(), work.is_backing_up());
    if page.status.is_empty() {
        return None;
    }
    let ink = if page.failed { pal.danger_text } else { pal.text_secondary };
    let stops = busy && page.task != Task::List;
    let mark = busy.then(|| working_mark(cx).into_any_element());
    let line = running_text(mark, &page.status, TextRole::Body, ink);
    Some(line.children(stops.then(|| stop_button(workspace, cx))).into_any_element())
}
