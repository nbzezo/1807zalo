//! Sheet of a person met in a conversation. What it offers is decided in
//! [`crate::app_core::model::profile_sheet`].

use std::borrow::Cow;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, Context, Div, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::FocusTrapElement;

use super::chat::send;
use super::message_ops::MessageAsk;
use super::message_windows::WindowClosed;
use super::rich_text::{TagHandler, Tagged};
use super::workspace::{Workspace, WorkspaceEvent, LOGIN_ENDED};
use crate::app_core::model::calls::Callee;
use crate::app_core::model::friendship::asking;
use crate::app_core::model::profile_sheet::{
    card_width, LeaderBadge, Met, People, ProfileSheet, SheetAction, CALLING, CALLING_VIDEO, CANCEL, UNKNOWN,
};
use crate::app_core::worker::WorkerCmd;
use crate::chat::{sidebar_sender_id, ChatMessage, FriendshipStatus};
use crate::gpui_ui::components::avatar::{dot_at, photo};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, sign, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, sheet_scrim, sheet_shadow, soft_tint, view_size, Palette};
use crate::text_norm::nfc;
use crate::ui_core::lucide;
use crate::ui_core::markdown::clicked_mention_uid;
use crate::ui_core::type_scale::TextRole;

const ROW: f32 = 44.0;
/// Room of the picture, and the picture in it.
const FACE_BOX: f32 = 60.0;
const FACE: f32 = 56.0;
/// Middle of the badge from the left and from the top of that room.
const BADGE: f32 = 49.0;
/// Round button of a quick action, and its column.
const QUICK: f32 = 42.0;
const QUICK_COLUMN: f32 = 68.0;
const RADIUS: f32 = 16.0;
const CANCEL_RADIUS: f32 = 14.0;

impl Workspace {
    /// `message` of the open conversation with the name the user knows its sender by.
    pub(super) fn as_saved<'a>(&self, message: &'a ChatMessage) -> Cow<'a, ChatMessage> {
        let in_group = self.data.selected().is_some_and(|open| open.is_group);
        if in_group {
            self.chat.members.as_saved(message)
        } else {
            Cow::Borrowed(message)
        }
    }

    /// Open the sheet of whoever `name` stands for in `message` of the open conversation.
    fn ask_person(&self, message: &ChatMessage, name: &str, uid: Option<String>, cx: &mut Context<Self>) {
        let Some(open) = self.data.selected() else { return };
        let account = self.account();
        let people = People {
            data: &self.data,
            friends: self.known_friends(),
            uin: &account.uin,
            name: &account.name,
            avatar: account.avatar.as_deref(),
        };
        let mut sheet = people.find(Met { thread_id: &open.id, is_group: open.is_group, message, name, uid });
        let saved = self.chat.members.saved(&sheet.uid).filter(|_| open.is_group);
        sheet.saved_name = saved.map(str::to_owned);
        cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Person(Box::new(sheet))));
    }

    /// Ask the server once whether the account `uid` is a friend.
    pub(super) fn ask_friendship(&mut self, uid: &str) {
        let is_person = !uid.is_empty() && uid != self.account().uin;
        if is_person
            && !self.stored_only
            && !self.data.friend_status_map.contains_key(uid)
            && self.data.checking_friend_status.insert(uid.to_owned())
        {
            send(WorkerCmd::CheckFriendStatus { origin: self.stamp(), user_id: uid.to_owned() });
        }
    }

    /// Do `action` with the person on `sheet`. The sheet opens in the place of a page that is
    /// switched off.
    pub(super) fn act_on(&mut self, sheet: &ProfileSheet, action: SheetAction, cx: &mut Context<Self>) {
        match action {
            SheetAction::Profile => {
                let avatar = sheet.avatar.as_deref().unwrap_or_default();
                if !self.open_profile_of(&sheet.uid, sheet.shown_name(), avatar, cx) {
                    cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Person(Box::new(sheet.clone()))));
                }
            }
            SheetAction::Chat => self.chat_with(&sheet.person(), cx),
            SheetAction::Call | SheetAction::VideoCall => {
                let is_video = action == SheetAction::VideoCall;
                let name = sheet.shown_name().to_owned();
                let callee = Callee { id: sheet.uid.clone(), name, is_video, is_group: false };
                self.call(callee, if is_video { CALLING_VIDEO } else { CALLING }, cx);
            }
            SheetAction::Befriend | SheetAction::Accept => {
                if self.stored_only {
                    return cx.emit(WorkspaceEvent::Told(LOGIN_ENDED.to_owned()));
                }
                let (origin, user_id, user_name) = (self.stamp(), sheet.uid.clone(), sheet.shown_name().to_owned());
                send(if action == SheetAction::Accept {
                    WorkerCmd::AcceptFriend { origin, user_id, user_name }
                } else {
                    cx.emit(WorkspaceEvent::Told(asking(&user_name)));
                    WorkerCmd::AddFriend { origin, user_id, user_name }
                });
            }
            SheetAction::Tag => self.tag_person(&sheet.name, &sheet.uid, cx),
        }
    }

    /// Handler for the name `sender` above `message`.
    pub(super) fn opens_sender(message: &ChatMessage, sender: &str, cx: &Context<Self>) -> ClickHandler {
        let (message, sender) = (message.clone(), sender.to_owned());
        Self::on_click(cx, move |view, _, cx| view.ask_person(&message, &sender, sidebar_sender_id(&message), cx))
    }

    /// Handler for the people tagged in `source`, a text of `message`.
    pub(super) fn opens_tagged(message: &ChatMessage, source: &str, cx: &Context<Self>) -> TagHandler {
        let (message, source) = (message.clone(), source.to_owned());
        Rc::new(cx.listener(move |view, tag: &Tagged, _, cx| {
            let uid = clicked_mention_uid(&message, &source, &tag.name, tag.nth, tag.drawn);
            view.ask_person(&message, &tag.name, uid, cx);
        }))
    }
}

pub struct ProfileWindow {
    sheet: ProfileSheet,
    workspace: Entity<Workspace>,
    focus: FocusHandle,
    _followed: Subscription,
}

impl EventEmitter<WindowClosed> for ProfileWindow {}

impl ProfileWindow {
    /// Takes the focus.
    pub fn new(sheet: ProfileSheet, workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        workspace.update(cx, |page, _| page.ask_friendship(&sheet.uid));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let followed = cx.observe(&workspace, |view, page, cx| {
            if !view.sheet.belongs_to(page.read(cx).open_chat().as_ref().map(|(id, _)| id.as_str())) {
                cx.emit(WindowClosed);
            }
            cx.notify();
        });
        Self { sheet, workspace, focus, _followed: followed }
    }

    pub fn sheet(&self) -> &ProfileSheet {
        &self.sheet
    }

    pub fn actions(&self, cx: &gpui::App) -> Vec<SheetAction> {
        let page = self.workspace.read(cx);
        self.sheet.actions(&page.account().uin, page.shows_feed(cx), self.friendship(cx))
    }

    fn friendship(&self, cx: &gpui::App) -> Option<FriendshipStatus> {
        self.workspace.read(cx).data.friend_status_map.get(&self.sheet.uid).copied()
    }

    pub fn act(&mut self, action: SheetAction, cx: &mut Context<Self>) {
        cx.emit(WindowClosed);
        let sheet = self.sheet.clone();
        self.workspace.update(cx, |page, cx| page.act_on(&sheet, action, cx));
    }

    fn face(&self, pal: &Palette, cx: &mut Context<Self>) -> Div {
        let badge = self.sheet.badge.map(|badge| {
            let ink = match badge {
                LeaderBadge::Creator => pal.warning,
                LeaderBadge::Deputy => pal.text_muted,
            };
            let mark = div().absolute().left(pt(BADGE - 10.0)).top(pt(BADGE - 10.0)).size(pt(20.0));
            let mark = mark.flex().items_center().justify_center().text_color(ink);
            [
                dot_at(BADGE, BADGE, 10.0, pal.bg_elevated),
                dot_at(BADGE, BADGE, 8.5, pal.border),
                mark.child(icon(lucide::SHIELD_CHECK, 9.5)),
            ]
        });
        let picture = photo(self.sheet.shown_name(), false, self.sheet.avatar.as_deref(), FACE, cx);
        let room = div().relative().flex().flex_none().items_center().justify_center().size(pt(FACE_BOX));
        room.child(picture).children(badge.into_iter().flatten())
    }

    /// A round button with its name below.
    fn quick(&self, action: SheetAction, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        const GLYPH: f32 = 18.0;
        let act = cx.listener(move |view, _, _, cx| view.act(action, cx));
        let glyph = match action {
            SheetAction::Call => icon(lucide::PHONE, GLYPH),
            SheetAction::VideoCall => icon(lucide::VIDEO, GLYPH),
            SheetAction::Tag => sign("@", GLYPH),
            _ => icon(lucide::MESSAGE_CIRCLE, GLYPH),
        };
        let disc = div().flex().items_center().justify_center().size(pt(QUICK)).rounded(pt(QUICK * 0.5));
        let disc = disc.bg(soft_tint(pal, pal.primary)).text_color(pal.link_text).child(glyph);
        let button = Press::new(("sheet-quick", action as usize), action.label()).radius(10.0);
        let button = button.on_click(Some(Rc::new(act))).render(window, cx).flex_col().gap(pt(6.0)).py(pt(6.0));
        button
            .w(pt(QUICK_COLUMN))
            .hover(|style| style.bg(pal.bg_hover))
            .child(disc)
            .child(div().role_text(TextRole::Label).text_color(pal.text_primary).child(action.label()))
            .into_any_element()
    }

    fn row(
        &self,
        action: SheetAction,
        last: bool,
        pal: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let act = cx.listener(move |view, _, _, cx| view.act(action, cx));
        let row = Press::new(("sheet-action", action as usize), action.label()).radius(0.0);
        let row = row.on_click(Some(Rc::new(act))).render(window, cx);
        row.w_full()
            .h(pt(if last { ROW - 1.0 } else { ROW }))
            .justify_center()
            .border_t(pt(1.0))
            .border_color(pal.border)
            .when(last, |el| el.rounded_b(pt(RADIUS - 1.0)))
            .hover(|style| style.bg(pal.bg_hover))
            .role_text(TextRole::Title)
            .text_color(pal.link_text)
            .child(action.label())
            .into_any_element()
    }
}

impl Render for ProfileWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let width = card_width(view_size(window).0);
        let card = |radius: f32, window: &Window| {
            let card = div().flex().flex_col().w(pt(width)).rounded(pt(radius)).bg(pal.bg_elevated);
            let card = card.border(pt(1.0)).border_color(pal.border).shadow(sheet_shadow(&pal, window));
            card.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let text =
            |text: &str, role: TextRole| div().w_full().text_center().role_text(role).child(nfc(text).into_owned());
        let about = self.sheet.about(&self.workspace.read(cx).account().uin, self.friendship(cx));
        let (quick, more): (Vec<_>, Vec<_>) = self.actions(cx).into_iter().partition(|action| action.is_quick());
        let quick: Vec<_> = quick.into_iter().map(|action| self.quick(action, &pal, window, cx)).collect();
        let quick = (!quick.is_empty())
            .then(|| div().flex().justify_center().gap(pt(4.0)).px(pt(8.0)).pb(pt(12.0)).children(quick));
        let unknown = self.sheet.uid.is_empty().then(|| {
            let told = text(UNKNOWN, TextRole::Label).px(pt(20.0)).pb(pt(18.0));
            told.text_color(pal.text_secondary)
        });
        let count = more.len();
        let rows: Vec<_> = more
            .into_iter()
            .enumerate()
            .map(|(place, action)| self.row(action, place + 1 == count, &pal, window, cx))
            .collect();
        let person = div().flex().flex_col().items_center().pt(pt(17.0)).pb(pt(16.0));
        let person = person
            .child(self.face(&pal, cx))
            .child(text(self.sheet.shown_name(), TextRole::Title).pt(pt(10.0)).text_color(pal.text_primary))
            .child(text(&about, TextRole::Label).pt(pt(3.0)).text_color(pal.text_secondary));
        let close = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        let cancel = Press::new("sheet-cancel", CANCEL).radius(CANCEL_RADIUS - 1.0);
        let cancel = cancel.on_click(Some(Rc::new(close))).render(window, cx);
        let cancel = cancel.w_full().h(pt(ROW - 2.0)).justify_center().hover(|style| style.bg(pal.bg_hover));
        let cancel = cancel.role_text(TextRole::Title).text_color(pal.primary).child(CANCEL);
        div()
            .id("profile-sheet")
            .role(Role::Dialog)
            .aria_label(self.sheet.shown_name().to_owned())
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(pt(8.0))
            .bg(sheet_scrim())
            .occlude()
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(WindowClosed)))
            .child(card(RADIUS, window).child(person).children(quick).children(unknown).children(rows))
            .child(card(CANCEL_RADIUS, window).child(cancel))
            .focus_trap("profile-sheet-focus", &self.focus)
    }
}
