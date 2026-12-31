//! "Lời mời và gợi ý" on the page of the contacts: rows of people who could become friends.

use gpui::{
    div, AnyElement, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window,
};

use super::chat::send;
use super::form_parts::cross;
use super::message_ops::MessageAsk;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::model::acquaintances::{Asked, PeopleGroup, PeopleNote};
use crate::app_core::model::contacts::ContactsTab;
use crate::app_core::model::fetched::Fetched;
use crate::app_core::model::friendship::FriendStep;
use crate::app_core::model::profile_sheet::ProfileSheet;
use crate::app_core::worker::WorkerCmd;
use crate::chat::FriendshipStatus;
use crate::friend_suggestions::Acquaintances;
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::button::Button;
use crate::gpui_ui::components::notice::empty_state;
use crate::gpui_ui::components::paint::{spinner, SPINNER};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::text_norm::nfc;
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

const FACE: f32 = 42.0;

impl Workspace {
    /// Whether `id` became a friend by now.
    pub(super) fn is_friend_now(&self, id: &str) -> bool {
        self.friend_ids.contains(id) || self.data.friend_status_map.get(id) == Some(&FriendshipStatus::Friend)
    }

    /// Ask for the people once.
    pub(super) fn know_people(&mut self) {
        if matches!(self.desk.people.found, Fetched::Missing) {
            self.ask_people();
        }
    }

    pub(super) fn people_came(&mut self, read: Result<Acquaintances, String>, cx: &mut Context<Self>) {
        self.desk.people.found.answered(read);
        self.list_contacts(cx);
    }

    /// `id` stands to the user as `status` tells now.
    pub(super) fn people_changed(&mut self, id: &str, status: FriendshipStatus, cx: &mut Context<Self>) {
        self.desk.people.changed(id, status);
        let is_new = status == FriendshipStatus::IncomingPending && self.desk.people.found.known().is_some();
        if is_new && self.desk.people.get(id).is_none() {
            self.ask_people();
        }
        if self.contacts_tab() == ContactsTab::People {
            self.list_contacts(cx);
        }
    }

    /// Become friends with `id`, or turn them down.
    pub fn step_to(&mut self, id: &str, step: FriendStep, cx: &mut Context<Self>) {
        let Some(name) = self.desk.people.get(id).map(|person| person.name.clone()) else { return };
        if !self.can_change_threads(cx) || !self.desk.people.ask(id, step) {
            return;
        }
        let (origin, user_id, user_name) = (self.stamp(), id.to_owned(), name);
        send(match step {
            FriendStep::Ask => WorkerCmd::AddFriend { origin, user_id, user_name },
            FriendStep::Accept => WorkerCmd::AcceptFriend { origin, user_id, user_name },
            FriendStep::Reject => WorkerCmd::RejectFriend { origin, user_id, user_name },
            FriendStep::Undo => WorkerCmd::UndoFriend { origin, user_id, user_name },
        });
        cx.notify();
    }

    /// Leave the suggestion `id` out of the list.
    pub fn hide_suggestion(&mut self, id: &str, cx: &mut Context<Self>) {
        self.desk.people.hide(id);
        self.list_contacts(cx);
    }

    pub fn show_suggestions_again(&mut self, cx: &mut Context<Self>) {
        self.desk.people.show_hidden();
        self.list_contacts(cx);
    }

    /// Who somebody of the list is.
    fn look_at_acquaintance(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(person) = self.desk.people.get(id) else { return };
        let sheet = ProfileSheet {
            uid: person.id.clone(),
            name: person.name.clone(),
            saved_name: None,
            avatar: person.avatar.clone(),
            role_label: "",
            badge: None,
            thread_id: String::new(),
            in_group: false,
        };
        self.ask_friendship(id);
        cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Person(Box::new(sheet))));
    }

    pub(super) fn acquaintance_row(
        &self,
        group: PeopleGroup,
        id: &str,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let pal = palette(cx);
        let person = self.desk.people.get(id)?;
        let name = nfc(&person.name).into_owned();
        let line = |role, ink, text: String| div().w_full().truncate().role_text(role).text_color(ink).child(text);
        let words = div()
            .flex_1()
            .min_w_0()
            .child(line(TextRole::Body, pal.text_primary, name.clone()))
            .child(line(TextRole::Label, pal.text_secondary, group.about(person).to_owned()));
        let whom = id.to_owned();
        let look = Self::on_click(cx, move |view, _, cx| view.look_at_acquaintance(&whom, cx));
        let who = Press::new(SharedString::from(format!("person-{id}")), format!("Xem {name}"))
            .radius(8.0)
            .on_click(Some(look))
            .render(window, cx)
            .flex_1()
            .min_w_0()
            .h_full()
            .pl(pt(5.0))
            .pr(pt(8.0))
            .gap(pt(13.0))
            .hover(|style| style.bg(pal.bg_hover))
            .child(photo(&person.name, false, person.avatar.as_deref(), FACE, cx).flex_none())
            .child(words);
        let asked = self.desk.people.asked(id);
        let step = |step: FriendStep, text: &'static str, cx: &Context<Self>| {
            let key = SharedString::from(format!("person-{text}-{id}"));
            let whom = id.to_owned();
            let go = cx.listener(move |view, _, _, cx| view.step_to(&whom, step, cx));
            let shown = if asked == Some(Asked::Sending(step)) { "Đang gửi…" } else { text };
            let button = match step {
                FriendStep::Accept => Button::primary(key, shown),
                FriendStep::Ask => Button::accent(key, shown).glyph(lucide::USER_PLUS),
                _ => Button::secondary(key, shown),
            };
            button.enabled(asked.is_none()).on_click(go)
        };
        let ends = div().flex().flex_none().items_center().gap(pt(8.0));
        let ends = match (group, asked) {
            (PeopleGroup::Invites, _) => ends
                .child(step(FriendStep::Reject, "Từ chối", cx))
                .child(step(FriendStep::Accept, "Đồng ý", cx)),
            (PeopleGroup::Suggestions, Some(Asked::Done)) => {
                let told = div().flex().items_center().gap(pt(5.0)).px(pt(8.0)).role_text(TextRole::Label);
                ends.child(told.text_color(pal.text_secondary).child(icon(lucide::CHECK, 13.0)).child("Đã mời"))
            }
            (PeopleGroup::Suggestions, _) => {
                let whom = id.to_owned();
                let hide = cx.listener(move |view, _, _, cx| view.hide_suggestion(&whom, cx));
                let key = SharedString::from(format!("person-hide-{id}"));
                ends.child(step(FriendStep::Ask, "Kết bạn", cx))
                    .child(cross(key, format!("Ẩn gợi ý {name}"), hide, window, cx))
            }
        };
        Some(div().flex().items_center().w_full().h(pt(height)).gap(pt(8.0)).child(who).child(ends))
    }

    /// Row that tells of hidden suggestions.
    pub(super) fn hidden_people(&self, count: usize, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let line = |role, ink, text: String| div().role_text(role).text_color(ink).child(text);
        let words = div()
            .flex_1()
            .min_w_0()
            .child(line(TextRole::Body, pal.text_primary, format!("Đã ẩn {count} gợi ý")))
            .child(line(TextRole::Label, pal.text_secondary, "Chỉ ẩn ở đây, trên điện thoại vẫn hiện.".to_owned()));
        let again = Button::secondary("people-again", "Hiện lại");
        let again = again.on_click(cx.listener(|view, _, _, cx| view.show_suggestions_again(cx)));
        div().flex().items_center().h_full().gap(pt(12.0)).child(words).child(again)
    }

    /// What is said in the place of people.
    pub(super) fn people_note(&self, note: PeopleNote, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let said = match note {
            PeopleNote::Reading => {
                let wait = div().flex().items_center().h_full().gap(pt(10.0)).role_text(TextRole::Body);
                let wait = wait.text_color(pal.text_secondary).child(spinner("people-reading", SPINNER, pal.primary));
                return wait.child("Đang tải lời mời và gợi ý…").into_any_element();
            }
            PeopleNote::Failed => ("Chưa tải được gợi ý", "Kiểm tra mạng rồi thử lại."),
            PeopleNote::Nobody => ("Chưa có gợi ý nào", "Bạn vẫn có thể tìm người bằng số điện thoại."),
            PeopleNote::NoMatch => ("Không tìm thấy ai", "Thử tên khác."),
        };
        let button = match note {
            PeopleNote::Failed => {
                let again = Button::secondary("people-retry", "Thử lại");
                Some(again.on_click(cx.listener(|view, _, _, cx| {
                    view.read_people(cx);
                    view.list_contacts(cx);
                })))
            }
            PeopleNote::Nobody => {
                let find = Button::secondary("people-find", "Tìm bằng số điện thoại");
                Some(find.on_click(cx.listener(|_, _, _, cx| cx.emit(WorkspaceEvent::LookUp { ask: false }))))
            }
            _ => None,
        };
        let state = div().flex().flex_col().items_center().w_full().child(empty_state(
            lucide::USER_PLUS,
            said.0,
            said.1,
            cx,
        ));
        state.children(button).into_any_element()
    }
}
