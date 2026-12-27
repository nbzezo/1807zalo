//! Card of the settings about chat files kept on Google Drive.

use std::rc::Rc;

use gpui::{div, AnyElement, ClickEvent, Context, Div, IntoElement, ParentElement, SharedString, Styled, Window};

use super::settings::SettingsWindow;
use super::settings_backup::{buttons, usable_rows};
use super::settings_rows::{body, button, caption, danger_button, label, main_button, pill, LINE};
use crate::app_core::model::backup_page::{Job, Step};
use crate::app_core::model::drive_files::{
    rule_names, settings_changed, shows_card, stop_uploading, sweep_now, KEEP, KEEP_ABOUT, KEEP_NOTE, KINDS, LARGE,
    LARGE_ABOUT, NEEDS_BACKUP, NEEDS_BACKUP_ABOUT, RULES, SIZES, START_OVER_ABOUT, STORE_ABOUT, STORE_TITLE,
    UPLOADING_ALL, WHEN, WHEN_ABOUT, WHO_ABOUT,
};
use crate::auto_backup::AutoBackupView;
use crate::drive_store::FileStore;
use crate::gpui_ui::components::check_box::faint_check_box;
use crate::gpui_ui::components::press::ClickHandler;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::{self, TextRole};

impl SettingsWindow {
    /// Change the settings of the store.
    fn change_store(&self, change: impl FnOnce(&mut FileStore), cx: &mut Context<Self>) {
        self.on_work(cx, |work, cx| {
            if work.on_backup_page(cx, |page, uin| page.change(uin, |c| change(&mut c.files))) {
                work.on_drive_files(cx, |files, _| files.changed());
                settings_changed();
            }
        });
    }

    /// Buttons next to each other, one of which is in use. `group` tells them apart from others with
    /// the same names.
    fn pills<T: Copy + PartialEq + 'static>(
        group: &'static str,
        current: T,
        options: &[(T, &'static str)],
        pick: impl Fn(&mut FileStore, T) + Copy + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pills = options.iter().map(|(value, name)| {
            let value = *value;
            let click = cx.listener(move |view, _: &ClickEvent, _, cx| {
                if value != current {
                    view.change_store(|store| pick(store, value), cx);
                }
            });
            let pill = pill(*name, value == current, None, click, window, cx);
            pill.h(pt(LINE)).into_any_element()
        });
        let pills: Vec<_> = pills.collect();
        gpui::InteractiveElement::id(buttons(), group).children(pills).into_any_element()
    }

    /// A setting whose choices are below it.
    fn choices(
        &self,
        anchor: &'static str,
        title: &'static str,
        about: Option<&'static str>,
        choices: impl IntoIterator<Item = AnyElement>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let about = about.map(|about| caption(about, cx).pt(pt(8.0)));
        let choices = div().flex().flex_col().gap(pt(12.0)).pt(pt(12.0)).children(choices);
        let row = div().relative().child(self.anchor(anchor)).child(body(title)).children(about);
        row.child(choices).into_any_element()
    }

    /// Settings of the store, below those of the backup.
    pub(super) fn drive_card(
        &mut self,
        view: &AutoBackupView,
        idle: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !shows_card(view) {
            return None;
        }
        let store = &view.files;
        let flip = |view: &mut Self, on: bool, _: &mut Window, cx: &mut Context<Self>| {
            if on {
                view.on_work(cx, |work, cx| work.start_job(Job::keep_files(false), cx));
            } else {
                stop_uploading();
                view.change_store(|store| store.enabled = false, cx);
            }
        };
        let mut parts = vec![self.toggle_row(STORE_TITLE, Some(STORE_ABOUT), store.enabled, flip, cx)];
        parts.extend(self.start_over(cx));
        if store.enabled {
            parts.push(self.totals_row(view, cx).into_any_element());
            parts.extend(self.store_rows(store, window, cx));
        }
        Some(usable_rows(idle, parts, cx).into_any_element())
    }

    fn store_rows(&self, store: &FileStore, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pal = palette(cx);
        let when = Self::pills("files-when", store.when, &WHEN, |store, when| store.when = when, window, cx);
        let (first, second) = rule_names(self.settings.read(cx).split_priority_inbox);
        let name = |name: &'static str| label(name).text_color(pal.text_secondary).pb(pt(6.0));
        let priority =
            Self::pills("files-priority", store.priority, &RULES, |store, rule| store.priority = rule, window, cx);
        let other = Self::pills("files-other", store.other, &RULES, |store, rule| store.other = rule, window, cx);
        let who = [(first, priority), (second, other)]
            .map(|(who, pills)| div().child(name(who)).child(pills).into_any_element());
        let size = Self::pills("files-size", store.large_mb, &SIZES, |store, size| store.large_mb = size, window, cx);
        let large = Self::pills("files-large", store.large, &LARGE, |store, large| store.large = large, window, cx);
        let kinds = KINDS.map(|(name, kind)| {
            let on = store.wants(kind);
            let flip: ClickHandler = Rc::new(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.change_store(|store| store.set_wanted(kind, !on), cx);
            }));
            faint_check_box(name, name, on, flip, window, cx).role_text(TextRole::Body)
        });
        let kinds =
            div().flex().flex_wrap().items_center().min_h(pt(27.0)).gap(pt(20.0)).children(kinds).into_any_element();
        let keep = Self::pills(
            "files-keep",
            store.keep,
            &KEEP,
            |store, keep| {
                sweep_now();
                store.keep = keep;
            },
            window,
            cx,
        );
        let size_of_note = type_scale::size(TextRole::Caption);
        let note = div().flex().items_start().gap(pt(size_of_note * 0.3)).text_color(pal.text_muted);
        let note = note.child(icon(lucide::INFO, size_of_note).mt(pt(1.0))).child(caption(KEEP_NOTE, cx).min_w_0());
        let wants_backup = self.workspace.read(cx).drive.files.wants_backup(store);
        let backup = wants_backup.then(|| {
            let now = self.job_button(button("files-backup", "Sao lưu ngay"), || Job::backup(false), cx);
            self.button_row(NEEDS_BACKUP, NEEDS_BACKUP_ABOUT, now, cx).into_any_element()
        });
        let keep = [Some(keep), Some(note.into_any_element()), backup].into_iter().flatten();
        const KEEP_TITLE: &str = "Giữ bản trên máy sau khi đã lên Drive";
        vec![
            self.choices("Khi nào tải lên", "Khi nào tải lên", Some(WHEN_ABOUT), [when], cx),
            self.choices("Cuộc trò chuyện nào", "Cuộc trò chuyện nào", Some(WHO_ABOUT), who, cx),
            self.choices("Tệp lớn", "Tệp lớn hơn", Some(LARGE_ABOUT), [size, large], cx),
            self.choices("Loại tệp", "Loại tệp", None, [kinds], cx),
            self.choices(KEEP_TITLE, KEEP_TITLE, Some(KEEP_ABOUT), keep, cx),
        ]
    }

    /// What is on Drive and what waits.
    fn totals_row(&self, view: &AutoBackupView, cx: &mut Context<Self>) -> Div {
        let row = self.on_work(cx, |work, cx| {
            work.publish_tabs(cx);
            work.count_files(view)
        });
        let reconnect = row.reconnect;
        let send = cx.listener(move |view, _: &ClickEvent, _, cx| {
            view.on_work(cx, |work, cx| {
                if reconnect {
                    work.start_job(Job::connect_drive(false), cx);
                } else {
                    work.on_drive_files(cx, |files, reporter| files.send_all(reporter));
                }
            });
            if !reconnect {
                view.told(UPLOADING_ALL, cx);
            }
        });
        let manage = cx.listener(|view, _: &ClickEvent, _, cx| {
            view.on_work(cx, |work, cx| {
                work.on_backup_page(cx, |page, _| page.open(Step::Storage));
                work.on_drive_files(cx, |files, _| files.storage.reset());
            });
        });
        let send = button("files-send-all", row.button).enabled(row.can_send).on_click(send);
        let manage = button("files-manage", "Quản lý dung lượng…").enabled(row.can_manage).on_click(manage);
        div()
            .relative()
            .child(self.anchor("Dung lượng trên Drive"))
            .child(body(row.title))
            .child(caption(row.detail, cx).pt(pt(8.0)))
            .child(buttons().pt(pt(12.0)).child(send).child(manage))
    }

    /// Way out when the store on Drive cannot be used from here.
    fn start_over(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let page = self.workspace.read(cx).backup();
        let reason = page.files_refused.clone()?;
        let other = page.other_machine(&reason);
        let other = other.map(|copy| {
            let ask = cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.on_work(cx, |work, cx| work.on_backup_page(cx, |page, _| page.ask_restore(&copy)));
            });
            main_button("files-password", "Nhập mật khẩu…").on_click(ask)
        });
        let over = danger_button("files-start-over", "Bắt đầu kho mới");
        let over = self.job_button(over, || Job::keep_files(true), cx);
        let later = button("files-later", "Để sau").on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.on_work(cx, |work, cx| work.on_backup_page(cx, |page, _| page.files_refused = None));
        }));
        let reason = body(SharedString::from(reason)).text_color(palette(cx).warning_fg);
        let about = caption(START_OVER_ABOUT, cx).pt(pt(10.0));
        let row = buttons().pt(pt(12.0)).children(other).child(over).child(later);
        Some(div().child(reason).child(about).child(row).into_any_element())
    }
}
