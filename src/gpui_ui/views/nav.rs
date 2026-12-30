//! Navigation at the left edge: an icon rail, or a labeled list in a wide window.

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window,
};

use super::settings_sync::tone_color;
use super::sync_work::is_syncing;
use super::workspace::{Columns, Workspace, WorkspaceEvent};
use crate::app_core::model::calls::Callee;
use crate::gpui_ui::components::avatar::{corner_pill, dot_at, photo};
use crate::gpui_ui::components::paint::{feed_icon, progress_ring, sidebar_icon, task_icon};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, through};
use crate::ui_core::count_pill::badge_count_label;
use crate::ui_core::lucide;
use crate::ui_core::navigation::Page;
use crate::ui_core::type_scale::TextRole;

const CALL_NEEDS_LOGIN: &str = "Phiên đăng nhập đã hết hạn. Hãy đăng nhập lại để gọi.";

/// Lower than this the navigation scrolls: with icons only, then with labels.
const RAIL_NEEDS: f32 = 500.0;
const LIST_NEEDS: f32 = 400.0;

const FEED_HINT: &str = "Tường nhà / Nhật ký bạn bè";

/// A page in the navigation.
struct Entry {
    page: Page,
    id: &'static str,
    label: &'static str,
    hint: SharedString,
}

impl Entry {
    fn icon(&self, size: f32) -> Div {
        match self.page {
            Page::Messages => icon(lucide::MESSAGE_SQUARE, size),
            Page::Cloud => icon(lucide::CLOUD, size),
            Page::Contacts => icon(lucide::USERS, size),
            Page::Feed => feed_icon(size),
            Page::Notes => icon(lucide::FILE_TEXT, size),
            Page::Tasks => task_icon(size),
        }
    }
}

impl Workspace {
    pub(super) fn render_nav(
        &mut self,
        columns: Columns,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pal = palette(cx);
        let wide = columns.nav_wide;
        let (pad_x, pad_y) = match (wide, columns.breakpoints.is_narrow_w) {
            (true, _) => (10.0, 12.0),
            (false, true) => (4.0, 14.0),
            (false, false) => (8.0, 14.0),
        };
        let foot = match (wide, columns.breakpoints.nav_can_expand) {
            (true, _) => 8.0,
            (false, true) => 13.0,
            (false, false) => 18.0,
        };
        let scrolls = columns.height - 2.0 * pad_y < if wide { LIST_NEEDS } else { RAIL_NEEDS };
        let rows = if wide { self.nav_rows(window, cx) } else { self.nav_icons(columns, window, cx) };
        let nav = div()
            .id("nav")
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .w(pt(columns.nav_width))
            .overflow_hidden()
            .bg(through(&pal, pal.bg_app))
            .border(pt(1.0))
            .border_color(through(&pal, pal.border))
            .px(pt(pad_x - 1.0))
            .pt(pt(pad_y - 1.0))
            .pb(pt(foot))
            .when(!wide, |el| el.items_center())
            .when(scrolls, |el| el.overflow_y_scroll())
            .children(rows);
        let shut = self.page() == Page::Notes && self.notes.data.import.is_some();
        div()
            .relative()
            .flex_none()
            .h_full()
            .child(nav.when(shut, |el| el.opacity(0.5)))
            .when(shut, |el| el.child(div().absolute().inset_0().occlude()))
    }

    fn entry(&self, page: Page, cx: &App) -> Entry {
        let (id, label, hint) = match page {
            Page::Messages => ("nav-messages", "Tất cả tin nhắn", "Tin nhắn".into()),
            Page::Cloud => ("nav-cloud", "Cloud của tôi", "Lưu trữ đám mây cá nhân".into()),
            Page::Contacts => ("nav-contacts", "Danh bạ", self.contacts_of(cx).page_name().into()),
            Page::Feed => ("nav-feed", "Nhật ký", FEED_HINT.into()),
            Page::Notes => ("nav-notes", "Ghi chú", "Ghi chú".into()),
            Page::Tasks => ("nav-tasks", "Công việc", "Công việc".into()),
        };
        Entry { page, id, label, hint }
    }

    fn go_to(&self, page: Page, cx: &Context<Self>) -> ClickHandler {
        Self::on_click(cx, move |view, _, cx| {
            if page == Page::Contacts && view.page() == page {
                view.back_to_messages(cx);
            } else {
                view.open_page(page, cx);
            }
        })
    }

    /// Handler that calls the people of the open conversation.
    pub(super) fn calls(is_video: bool, label: fn(bool, bool) -> &'static str, cx: &Context<Self>) -> ClickHandler {
        Self::on_click(cx, move |view, _, cx| view.call_open_chat(is_video, label, cx))
    }

    /// Call the people of the open conversation. `label` gives what the window says first, for the
    /// kind of the call and whether it is a group.
    pub(super) fn call_open_chat(
        &mut self,
        is_video: bool,
        label: fn(bool, bool) -> &'static str,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.data.selected().filter(|open| !open.id.is_empty()) else { return };
        let callee = Callee { id: open.id.clone(), name: open.name.clone(), is_video, is_group: open.is_group };
        self.call(callee, label(is_video, open.is_group), cx);
    }

    pub(super) fn call(&self, callee: Callee, label: &'static str, cx: &mut Context<Self>) {
        cx.emit(if self.stored_only {
            WorkspaceEvent::Warned(CALL_NEEDS_LOGIN.to_owned())
        } else {
            WorkspaceEvent::Call(callee, label)
        });
    }

    /// Name of the conversation with this id.
    pub(super) fn name_of(&self, id: &str) -> Option<String> {
        self.data.threads.iter().find(|thread| thread.id == id).map(|thread| thread.name.clone())
    }

    fn ask_for(cx: &Context<Self>, event: impl Fn() -> WorkspaceEvent + 'static) -> ClickHandler {
        Self::on_click(cx, move |_, _, cx| cx.emit(event()))
    }

    fn nav_icons(&self, columns: Columns, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pal = palette(cx);
        let mut pages = vec![Page::Messages, Page::Contacts, Page::Cloud];
        pages.extend(self.shows_feed(cx).then_some(Page::Feed));
        pages.extend([Page::Notes, Page::Tasks]);
        let overdue = self.overdue_tasks();
        let mut rows = vec![self.account_picture(window, cx)];
        for page in pages {
            let mut entry = self.entry(page, cx);
            match page {
                Page::Cloud => entry.hint = entry.label.into(),
                Page::Tasks => {
                    let late = if overdue.is_empty() { "0" } else { &overdue };
                    entry.hint = format!("Công việc và lịch hẹn · {late} quá hạn").into();
                }
                _ => {}
            }
            let selected = self.page() == page;
            let unread = if page == Page::Messages { self.data.total_unread() } else { 0 };
            let button = Press::new(entry.id, entry.hint.clone())
                .toggle(Role::Button, selected)
                .tooltip(Some(entry.hint.clone()))
                .radius(11.0)
                .on_click(Some(self.go_to(page, cx)))
                .render(window, cx)
                .size(pt(42.0))
                .mt(pt(if page == Page::Messages { 24.0 } else { 12.0 }))
                .justify_center()
                .map(|el| {
                    if selected {
                        let mark = div().absolute().left(pt(-6.0)).top(pt(11.0)).w(pt(3.5)).h(pt(20.0));
                        el.bg(pal.primary.opacity(0.18))
                            .text_color(pal.primary_hover)
                            .child(mark.rounded(pt(2.0)).bg(pal.primary))
                    } else {
                        el.text_color(pal.text_secondary).hover(|style| style.bg(pal.bg_hover))
                    }
                })
                .child(entry.icon(19.0))
                .when(unread > 0, |el| {
                    el.child(corner_pill(badge_count_label(unread, 99), 6.0, 7.0, pal.danger, pal.bg_app))
                })
                .when(page == Page::Tasks && !overdue.is_empty(), |el| {
                    el.child(corner_pill(overdue.clone(), 6.0, 7.0, pal.danger, pal.bg_app))
                });
            rows.push(button.into_any_element());
        }
        rows.push(div().flex_1().min_h(pt(12.0)).into_any_element());
        if columns.breakpoints.nav_can_expand {
            let open = Self::on_click(cx, |view, _, cx| view.collapse_nav(false, cx));
            let button = Self::nav_tool("nav-expand", "Mở rộng thanh điều hướng", 10.0, open, window, cx)
                .hover(|style| style.bg(pal.bg_hover).text_color(pal.primary_hover))
                .child(sidebar_icon(17.0));
            rows.push(button.into_any_element());
        }
        let mark = self.sync().mark();
        let ask = Self::ask_for(cx, || WorkspaceEvent::SyncMenu);
        let sync = Self::nav_tool("nav-sync", mark.hint, 11.0, ask, window, cx)
            .relative()
            .hover(|style| style.bg(pal.bg_hover).text_color(pal.primary_hover))
            .when(is_syncing(), |el| el.text_color(pal.primary_hover))
            .when(self.sync_open, |el| {
                let bar = div().absolute().left(pt(-6.0)).top(pt(10.0)).w(pt(3.5)).h(pt(20.0));
                let bar = bar.rounded(pt(2.0)).bg(pal.primary);
                el.bg(pal.primary.opacity(0.18)).text_color(pal.primary_hover).child(bar)
            })
            .children(mark.percent.map(|percent| {
                let place = div().absolute().left(pt(2.0)).top(pt(2.0)).size(pt(36.0));
                place.child(progress_ring(percent.max(5), 36.0, pal.primary, pal.border))
            }))
            .child(icon(lucide::REFRESH, 17.0))
            .children(mark.dot.map(|tone| dot_at(31.5, 8.5, 3.5, tone_color(tone, cx))));
        let updates = self.updates.read(cx);
        let (newer, hint) = (updates.newer().is_some(), updates.settings_hint(false));
        let settings = Self::nav_tool(
            "nav-settings",
            hint,
            10.0,
            Self::on_click(cx, |_, _, cx| cx.emit(WorkspaceEvent::Settings)),
            window,
            cx,
        )
        .hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
        .when(self.settings_open, |el| el.bg(pal.bg_selected).text_color(pal.primary))
        .child(icon(lucide::SETTINGS, 17.5))
        .when(newer, |el| el.child(dot_at(32.0, 8.0, 4.2, pal.accent_online)));
        rows.extend([sync.into_any_element(), settings.into_any_element()]);
        rows
    }

    /// Button at the foot of the rail.
    fn nav_tool(
        id: &'static str,
        hint: impl Into<SharedString>,
        radius: f32,
        on_click: ClickHandler,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let hint = hint.into();
        Press::new(id, hint.clone())
            .tooltip(Some(hint))
            .radius(radius)
            .on_click(Some(on_click))
            .render(window, cx)
            .size(pt(40.0))
            .mt(pt(12.0))
            .justify_center()
            .text_color(palette(cx).text_secondary)
    }

    /// Name of the account, or what stands for it.
    fn account_name(&self) -> &str {
        if self.account.name.is_empty() {
            "Người dùng Zalo"
        } else {
            &self.account.name
        }
    }

    fn account_picture(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let known = Some(self.account.name.as_str()).filter(|name| !name.is_empty());
        let hint = format!("{} (Đang trực tuyến — Bấm để mở menu tài khoản)", known.unwrap_or("Tài khoản Zalo"));
        let online = self.settings.read(cx).show_online_status;
        let picture = photo(self.account_name(), false, self.account.avatar.as_deref(), 40.0, cx);
        let ring = div().absolute().left(pt(-2.0)).top(pt(-2.0)).size(pt(44.0)).rounded(pt(22.0));
        Press::new("nav-account", hint.clone())
            .tooltip(Some(hint.into()))
            .radius(20.0)
            .on_click(Some(Self::ask_for(cx, || WorkspaceEvent::AccountMenu)))
            .render(window, cx)
            .group("nav-account")
            .size(pt(40.0))
            .child(picture)
            .child(ring.group_hover("nav-account", |ring| ring.border(pt(2.0)).border_color(pal.primary_hover)))
            .when(online, |el| {
                el.child(dot_at(36.0, 36.0, 6.5, pal.bg_app)).child(dot_at(36.0, 36.0, 4.5, pal.accent_online))
            })
            .into_any_element()
    }

    fn nav_rows(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pal = palette(cx);
        let feed = self.shows_feed(cx);
        let own = [Page::Notes, Page::Tasks];
        let mut top = vec![Page::Messages, Page::Cloud];
        let mut more = vec![Page::Contacts];
        if feed {
            more.push(Page::Feed);
        }
        if feed { &mut more } else { &mut top }.extend(own);

        let close = Self::on_click(cx, |view, _, cx| view.collapse_nav(true, cx));
        let hint = "Thu gọn thanh điều hướng";
        let collapse = Press::new("nav-collapse", hint)
            .tooltip(Some(hint.into()))
            .radius(5.0)
            .on_click(Some(close))
            .render(window, cx)
            .absolute()
            .right(pt(1.0))
            .top(pt(4.0))
            .w(pt(24.0))
            .h(pt(22.0))
            .justify_center()
            .text_color(pal.text_muted)
            .hover(|style| style.bg(pal.text_primary.opacity(0.07)).text_color(pal.primary_hover))
            .child(sidebar_icon(14.0));
        let mut rows = vec![self.account_row(window, cx)];
        rows.push(Self::nav_heading("Tin nhắn", cx).mt(pt(7.0)).child(collapse).into_any_element());
        rows.extend(top.into_iter().map(|page| self.nav_row(page, window, cx)));
        rows.push(Self::nav_heading("Khám phá", cx).into_any_element());
        rows.extend(more.into_iter().map(|page| self.nav_row(page, window, cx)));
        let line = div().flex_none().h(pt(1.0)).my(pt(4.0)).bg(pal.border);
        rows.push(div().flex_1().min_h(pt(8.0)).into_any_element());
        rows.push(line.into_any_element());
        let mark = self.sync().mark();
        let sync = Self::source_row(
            "nav-sync",
            mark.hint.into(),
            Some(self.sync_open),
            Self::ask_for(cx, || WorkspaceEvent::SyncMenu),
            window,
            cx,
        );
        let dot =
            mark.dot.map(|tone| div().flex_none().mr(pt(0.5)).size(pt(7.0)).rounded(pt(3.5)).bg(tone_color(tone, cx)));
        let sync = Self::fill_row(sync, icon(lucide::REFRESH, 16.0), mark.label, "", self.sync_open, cx).children(dot);
        rows.push(sync.into_any_element());
        let updates = self.updates.read(cx);
        let (newer, hint) = (updates.newer().is_some(), updates.settings_hint(true));
        let settings = Self::source_row(
            "nav-settings",
            hint.into(),
            Some(self.settings_open),
            Self::on_click(cx, |_, _, cx| cx.emit(WorkspaceEvent::Settings)),
            window,
            cx,
        );
        let news = if newer { "Mới" } else { "" };
        let gear = icon(lucide::SETTINGS, 16.0);
        rows.push(Self::fill_row(settings, gear, "Cài đặt", news, self.settings_open, cx).into_any_element());
        rows
    }

    fn account_row(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let hint = "Bấm để mở menu tài khoản";
        let online = self.settings.read(cx).show_online_status;
        let picture = photo(self.account_name(), false, self.account.avatar.as_deref(), 32.0, cx);
        let status = div()
            .absolute()
            .left(pt(46.0))
            .top(pt(24.0))
            .flex()
            .items_center()
            .role_text(TextRole::Caption)
            .text_color(pal.text_muted)
            .when(online, |el| el.child(div().size(pt(7.0)).mr(pt(4.0)).rounded(pt(3.5)).bg(pal.accent_online)))
            .child(if online { "Đang hoạt động" } else { "Tài khoản Zalo" });
        let name = div().absolute().left(pt(46.0)).right(pt(2.0)).bottom(pt(24.0)).truncate();
        Press::new("nav-account", hint)
            .tooltip(Some(hint.into()))
            .radius(8.0)
            .on_click(Some(Self::ask_for(cx, || WorkspaceEvent::AccountMenu)))
            .render(window, cx)
            .w_full()
            .h(pt(46.0))
            .pl(pt(6.0))
            .hover(|style| style.bg(pal.text_primary.opacity(0.06)))
            .child(picture)
            .child(name.role_text(TextRole::Body).strong().text_color(pal.text_primary).child(self.account_name().to_owned()))
            .child(status)
            .into_any_element()
    }

    fn nav_heading(text: &'static str, cx: &Context<Self>) -> Div {
        div()
            .relative()
            .flex()
            .flex_none()
            .items_end()
            .h(pt(26.0))
            .mt(pt(1.0))
            .pl(pt(8.0))
            .pb(pt(6.0))
            .role_text(TextRole::Caption)
            .text_color(palette(cx).text_muted)
            .child(text)
    }

    fn nav_row(&self, page: Page, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let entry = self.entry(page, cx);
        let selected = self.page() == page;
        let count = match (page, self.data.total_unread()) {
            (Page::Messages, unread) if unread > 0 => badge_count_label(unread, 999),
            (Page::Tasks, _) => self.overdue_tasks(),
            _ => String::new(),
        };
        let row = Self::source_row(entry.id, entry.hint.clone(), Some(selected), self.go_to(page, cx), window, cx);
        Self::fill_row(row, entry.icon(16.0), entry.label, &count, selected, cx).into_any_element()
    }

    /// Row without its content; `selected` is `None` for a command.
    fn source_row(
        id: &'static str,
        hint: SharedString,
        selected: Option<bool>,
        on_click: ClickHandler,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let pal = palette(cx);
        let press = Press::new(id, hint.clone()).tooltip(Some(hint)).radius(15.0).on_click(Some(on_click));
        let press = match selected {
            Some(selected) => press.toggle(Role::Button, selected),
            None => press,
        };
        press.render(window, cx).w_full().h(pt(30.0)).mt(pt(1.0)).pl(pt(9.0)).pr(pt(8.0)).map(|el| {
            if selected == Some(true) {
                el.bg(pal.bg_selected).text_color(pal.primary_text)
            } else {
                el.text_color(pal.text_secondary).hover(|style| style.bg(pal.text_primary.opacity(0.05)))
            }
        })
    }

    fn fill_row(
        row: Stateful<Div>,
        icon: Div,
        label: impl Into<SharedString>,
        count: &str,
        selected: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let pal = palette(cx);
        let (ink, count_ink) = if selected { (pal.primary_text, pal.primary_text) } else { (pal.text_primary, pal.text_muted) };
        let text = div().flex_1().min_w_0().ml(pt(9.0)).truncate().role_text(TextRole::Body);
        row.when(selected, |el| el.strong())
            .child(icon)
            .child(text.text_color(ink).child(label.into()))
            .when(!count.is_empty(), |el| {
                let count = div().flex_none().ml(pt(8.0)).role_text(TextRole::Caption).child(count.to_owned());
                el.child(count.text_color(count_ink))
            })
    }
}
