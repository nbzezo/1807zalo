//! "Gửi danh thiếp": people whose cards go to the open conversation.

use std::ops::Range;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, uniform_list, AnyElement, AppContext, Context, Div, ElementId, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription,
    UniformListScrollHandle, Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::form_parts::{about, buttons, room_for, switch_row};
use super::message_windows::WindowClosed;
use super::workspace::Workspace;
use crate::app_core::model::chat_tools::{CardPick, OWN_CARD};
use crate::app_core::model::inbox::is_hidden_locked;
use crate::app_core::model::phone_book::Load;
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::button::Button;
use crate::gpui_ui::components::chip::Chip;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::notice::empty_state;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::toggle::round_mark;
use crate::gpui_ui::scrolling;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, soft_tint, view_size};
use crate::group_invite::{candidates, Candidate};
use crate::text_norm::nfc;
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;
use crate::zalo_tools::Place;

const WIDTH: f32 = 400.0;
const ROW: f32 = 44.0;
const FACE: f32 = 32.0;

impl Workspace {
    /// Friends whose name has `query` in it. People of locked conversations are not offered.
    fn card_people(&self, query: &str, cx: &gpui::App) -> Vec<Candidate> {
        let settings = self.settings.read(cx);
        let (own, cloud) = (&self.account.uin, &self.account.send2me_id);
        let mut found = candidates(&self.data.threads, &self.friend_ids, &[], own, cloud, query);
        let is_locked = |id: &str| {
            self.thread(id)
                .is_some_and(|thread| is_hidden_locked(settings, &self.unlocked, id, thread.presentation.hidden))
        };
        found.retain(|person| !is_locked(&person.id));
        found
    }

    /// The phone number of somebody, where the address book of the user has it.
    fn known_phone(&self, id: &str) -> Option<String> {
        if id == self.account.uin {
            return self.own_phone();
        }
        let entry = self.phone_book.book.entries().iter().find(|entry| entry.user_id == id)?;
        Some(crate::contact_import::display_phone(&entry.phone))
    }
}

pub struct ContactDialog {
    workspace: Entity<Workspace>,
    place: Place,
    pick: CardPick,
    search: Entity<InputState>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<WindowClosed> for ContactDialog {}

impl ContactDialog {
    /// Takes the focus. The cards go to `place`.
    pub fn new(place: Place, workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Tìm theo tên"));
        let typed = cx.subscribe(&search, |view, field, event, cx| {
            if matches!(event, InputEvent::Change) {
                view.pick.query = field.read(cx).value().to_string();
                cx.notify();
            }
        });
        let followed = cx.observe(&workspace, |_, _, cx| cx.notify());
        let own = workspace.update(cx, |page, cx| {
            if page.phone_book.load == Load::Missing {
                page.read_phone_book(cx);
            }
            page.know_own_details();
            let account = page.account();
            Candidate {
                id: account.uin.clone(),
                name: account.name.clone(),
                avatar: account.avatar.clone(),
            }
        });
        let pick = CardPick { own, ..CardPick::default() };
        let scroll = UniformListScrollHandle::new();
        Self { workspace, place, pick, search, scroll, focus, _subscriptions: [typed, followed] }
    }

    pub fn pick(&self) -> &CardPick {
        &self.pick
    }

    /// Those that can be picked now, the account itself first.
    pub fn people(&self, cx: &gpui::App) -> Vec<Candidate> {
        let friends = self.workspace.read(cx).card_people(&self.pick.query, cx);
        self.pick.own_row().cloned().into_iter().chain(friends).collect()
    }

    pub fn toggle(&mut self, person: &Candidate, cx: &mut Context<Self>) {
        self.pick.toggle(person);
        cx.notify();
    }

    pub fn send_numbers(&mut self, on: bool, cx: &mut Context<Self>) {
        self.pick.with_phone = on;
        cx.notify();
    }

    /// "Gửi danh thiếp".
    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if self.pick.picked.is_empty() {
            return;
        }
        let sent = self.workspace.update(cx, |page, cx| {
            if !page.can_change_threads(cx) {
                return false;
            }
            let cards = self.pick.cards(|id| page.known_phone(id));
            page.send_cards(&self.place, cards, cx);
            true
        });
        if sent {
            cx.emit(WindowClosed);
        }
    }

    fn row(&self, row: &Candidate, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let on = self.pick.is_picked(&row.id);
        let is_own = row.id == self.pick.own.id;
        let person = row.clone();
        let flip = cx.listener(move |view, _, _, cx| view.toggle(&person, cx));
        let name = nfc(&row.name).into_owned();
        let title = if is_own { OWN_CARD.to_owned() } else { name.clone() };
        let line = |role, ink, text: String| div().w_full().truncate().role_text(role).text_color(ink).child(text);
        let words = div()
            .flex_1()
            .min_w_0()
            .child(line(TextRole::Body, pal.text_primary, title.clone()))
            .children(is_own.then(|| line(TextRole::Label, pal.text_secondary, name)));
        Press::new(ElementId::Name(format!("card-{}", row.id).into()), title)
            .toggle(Role::CheckBox, on)
            .radius(6.0)
            .on_click(Some(Rc::new(flip)))
            .render(window, cx)
            .w_full()
            .h(pt(ROW))
            .px(pt(8.0))
            .gap(pt(9.0))
            .when(on, |el| el.bg(soft_tint(&pal, pal.primary)))
            .hover(|style| style.bg(pal.bg_hover))
            .child(round_mark(on, true, &pal))
            .child(photo(&row.name, false, row.avatar.as_deref(), FACE, cx).flex_none())
            .child(words)
            .into_any_element()
    }

    fn picked(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let chips: Vec<_> = self
            .pick
            .picked
            .iter()
            .map(|person| {
                let key = ElementId::Name(format!("card-of-{}", person.id).into());
                let shown = nfc(&person.name).into_owned();
                let person = person.clone();
                let drop = cx.listener(move |view, _, _, cx| view.toggle(&person, cx));
                Chip::new(key, shown, true).trailing(lucide::X).on_click(drop)
            })
            .collect();
        let chips = div().flex().flex_wrap().gap(pt(6.0)).children(chips);
        div().id("cards-picked").flex_none().max_h(pt(64.0)).overflow_y_scroll().child(chips)
    }

    fn list(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let people: Rc<[Candidate]> = self.people(cx).into();
        if people.is_empty() {
            let hint = "Danh thiếp gửi được là của bạn bè trên Zalo.";
            return div().child(empty_state(lucide::USERS, "Không tìm thấy ai", hint, cx));
        }
        let count = people.len();
        let draw = cx.processor(move |view, range: Range<usize>, window, cx| {
            let shown = people.get(range).unwrap_or_default().iter();
            shown.map(|person| view.row(person, window, cx)).collect::<Vec<_>>()
        });
        let list = uniform_list("card-people", count, draw).track_scroll(&self.scroll).size_full();
        div().relative().child(list).child(scrolling::bar(&self.scroll, window, cx))
    }
}

impl Render for ContactDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = view_size(window);
        let width = room_for(WIDTH, window);
        let height = (view.1 - 330.0).clamp(132.0, 320.0);
        let search = TextField::new(&self.search, "Tìm theo tên").search();
        let picked = (!self.pick.picked.is_empty()).then(|| self.picked(cx));
        let list = self.list(window, cx).h(pt(height)).overflow_hidden();
        let switch = {
            let view = cx.entity();
            let flip = move |on: bool, _: &mut Window, cx: &mut gpui::App| {
                view.update(cx, |view, cx| view.send_numbers(on, cx));
            };
            let sub = Some("Tắt thì người nhận chỉ thấy tên và ảnh");
            switch_row("card-phone", "Gửi kèm số điện thoại", sub, self.pick.with_phone, flip, cx)
        };
        let unknown = self.pick.unknown_numbers(|id| self.workspace.read(cx).known_phone(id));
        let cancel = Button::secondary("cards-close", "Hủy").on_click(cx.listener(|_, _, _, cx| cx.emit(WindowClosed)));
        let send = Button::primary("cards-send", self.pick.button()).enabled(!self.pick.picked.is_empty());
        let send = send.on_click(cx.listener(|view, _, _, cx| view.submit(cx)));
        let content = div()
            .flex()
            .flex_col()
            .gap(pt(8.0))
            .child(search)
            .children(picked)
            .child(list)
            .child(switch)
            .children(unknown.map(|text| about(text, cx)))
            .child(buttons([cancel, send]));
        let close = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        FloatingWindow::new("cards-window", "Gửi danh thiếp", content, close).for_form(width).track_focus(&self.focus)
    }
}
