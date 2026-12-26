//! "Thêm thành viên": friends are picked and added to a group.

use std::ops::Range;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, uniform_list, AnyElement, AppContext, Context, Div, Entity, EventEmitter, FocusHandle, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, UniformListScrollHandle,
    Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::chat::send;
use super::composer::hand_over;
use super::message_windows::WindowClosed;
use super::thread_removal::ThreadAsk;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_manager::account_epoch;
use crate::app_core::model::group_invite::{self as model, invite_answered, GroupInvite, Host, InviteTold};
use crate::app_core::model::inbox::is_hidden_locked;
use crate::app_core::worker::WorkerCmd;
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::button::Button;
use crate::gpui_ui::components::chip::Chip;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::notice::{empty_state, Notice, Tone};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::toggle::round_mark;
use crate::gpui_ui::scrolling;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, view_size};
use crate::group_invite::{Candidate, InviteOutcome};
use crate::text_norm::nfc;
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

const ROW: f32 = 40.0;
const FACE: f32 = 30.0;

impl Workspace {
    /// Ask whom to add to the open conversation, if it is a group.
    pub fn invite_to_open_group(&mut self, cx: &mut Context<Self>) {
        if let Some((id, true)) = self.open_chat() {
            self.invite_to_group(&id, cx);
        }
    }

    /// Ask whom to add to the group `id`.
    pub fn invite_to_group(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(group) = self.thread(id).filter(|thread| thread.is_group) else { return };
        let invite = GroupInvite::new(&group.id, &group.name);
        if self.can_change_threads(cx) {
            self.ask_members(id);
            self.invite = Some(invite);
            cx.emit(WorkspaceEvent::AskThread(ThreadAsk::Invite));
        }
    }

    pub fn end_invite(&mut self) {
        self.invite = None;
    }

    /// The open invitation, brought up to date.
    fn shown_invite(&mut self, cx: &Context<Self>) -> Option<&GroupInvite> {
        let mut invite = self.invite.take()?;
        let settings = self.settings.read(cx);
        let host = Host { uin: &self.account.uin, send2me_id: &self.account.send2me_id, friend_ids: &self.friend_ids };
        invite.refresh(&self.data, host, |thread| {
            is_hidden_locked(settings, &self.unlocked, &thread.id, thread.presentation.hidden)
        });
        Some(self.invite.insert(invite))
    }

    /// Ask who is in a group, unless that is known.
    pub(super) fn know_members(&mut self, id: &str) {
        if !self.data.group_members_map.contains_key(id) {
            self.ask_members(id);
        }
    }

    fn ask_members(&mut self, id: &str) {
        if !self.stored_only && self.data.fetching_group_members.insert(id.to_owned()) {
            send(WorkerCmd::FetchGroupMembers { group_id: id.to_owned() });
        }
    }

    fn send_invite(&mut self, cx: &mut Context<Self>) {
        if !self.invite.as_ref().is_some_and(GroupInvite::is_ready) || !self.can_change_threads(cx) {
            return;
        }
        if let Some(invite) = &mut self.invite {
            invite.asked(hand_over(invite.command(&self.account.uin, account_epoch())));
        }
        cx.notify();
    }

    pub(super) fn invite_answered(
        &mut self,
        group_id: &str,
        result: Result<InviteOutcome, String>,
        cx: &mut Context<Self>,
    ) {
        match invite_answered(&mut self.invite, group_id, result, &self.data.threads) {
            InviteTold::Done(text) => cx.emit(WorkspaceEvent::Told(text)),
            InviteTold::Refused(text) => cx.emit(WorkspaceEvent::Failed(text)),
            InviteTold::Failed(text) => return text.into_iter().for_each(|text| cx.emit(WorkspaceEvent::Failed(text))),
        }
        self.ask_members(group_id);
    }
}

pub struct InviteDialog {
    workspace: Entity<Workspace>,
    search: Entity<InputState>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<WindowClosed> for InviteDialog {}

impl InviteDialog {
    /// Takes the focus.
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(model::SEARCH_HINT));
        let typed = cx.subscribe(&search, |view, field, event, cx| {
            if matches!(event, InputEvent::Change) {
                let query = field.read(cx).value().to_string();
                view.change(cx, |invite| invite.query = query);
            }
        });
        let followed = cx.observe(&workspace, |_, page, cx| {
            if page.read(cx).invite.is_none() {
                cx.emit(WindowClosed);
            }
            cx.notify();
        });
        Self { workspace, search, scroll: UniformListScrollHandle::new(), focus, _subscriptions: [typed, followed] }
    }

    /// Nothing changes while a request is on its way.
    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut GroupInvite)) {
        self.workspace.update(cx, |page, _| {
            if let Some(invite) = page.invite.as_mut().filter(|invite| !invite.sending) {
                change(invite);
            }
        });
        cx.notify();
    }

    fn row(&self, row: &Candidate, on: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let (id, name) = (row.id.clone(), row.name.clone());
        let flip = cx.listener(move |view, _, _, cx| view.change(cx, |invite| invite.toggle(&id, &name)));
        Press::new(gpui::ElementId::Name(format!("invite-{}", row.id).into()), row.name.clone())
            .toggle(Role::CheckBox, on)
            .radius(6.0)
            .on_click(Some(Rc::new(flip)))
            .render(window, cx)
            .w_full()
            .h(pt(ROW))
            .px(pt(8.0))
            .gap(pt(8.0))
            .hover(|style| style.bg(pal.bg_hover))
            .child(round_mark(on, true, &pal))
            .child(photo(&row.name, false, row.avatar.as_deref(), FACE, cx).flex_none())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .role_text(TextRole::Body)
                    .text_color(pal.text_primary)
                    .child(nfc(&row.name).into_owned()),
            )
            .into_any_element()
    }

    fn picked(&self, selected: &[(String, String)], cx: &mut Context<Self>) -> impl IntoElement {
        let chips: Vec<_> = selected
            .iter()
            .map(|(id, name)| {
                let (id, shown) = (id.clone(), name.clone());
                let key = gpui::ElementId::Name(format!("invited-{id}").into());
                let drop = cx.listener(move |view, _, _, cx| view.change(cx, |invite| invite.toggle(&id, "")));
                Chip::new(key, shown, true).trailing(lucide::X).on_click(drop)
            })
            .collect();
        let chips = div().flex().flex_wrap().gap_x(pt(8.0)).gap_y(pt(6.0)).children(chips);
        div().id("invited").flex_none().max_h(pt(64.0)).overflow_y_scroll().child(chips)
    }

    fn friends(&self, rows: Rc<[(Candidate, bool)]>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if rows.is_empty() {
            return div().child(empty_state(lucide::USERS, model::NOBODY.0, model::NOBODY.1, cx));
        }
        let count = rows.len();
        let draw = cx.processor(move |view, range: Range<usize>, window, cx| {
            let shown = rows.get(range).unwrap_or_default().iter();
            shown.map(|(row, on)| view.row(row, *on, window, cx)).collect::<Vec<_>>()
        });
        let list = uniform_list("invite-friends", count, draw).track_scroll(&self.scroll).size_full();
        div().relative().child(list).child(scrolling::bar(&self.scroll, window, cx))
    }
}

impl Render for InviteDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let view = view_size(window);
        let width = (view.0 - 48.0).clamp(240.0, 400.0);
        let height = (view.1 - 300.0).clamp(120.0, 340.0);
        let shown = self.workspace.update(cx, |page, cx| {
            page.shown_invite(cx).map(|invite| {
                let rows = invite.rows.iter().map(|row| (row.clone(), invite.picked(&row.id)));
                let texts = (invite.group_line(), invite.error.clone(), invite.button());
                (rows.collect::<Rc<[_]>>(), invite.selected.clone(), texts, invite.is_ready(), invite.sending)
            })
        });
        let content = shown.map(|(rows, selected, (group, error, button), is_ready, sending)| {
            let search = TextField::new(&self.search, model::SEARCH_NAME).search();
            let picked = (!selected.is_empty()).then(|| self.picked(&selected, cx));
            let friends = self.friends(rows, window, cx).h(pt(height)).overflow_hidden();
            let choice = div().relative().flex().flex_col().gap(pt(6.0)).child(search).children(picked).child(friends);
            let choice = choice
                .when(sending, |el| el.opacity(0.5).child(div().id("invite-waits").absolute().inset_0().occlude()));
            let notice = (!error.is_empty()).then(|| Notice::new("invite-error", Tone::Danger, error));
            let add =
                Button::primary("invite-send", button).enabled(is_ready).on_click(cx.listener(|view, _, _, cx| {
                    view.workspace.update(cx, |page, cx| page.send_invite(cx));
                    cx.notify();
                }));
            let close = Button::secondary("invite-close", model::CLOSE)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(WindowClosed)));
            div()
                .flex()
                .flex_col()
                .gap(pt(6.0))
                .child(div().role_text(TextRole::Label).text_color(pal.text_secondary).child(group))
                .child(choice)
                .children(notice)
                .child(div().flex().pt(pt(4.0)).gap(pt(8.0)).child(close).child(add))
        });
        let close = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        let card = FloatingWindow::new("invite-window", model::TITLE, div().children(content), close);
        card.as_wide_as(width).track_focus(&self.focus)
    }
}
