//! "Quản lý nhóm", the menu of a member and "Nhóm chung" in the panel with the details of a
//! conversation, and the question before a change that is hard to take back.

use std::collections::HashSet;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, ClipboardItem, Context, Div, Entity, EventEmitter, FocusHandle, Hsla,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString, Styled, Subscription, WeakEntity, Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::composer::hand_over;
use super::incoming::Changed;
use super::info_panel::{
    gap, head_bar, head_tool, lead, plain, section, BELOW_HEAD, LEAD, LEAD_GAP, MEMBER_ROW, TALL_ROW,
};
use super::message_ops::MessageAsk;
use super::message_windows::WindowClosed;
use super::thread_removal::ThreadAsk;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::attachments::pick_single_image;
use crate::app_core::model::group_admin::{
    self as model, member_acts, rank_of, switch_row, GroupDesk, GroupQuestion, MemberAct, Rosters,
};
use crate::app_core::model::inbox::is_hidden_locked;
use crate::app_core::model::profile_sheet::{LeaderBadge, ProfileSheet};
use crate::app_core::model::thread_info::{self as info, InfoPage, Section};
use crate::app_core::worker::WorkerCmd;
use crate::chat::SidebarMember;
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::button::TextButton;
use crate::gpui_ui::components::context_menu::{context_menu, menu_button, MenuRow};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::menu::{menu_divider, MenuItem};
use crate::gpui_ui::components::paint::{spinner, SPINNER};
use crate::gpui_ui::components::popup::Close;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::toggle::Toggle;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, view_size};
use crate::group_admin::{GroupAct, GroupAdmin, Person, Rank, Roster, Switch};
use crate::login::unix_now;
use crate::text_norm::nfc;
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

const WRITE: &str = "Nhắn tin riêng";
const PROFILE: &str = "Xem trang cá nhân";
const MENU_WIDTH: f32 = 214.0;

/// What this frontend keeps of the groups.
#[derive(Default)]
pub(super) struct GroupAdminState {
    pub desk: GroupDesk,
    pub rosters: Rosters,
    /// A file dialog for the picture of a group is open.
    picking: bool,
    /// Groups read for the menu of "+". The user is not told when that fails.
    aside: HashSet<String>,
}

impl Workspace {
    pub fn group_desk(&self) -> &GroupDesk {
        &self.group_admin.desk
    }

    /// What the user may do in the group `id`, as far as is known.
    pub(super) fn own_rank(&self, id: &str) -> Rank {
        if let Some(group) = self.group_admin.desk.get(id) {
            return group.rank(&self.account.uin);
        }
        let members = self.thread(id).map(|group| info::members(&self.data, group)).unwrap_or_default();
        members.iter().find(|member| member.id == self.account.uin).map(rank_of).unwrap_or_default()
    }

    /// Fill the panel with the page that manages the open group.
    pub fn manage_group(&mut self, cx: &mut Context<Self>) {
        let Some((id, true)) = self.open_chat() else { return };
        self.info.model.go_to(&id, InfoPage::Manage);
        self.info.page_scroll = Default::default();
        self.read_group(&id, cx);
        cx.notify();
    }

    /// Learn what members may do in the group `id`, once.
    pub(super) fn know_group(&mut self, id: &str, cx: &mut Context<Self>) {
        let desk = &self.group_admin.desk;
        if desk.get(id).is_none() && !desk.is_reading(id) && !desk.could_not_read(id) {
            self.group_admin.aside.insert(id.to_owned());
            self.read_group(id, cx);
        }
    }

    fn read_group(&mut self, id: &str, cx: &mut Context<Self>) {
        self.know_members(id);
        if self.stored_only || !self.group_admin.desk.start_reading(id) {
            return;
        }
        let ask = WorkerCmd::ReadGroup { origin: self.stamp(), group_id: id.to_owned() };
        if !hand_over(ask) {
            self.group_read(id, Err(model::NOT_SENT.to_owned()), cx);
        }
    }

    pub(super) fn group_read(
        &mut self,
        id: &str,
        result: Result<GroupAdmin, String>,
        cx: &mut Context<Self>,
    ) -> Changed {
        let picture = result.as_ref().ok().and_then(|group| group.avatar.clone());
        let is_aside = self.group_admin.aside.remove(id);
        if let Some(told) = self.group_admin.desk.read(id, result).filter(|_| !is_aside) {
            cx.emit(WorkspaceEvent::Failed(told));
        }
        cx.notify();
        let thread = self.data.threads.iter_mut().find(|thread| thread.id == id);
        match (thread, picture) {
            (Some(thread), Some(picture)) if thread.avatar.as_ref() != Some(&picture) => {
                thread.avatar = Some(picture);
                self.refresh(cx);
                Changed::One(id.to_owned())
            }
            _ => Changed::Nothing,
        }
    }

    /// Somebody else may have changed the group: read again what is on screen of it.
    pub(super) fn group_moved(&mut self, id: &str, cx: &mut Context<Self>) {
        self.group_admin.rosters.outdated();
        if self.info.model.open && matches!(self.info.model.page_of(id), Some(InfoPage::Manage | InfoPage::Blocked)) {
            self.read_group(id, cx);
        }
    }

    /// Make `act`, after a question when it is hard to take back. `person` is whom it is about.
    pub fn ask_group(&mut self, id: &str, act: GroupAct, person: &str, cx: &mut Context<Self>) {
        if !self.can_change_threads(cx) || !self.group_admin.desk.can_ask(id, &act) {
            return;
        }
        let Some(group) = self.thread(id).filter(|thread| thread.is_group) else { return };
        let count = info::members(&self.data, group).len();
        match GroupQuestion::before(&act, id, &group.name, person, count) {
            Some(question) => cx.emit(WorkspaceEvent::AskThread(ThreadAsk::Group(question))),
            None => self.change_group(id, act, cx),
        }
    }

    fn change_group(&mut self, id: &str, act: GroupAct, cx: &mut Context<Self>) {
        if !self.can_change_threads(cx) || !self.group_admin.desk.can_ask(id, &act) {
            return;
        }
        self.group_admin.desk.asked(id, act.clone());
        let ask = WorkerCmd::ChangeGroup { origin: self.stamp(), group_id: id.to_owned(), act: act.clone() };
        if !hand_over(ask) {
            self.group_changed(id, &act, Err(model::NOT_SENT.to_owned()), cx);
        }
        cx.notify();
    }

    pub(super) fn group_changed(
        &mut self,
        id: &str,
        act: &GroupAct,
        result: Result<(), String>,
        cx: &mut Context<Self>,
    ) -> Changed {
        self.group_admin.desk.answered(id, act, result.is_ok());
        cx.notify();
        if let Err(why) = result {
            cx.emit(WorkspaceEvent::Failed(format!("{}: {why}", model::failed(act))));
            return Changed::Nothing;
        }
        if let Some(told) = model::done(act) {
            cx.emit(WorkspaceEvent::Told(told.to_owned()));
        }
        if *act == GroupAct::Disband {
            return self.group_gone(id, cx);
        }
        if model::changes_members(act) {
            self.group_admin.rosters.outdated();
            self.ask_members_again(id);
        }
        self.read_group(id, cx);
        Changed::Nothing
    }

    /// Choose a picture for the group `id`.
    fn pick_group_picture(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.group_admin.picking || !self.can_change_threads(cx) {
            return;
        }
        self.group_admin.picking = true;
        let (origin, id) = (self.stamp(), id.to_owned());
        let picked = cx.background_spawn(async { pick_single_image() });
        cx.spawn(async move |view, cx| {
            let picked = picked.await;
            let _ = view.update(cx, |view, cx| {
                view.group_admin.picking = false;
                if let Some(path) = picked.filter(|_| view.stamp() == origin) {
                    view.change_group(&id, GroupAct::Picture(path), cx);
                }
            });
        })
        .detach();
    }

    fn turn_group_page(&mut self, id: &str, page: InfoPage, cx: &mut Context<Self>) {
        self.info.model.go_to(id, page);
        self.info.page_scroll = Default::default();
        cx.notify();
    }

    /// Bar over a page of the group.
    pub(super) fn group_page_head(
        &self,
        id: &str,
        title: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        const AGAIN: &str = "Tải lại thông tin nhóm";
        let pal = palette(cx);
        let back = Self::on_click(cx, |view, _, cx| {
            view.info.model.go_back();
            cx.notify();
        });
        let back = head_tool("group-page-back", "Quay lại", (lucide::CHEVRON_LEFT, 17.0), back, window, cx);
        let of = id.to_owned();
        let again = Self::on_click(cx, move |view, _, cx| {
            view.read_group(&of, cx);
            cx.notify();
        });
        let again = if self.group_admin.desk.is_reading(id) {
            div().flex().items_center().justify_center().size(pt(24.0)).child(spinner(
                "group-page-reads",
                SPINNER,
                pal.text_primary,
            ))
        } else {
            div().child(head_tool("group-page-again", AGAIN, (lucide::REFRESH, 13.0), again, window, cx))
        };
        let title = plain(TextRole::Title, pal.text_primary, title).flex_1().text_center();
        head_bar(&pal).child(back).child(title).child(again)
    }

    /// A row with an icon that does something.
    fn group_row(
        &self,
        (key, glyph, text): (&'static str, &'static str, &'static str),
        ink: Option<Hsla>,
        end: Option<AnyElement>,
        act: ClickHandler,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = palette(cx);
        let row = self.info_row(key, text, act, window, cx).gap(pt(LEAD_GAP)).min_h(pt(TALL_ROW));
        row.child(lead(glyph).text_color(ink.unwrap_or(pal.text_secondary)))
            .child(plain(TextRole::Body, ink.unwrap_or(pal.text_primary), text).flex_1())
            .children(end)
            .into_any_element()
    }

    pub(super) fn manage_page(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pal = palette(cx);
        let own = self.own_rank(id);
        let leads = own != Rank::Member;
        let desk = &self.group_admin.desk;
        let group = desk.get(id);
        let chevron = || icon(lucide::CHEVRON_RIGHT, 14.0).text_color(pal.text_secondary).into_any_element();
        let mut parts = Vec::new();

        if leads || group.is_some() && !desk.shows_on(id, Switch::LeadersRename) {
            let of = id.to_owned();
            let changing = !desk.can_ask(id, &GroupAct::Picture(Default::default()));
            let end = if changing {
                spinner("group-picture-sends", SPINNER, pal.text_primary).into_any_element()
            } else {
                chevron()
            };
            let act = Self::on_click(cx, move |view, _, cx| view.pick_group_picture(&of, cx));
            let picture = ("group-picture", lucide::IMAGE, "Đổi ảnh nhóm");
            let picture = self.group_row(picture, None, Some(end), act, window, cx);
            let act = Self::on_click(cx, |view, window, cx| {
                view.info.model.go_back();
                view.info.scroll.scroll_to_item(0);
                if view.info.model.renaming.is_none() {
                    view.toggle_renaming(window, cx);
                }
                cx.notify();
            });
            let name = ("group-name", lucide::PENCIL, "Đổi tên nhóm");
            let name = self.group_row(name, None, Some(chevron()), act, window, cx);
            parts.push(section().gap(pt(4.0)).child(picture).child(name).into_any_element());
            parts.push(gap(&pal).into_any_element());
        }

        let approves = desk.shows_on(id, Switch::Approval);
        let waiting = group.and_then(|group| group.waiting.as_ref()).filter(|all| approves || !all.is_empty());
        if let Some(waiting) = waiting {
            parts.push(self.waiting_section(id, waiting, window, cx).into_any_element());
            parts.push(gap(&pal).into_any_element());
        }
        if let Some(link) = group.and_then(|group| group.link.clone()).filter(|link| leads || !link.is_empty()) {
            parts.push(self.link_section(id, &link, leads, cx).into_any_element());
            parts.push(gap(&pal).into_any_element());
        }
        parts.push(self.settings_section(id, group, leads, cx).into_any_element());
        parts.push(gap(&pal).into_any_element());

        let mut last = section().gap(pt(4.0));
        if let Some(blocked) = group.and_then(|group| group.blocked.as_ref()) {
            let count = plain(TextRole::Label, pal.text_secondary, blocked.len().to_string());
            let end = div().flex().items_center().gap(pt(8.0)).child(count).child(chevron()).into_any_element();
            let of = id.to_owned();
            let act = Self::on_click(cx, move |view, _, cx| view.turn_group_page(&of, InfoPage::Blocked, cx));
            last = last.child(self.group_row(
                ("group-blocked", lucide::BAN, model::BLOCKED),
                None,
                Some(end),
                act,
                window,
                cx,
            ));
        }
        let of = id.to_owned();
        let act = Self::on_click(cx, move |view, _, cx| view.ask_to_leave(&of, cx));
        let red = Some(pal.danger_text);
        last = last.child(self.group_row(("group-leave", lucide::LOG_OUT, "Rời nhóm"), red, None, act, window, cx));
        if own == Rank::Owner {
            let of = id.to_owned();
            let act = Self::on_click(cx, move |view, _, cx| view.ask_group(&of, GroupAct::Disband, "", cx));
            let row = ("group-disband", lucide::TRASH_2, "Giải tán nhóm");
            last = last.child(self.group_row(row, red, None, act, window, cx));
        }
        parts.push(last.into_any_element());
        parts
    }

    /// Picture and name of somebody, with room for buttons after them.
    fn person_row(person: &Person, cx: &mut App) -> Div {
        let name = nfc(&person.name).into_owned();
        div()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(pt(MEMBER_ROW))
            .gap(pt(LEAD_GAP))
            .child(photo(&name, false, person.avatar.as_deref(), LEAD, cx))
            .child(plain(TextRole::Body, palette(cx).text_primary, name).flex_1().min_w_0().truncate())
    }

    fn waiting_section(&self, id: &str, waiting: &[Person], window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let head = self.info_section_head(id, Section::Waiting, true, Some(waiting.len().to_string()), window, cx);
        let part = section().child(head);
        if !self.info.model.is_open(id, Section::Waiting) {
            return part;
        }
        if waiting.is_empty() {
            return part.child(plain(TextRole::Caption, pal.text_muted, model::NOBODY_WAITS).mt(pt(BELOW_HEAD)));
        }
        let rows = waiting.iter().map(|person| {
            let answer = |approve| GroupAct::Review { id: person.id.clone(), approve };
            let is_free = self.group_admin.desk.can_ask(id, &answer(true));
            let button = |button: FormButton, approve: bool, cx: &mut Context<Self>| {
                let (of, act) = (id.to_owned(), answer(approve));
                let button = button.role(TextRole::Label).height(30.0).enabled(is_free);
                button.on_click(cx.listener(move |view, _, _, cx| view.ask_group(&of, act.clone(), "", cx)))
            };
            let key = |what: &str| SharedString::from(format!("group-{what}-{}", person.id));
            let no = button(FormButton::raised(key("refuse"), "Từ chối"), false, cx);
            let yes = button(FormButton::primary(key("approve"), "Duyệt", true), true, cx);
            Self::person_row(person, cx).gap(pt(8.0)).child(no).child(yes)
        });
        let rows: Vec<_> = rows.collect();
        part.child(div().h(pt(4.0))).children(rows)
    }

    fn link_section(&self, id: &str, link: &str, leads: bool, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let is_on = !link.is_empty();
        let is_free = self.group_admin.desk.can_ask(id, &GroupAct::NewLink);
        let of = id.to_owned();
        let view = cx.weak_entity();
        let switch = leads.then(|| {
            let switch = Toggle::switch("group-link", model::LINK, is_on, move |on, _, cx| {
                let act = if on { GroupAct::NewLink } else { GroupAct::EndLink };
                let _ = view.update(cx, |view, cx| view.ask_group(&of, act, "", cx));
            });
            switch.enabled(is_free)
        });
        let shown = link.trim_start_matches("https://").trim_start_matches("http://");
        let words = div().flex().flex_col().flex_1().min_w_0();
        let words = words.child(plain(TextRole::Body, pal.text_primary, model::LINK));
        let words =
            words.when(is_on, |el| el.child(plain(TextRole::Caption, pal.text_secondary, shown.to_owned()).truncate()));
        let row = div().flex().items_center().w_full().gap(pt(LEAD_GAP)).min_h(pt(TALL_ROW));
        let row = row.child(lead(lucide::LINK).text_color(pal.text_secondary)).child(words).children(switch);
        let buttons = is_on.then(|| {
            let copied = link.to_owned();
            let copy = FormButton::raised("group-link-copy", "Sao chép").role(TextRole::Label).height(30.0);
            let copy = copy.on_click(cx.listener(move |_, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                cx.emit(WorkspaceEvent::Told(model::LINK_COPIED.to_owned()));
            }));
            let of = id.to_owned();
            let renew = leads.then(|| {
                let renew = FormButton::raised("group-link-new", "Đổi link mới").role(TextRole::Label).height(30.0);
                renew.enabled(is_free).on_click(cx.listener(move |_, _, _, cx| {
                    let question = GroupQuestion::before_new_link(&of);
                    cx.emit(WorkspaceEvent::AskThread(ThreadAsk::Group(question)));
                }))
            });
            div().flex().gap(pt(8.0)).pl(pt(LEAD + LEAD_GAP)).pt(pt(6.0)).child(copy).children(renew)
        });
        section().child(row).children(buttons)
    }

    fn settings_section(&self, id: &str, group: Option<&GroupAdmin>, leads: bool, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let desk = &self.group_admin.desk;
        let Some(now) = group.and_then(|group| group.settings.clone()) else {
            let part = section();
            if desk.is_reading(id) {
                let turning = spinner("group-settings-load", SPINNER, pal.text_primary);
                let words = plain(TextRole::Caption, pal.text_muted, "Đang tải cài đặt nhóm…");
                return part.child(div().flex().items_center().gap(pt(8.0)).child(turning).child(words));
            }
            let of = id.to_owned();
            let again = TextButton::new("group-settings-again", None, "Thử lại");
            let again = again.on_click(cx.listener(move |view, _, _, cx| {
                view.read_group(&of, cx);
                cx.notify();
            }));
            return part.child(plain(TextRole::Caption, pal.text_muted, model::NOT_READ)).child(again);
        };
        let probe = GroupAct::Set { switch: Switch::Approval, on: true, now: now.clone() };
        let is_free = leads && desk.can_ask(id, &probe);
        let rows = Switch::ALL.into_iter().map(|switch| {
            let (glyph, text) = switch_row(switch);
            let (view, of, now) = (cx.weak_entity(), id.to_owned(), now.clone());
            let key = SharedString::from(format!("group-setting-{switch:?}"));
            let toggle = Toggle::switch(key, text, desk.shows_on(id, switch), move |on, _, cx| {
                let act = GroupAct::Set { switch, on, now: now.clone() };
                let _ = view.update(cx, |view, cx| view.ask_group(&of, act, "", cx));
            });
            let words = div().flex_1().min_w_0().role_text(TextRole::Body).text_color(pal.text_primary).child(text);
            let row = div().flex().items_center().w_full().gap(pt(LEAD_GAP)).min_h(pt(TALL_ROW));
            row.child(lead(glyph).text_color(pal.text_secondary)).child(words).child(toggle.enabled(is_free))
        });
        let rows: Vec<_> = rows.collect();
        let why = (!leads).then(|| {
            let words = div().role_text(TextRole::Caption).text_color(pal.text_muted).child(model::ONLY_LEADERS);
            words.pb(pt(BELOW_HEAD))
        });
        section().gap(pt(4.0)).children(why).children(rows)
    }

    pub(super) fn blocked_page(&self, id: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let blocked = self.group_admin.desk.get(id).and_then(|group| group.blocked.clone()).unwrap_or_default();
        if blocked.is_empty() {
            let none = plain(TextRole::Label, palette(cx).text_muted, model::NOBODY_BLOCKED);
            return vec![section().child(none).into_any_element()];
        }
        let rows = blocked.iter().map(|person| {
            let (of, act) = (id.to_owned(), GroupAct::Unblock(person.id.clone()));
            let free = FormButton::raised(SharedString::from(format!("group-unblock-{}", person.id)), "Bỏ chặn");
            let free = free.role(TextRole::Label).height(30.0).enabled(self.group_admin.desk.can_ask(id, &act));
            let free = free.on_click(cx.listener(move |view, _, _, cx| view.ask_group(&of, act.clone(), "", cx)));
            Self::person_row(person, cx).child(free)
        });
        let rows: Vec<_> = rows.collect();
        vec![section().children(rows).into_any_element()]
    }

    /// Show who `member` is: their page, or a card with what is known while "Nhật ký" is off.
    fn show_member(&mut self, member: &SidebarMember, cx: &mut Context<Self>) {
        if self.open_profile(&member.id, cx) {
            return;
        }
        let Some((thread_id, in_group)) = self.open_chat() else { return };
        let (role_label, badge) = match rank_of(member) {
            Rank::Owner => ("Trưởng nhóm", Some(LeaderBadge::Creator)),
            Rank::Deputy => ("Phó nhóm", Some(LeaderBadge::Deputy)),
            Rank::Member => ("", None),
        };
        let sheet = ProfileSheet {
            uid: member.id.clone(),
            name: member.name.clone(),
            saved_name: self.chat.members.saved(&member.id).map(str::to_owned),
            avatar: member.avatar.clone(),
            role_label,
            badge,
            thread_id,
            in_group,
        };
        cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Person(Box::new(sheet))));
    }

    /// Rows of the menu of `member`.
    fn member_menu(
        (view, group_id, member, acts): &(WeakEntity<Self>, String, SidebarMember, &'static [MemberAct]),
        close: &Close,
        cx: &App,
    ) -> Vec<MenuRow> {
        type Run = Rc<dyn Fn(&mut Workspace, &mut Context<Workspace>)>;
        let row = |key: &'static str, glyph: &'static str, text: &'static str, run: Run| {
            let (view, close) = (view.clone(), close.clone());
            MenuItem::context(key, text).icon(glyph).on_click(move |_, window: &mut Window, cx: &mut App| {
                close(window, cx);
                let _ = view.update(cx, |view, cx| run(view, cx));
            })
        };
        let of = member.clone();
        let write =
            row("member-write", lucide::MESSAGE_CIRCLE, WRITE, Rc::new(move |view, cx| view.chat_with(&of, cx)));
        let of = member.clone();
        let who = row("member-profile", lucide::USER, PROFILE, Rc::new(move |view, cx| view.show_member(&of, cx)));
        let mut rows = vec![MenuRow::from(write), MenuRow::from(who)];
        let mut was_danger = true;
        for act in acts.iter().copied() {
            if was_danger != act.is_danger() {
                rows.push(MenuRow::from(menu_divider(cx)));
                was_danger = act.is_danger();
            }
            let (of, id, name) = (group_id.clone(), member.id.clone(), member.name.clone());
            let run: Run = Rc::new(move |view, cx| view.ask_group(&of, act.on(&id), &name, cx));
            let item = row(act.label(), act.glyph(), act.label(), run);
            rows.push(MenuRow::from(if act.is_danger() { item.danger() } else { item }));
        }
        rows
    }

    /// The row of a member: a click on the name shows who it is, the button that comes with the
    /// pointer writes to them. `with_menu` is whether the row has a button for its menu, which a
    /// right click opens too.
    pub(super) fn info_member(
        &self,
        member: &SidebarMember,
        with_menu: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        const GROUP: &str = "info-member";
        let pal = palette(cx);
        let name = nfc(&member.name).into_owned();
        let role = info::role_name(member)
            .map(|(role, owner)| plain(TextRole::Caption, if owner { pal.warning } else { pal.primary_hover }, role));
        let words = div().flex().flex_col().flex_1().min_w_0();
        let words = words.child(plain(TextRole::Body, pal.text_primary, name.clone()).truncate()).children(role);
        let of = member.clone();
        let show = Self::on_click(cx, move |view, _, cx| view.show_member(&of, cx));
        let who = Press::new(SharedString::from(format!("info-who-{}", member.id)), name.clone())
            .radius(6.0)
            .tooltip(Some(PROFILE.into()))
            .on_click(Some(show))
            .render(window, cx)
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(pt(LEAD_GAP))
            .child(photo(&name, false, member.avatar.as_deref(), LEAD, cx))
            .child(words);
        let is_me = member.id == self.account.uin;
        let write = (!is_me).then(|| {
            let of = member.clone();
            let write = Self::on_click(cx, move |view, _, cx| view.chat_with(&of, cx));
            let write = Press::new(SharedString::from(format!("info-write-{}", member.id)), WRITE)
                .radius(6.0)
                .tooltip(Some(WRITE.into()))
                .on_click(Some(write))
                .render(window, cx);
            write
                .size(pt(28.0))
                .justify_center()
                .text_color(pal.text_secondary)
                .opacity(0.0)
                .group_hover(GROUP, |style| style.opacity(1.0))
                .focus(|style| style.opacity(1.0))
                .hover(|style| style.text_color(pal.text_primary).bg(pal.bg_elevated))
                .child(icon(lucide::MESSAGE_CIRCLE, 15.0))
        });
        let group_id = self.data.selected().map(|thread| thread.id.clone()).unwrap_or_default();
        let acts = if is_me { &[][..] } else { member_acts(self.own_rank(&group_id), member) };
        let about = Rc::new((cx.weak_entity(), group_id, member.clone(), acts));
        let more = (with_menu && !acts.is_empty()).then(|| {
            const MORE: &str = "Quản lý thành viên";
            let about = about.clone();
            let key = SharedString::from(format!("info-more-{}", member.id));
            let button = move |click: ClickHandler, is_open: bool, window: &mut Window, cx: &mut App| {
                let pal = palette(cx);
                let button = Press::new("more", MORE).radius(6.0).tooltip(Some(MORE.into())).on_click(Some(click));
                let button = button.render(window, cx).size(pt(28.0)).justify_center().text_color(pal.text_secondary);
                let button = button.when(is_open, |el| el.bg(pal.bg_elevated));
                let button = button.hover(|style| style.text_color(pal.text_primary).bg(pal.bg_elevated));
                button.child(icon(lucide::ELLIPSIS, 16.0)).into_any_element()
            };
            menu_button(key, MENU_WIDTH, button, move |close, _, cx| Self::member_menu(&about, close, cx))
        });
        let glow = div().absolute().left(pt(-6.0)).right(pt(-6.0)).top_0().bottom_0().rounded(pt(8.0));
        let row = div()
            .group(GROUP)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(pt(MEMBER_ROW))
            .w_full()
            .gap(pt(4.0))
            .child(glow.group_hover(GROUP, |style| style.bg(pal.bg_hover)))
            .child(who)
            .children(write)
            .children(more);
        if is_me {
            return div().flex_none().w_full().child(row);
        }
        let key = SharedString::from(format!("info-menu-{}", member.id));
        let menu = context_menu(key, MENU_WIDTH, row, move |close, _, cx| Self::member_menu(&about, close, cx));
        div().flex_none().w_full().child(menu)
    }

    /// The groups that the user and the person of the open conversation `id` are both in.
    pub(super) fn info_common(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let is_open = self.info.model.is_open(id, Section::Common);
        if is_open && !self.stored_only {
            if let Some(group_ids) = self.group_admin.rosters.wanted(&self.data, unix_now()) {
                if !hand_over(WorkerCmd::ReadRosters { origin: self.stamp(), group_ids }) {
                    self.group_admin.rosters.came(Err(model::NOT_SENT.to_owned()));
                }
            }
        }
        let settings = self.settings.read(cx);
        let hides = |group: &str| {
            self.thread(group)
                .is_none_or(|thread| is_hidden_locked(settings, &self.unlocked, &thread.id, thread.presentation.hidden))
        };
        let rosters = &self.group_admin.rosters;
        let common: Vec<Roster> = rosters.shared_with(id, hides).into_iter().cloned().collect();
        let (is_reading, failed) = (rosters.is_reading(), rosters.failed);
        let count = (!common.is_empty()).then(|| common.len().to_string());
        let part = section().child(self.info_section_head(id, Section::Common, false, count, window, cx));
        if !is_open {
            return part;
        }
        if common.is_empty() && is_reading {
            let turning = spinner("info-common-loading", SPINNER, pal.text_primary);
            let words = plain(TextRole::Caption, pal.text_muted, "Đang tìm nhóm chung…");
            let row = div().flex().items_center().gap(pt(8.0)).mt(pt(BELOW_HEAD)).child(turning).child(words);
            return part.child(row);
        }
        if common.is_empty() && failed {
            let again =
                TextButton::new("info-common-again", None, "Thử lại").on_click(cx.listener(|view, _, _, cx| {
                    view.group_admin.rosters.outdated();
                    cx.notify();
                }));
            let words = plain(TextRole::Caption, pal.text_muted, model::NOT_COMMON);
            return part.child(div().flex().items_center().gap(pt(8.0)).mt(pt(BELOW_HEAD)).child(words).child(again));
        }
        if common.is_empty() {
            let known = if self.stored_only { model::NOT_COMMON } else { Section::Common.empty() };
            let none = plain(TextRole::Caption, pal.text_muted, known);
            return part.child(none.mt(pt(BELOW_HEAD)));
        }
        let rows = common.iter().take(self.info.model.limit(id, Section::Common)).map(|group| {
            let known = self.thread(&group.id);
            let name = known.map_or(group.name.as_str(), |thread| thread.name.as_str());
            let name = nfc(name).into_owned();
            let face = known.and_then(|thread| thread.avatar.as_deref()).or(group.avatar.as_deref());
            let face = photo(&name, true, face, LEAD, cx);
            let about = plain(TextRole::Caption, pal.text_secondary, format!("{} thành viên", group.members));
            let words = div().flex().flex_col().flex_1().min_w_0();
            let words = words.child(plain(TextRole::Body, pal.text_primary, name.clone()).truncate()).child(about);
            let of = group.id.clone();
            let act = Self::on_click(cx, move |view, _, cx| {
                view.open_by_id(&of, cx);
            });
            let row = self.info_row(SharedString::from(format!("info-common-{}", group.id)), name, act, window, cx);
            let row = row.gap(pt(LEAD_GAP)).min_h(pt(MEMBER_ROW)).child(face).child(words);
            row.child(icon(lucide::CHEVRON_RIGHT, 14.0).text_color(pal.text_secondary))
        });
        let rows: Vec<_> = rows.collect();
        let whole = self.info.model.is_whole(id, Section::Common);
        let all = (common.len() > info::COMMON_SHOWN).then(|| {
            let words =
                if whole { "Thu gọn".to_owned() } else { format!("Xem tất cả {} nhóm chung", common.len()) };
            let of = id.to_owned();
            let button =
                TextButton::new("info-common-all", None, words).on_click(cx.listener(move |view, _, _, cx| {
                    view.info.model.show_whole(&of, Section::Common);
                    cx.notify();
                }));
            div().flex().justify_center().pt(pt(4.0)).child(button)
        });
        part.child(div().h(pt(4.0))).children(rows).children(all)
    }

    pub(super) fn rosters_came(&mut self, result: Result<Vec<Roster>, String>, cx: &mut Context<Self>) {
        if let Err(why) = &result {
            crate::logger::log_error("gpui::common_groups", why);
        }
        self.group_admin.rosters.came(result);
        cx.notify();
    }
}

/// Asks before a change to a group that is hard to take back.
pub struct GroupQuestionWindow {
    workspace: Entity<Workspace>,
    question: GroupQuestion,
    typed: Entity<InputState>,
    focus: FocusHandle,
    _subscription: Subscription,
}

impl EventEmitter<WindowClosed> for GroupQuestionWindow {}

impl GroupQuestionWindow {
    /// Takes the focus.
    pub fn new(
        question: GroupQuestion,
        workspace: Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let typed = cx.new(|cx| InputState::new(window, cx));
        if question.typed.is_some() {
            typed.update(cx, |field, cx| field.focus(window, cx));
        }
        let changed = cx.subscribe(&typed, |view, _, event, cx| match event {
            InputEvent::PressEnter { .. } => view.agreed(cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        Self { workspace, question, typed, focus, _subscription: changed }
    }

    pub fn question(&self) -> &GroupQuestion {
        &self.question
    }

    fn is_ready(&self, cx: &App) -> bool {
        self.question.is_ready(&self.typed.read(cx).value())
    }

    fn agreed(&mut self, cx: &mut Context<Self>) {
        if !self.is_ready(cx) {
            return;
        }
        let (id, act) = (self.question.group_id.clone(), self.question.act.clone());
        self.workspace.update(cx, |page, cx| page.change_group(&id, act, cx));
        cx.emit(WindowClosed);
    }
}

impl Render for GroupQuestionWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let asked = &self.question;
        let ready = self.is_ready(cx);
        let agree = if asked.is_danger {
            FormButton::danger("group-agree", asked.agree).enabled(ready)
        } else {
            FormButton::primary("group-agree", asked.agree, ready)
        };
        let agree = agree.height(32.0).on_click(cx.listener(|view, _, _, cx| view.agreed(cx)));
        let keep = FormButton::plain("group-keep", model::CANCEL).width(80.0).height(32.0);
        let keep = keep.on_click(cx.listener(|_, _, _, cx| cx.emit(WindowClosed)));
        let field = asked.typed.is_some().then(|| {
            let label = div().role_text(TextRole::Label).text_color(pal.text_secondary).child(model::TYPE_NAME);
            let field = TextField::new(&self.typed, model::TYPE_NAME);
            div().flex().flex_col().gap(pt(6.0)).pt(pt(14.0)).child(label).child(field)
        });
        let content = div()
            .child(div().role_text(TextRole::Body).text_color(pal.text_primary).child(asked.about.clone()))
            .children(field)
            .child(div().flex().justify_end().gap(pt(8.0)).pt(pt(20.0)).child(keep).child(agree));
        let width = (view_size(window).0 - 32.0).clamp(260.0, 380.0);
        FloatingWindow::asking("group-question", asked.title, content, width).track_focus(&self.focus)
    }
}
