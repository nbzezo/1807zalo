//! Card of a person shared in a conversation ("danh thiếp"), and what its buttons do.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, ClipboardItem, Context, Div, InteractiveElement, IntoElement, ParentElement, Stateful, Styled,
    Window,
};

use super::chat::send;
use super::rich_text::{tell_copied, GAP};
use super::selected_text::MessageTexts;
use super::workspace::{Workspace, WorkspaceEvent, LOGIN_ENDED};
use crate::app_core::model::contact_cards::{shown_name, without_number, Asked, CardButton, OWN};
use crate::app_core::model::profile_sheet::SheetAction;
use crate::chat::PhoneLookupResult;
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{pt, transparent, Palette};
use crate::message_model::MessageKind;
use crate::ui_core::lucide;
use crate::ui_core::message_text::ContactCard;
use crate::ui_core::type_scale::TextRole;

const WIDTH: f32 = 280.0;
const PICTURE: f32 = 44.0;
/// Height of the buttons, and size of their icons.
const PILL: f32 = 32.0;
const GLYPH: f32 = 14.0;
/// Room of the hover around a line, which keeps its place.
const HOVER: f32 = 4.0;

pub(super) fn contact_width(widest: f32) -> f32 {
    widest.min(WIDTH)
}

fn glyph_of(button: CardButton) -> Option<&'static str> {
    match button {
        CardButton::Act(SheetAction::Chat) => Some(lucide::MESSAGE_CIRCLE),
        CardButton::Act(SheetAction::Call) => Some(lucide::PHONE),
        CardButton::Act(SheetAction::Befriend) => Some(lucide::USER_PLUS),
        CardButton::Act(SheetAction::Accept) | CardButton::Invited => Some(lucide::CHECK),
        CardButton::Again(_) => Some(lucide::REFRESH),
        CardButton::Act(_) | CardButton::Searching => None,
    }
}

/// Whether a button stands out from the others.
fn is_main(button: CardButton) -> bool {
    matches!(button, CardButton::Act(SheetAction::Chat | SheetAction::Accept) | CardButton::Searching)
}

fn pill(el: Stateful<Div>, button: CardButton, pal: &Palette) -> Stateful<Div> {
    let el = el.h(pt(PILL)).px(pt(12.0)).gap(pt(6.0)).whitespace_nowrap().role_text(TextRole::Label).strong();
    let el = el.border(pt(1.0)).children(glyph_of(button).map(|glyph| icon(glyph, GLYPH))).child(button.label());
    let can_press = button.action().is_some();
    if is_main(button) {
        let (rest, over) = if pal.is_dark { (0.24, 0.34) } else { (0.12, 0.20) };
        let (rest, over) = (pal.primary.opacity(rest), pal.primary.opacity(over));
        let el = el.bg(rest).border_color(transparent()).text_color(pal.primary_text);
        el.when(can_press, |el| el.hover(|style| style.bg(over)))
    } else {
        let el = el.border_color(pal.border).text_color(pal.text_primary);
        el.when(can_press, |el| el.hover(|style| style.bg(pal.bg_hover)))
    }
}

impl Workspace {
    /// Picture, name and number of a person, what can be done with them, and the time.
    pub(super) fn contact_card(
        &self,
        card: &ContactCard,
        time: Option<AnyElement>,
        pal: &Palette,
        words: &MessageTexts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let person = self.cards.person(card, "");
        let friendship = person.as_ref().map(|person| self.friendship_with(&person.uid)).unwrap_or_default();
        let offer = self.cards.offer(card, &self.account.uin, friendship);
        let name = shown_name(card, person.as_ref()).to_owned();
        let act = |action: SheetAction, cx: &Context<Self>| {
            let card = card.clone();
            Self::on_click(cx, move |view, _, cx| view.act_on_card(&card, action, cx))
        };

        let url = person.as_ref().and_then(|person| person.avatar.as_deref()).or(card.picture.as_deref());
        let picture = photo(&name, false, url, PICTURE, cx);
        let title = div().min_w_0().role_text(TextRole::Body).strong().text_color(pal.text_primary);
        let (picture, title) = if offer.opens {
            let open = act(SheetAction::Profile, cx);
            // The name beside it is the stop of the keyboard.
            let face = Press::new("contact-face", format!("Ảnh trên danh thiếp của {name}")).untabbed();
            let face = face.radius(PICTURE * 0.5 + 1.0).on_click(Some(open.clone())).render(window, cx);
            let link = Press::new("contact-name", format!("Xem trang cá nhân của {name}")).on_click(Some(open));
            let link = link.render(window, cx).max_w_full().min_w_0().ml(pt(-HOVER)).px(pt(HOVER));
            let link = link.hover(|style| style.bg(pal.bg_hover)).child(words.passed(name).min_w_0().truncate());
            (face.child(picture).into_any_element(), title.flex().child(link))
        } else {
            (picture.into_any_element(), title.child(words.written(name).truncate()))
        };
        let number = match card.phone() {
            Some(phone) => self.contact_number(phone, card, pal, words, window, cx),
            None => {
                let line = div().role_text(TextRole::Label).text_color(pal.text_muted);
                line.child(words.written(without_number(card).to_owned()).truncate())
            }
        };
        let lines = div().flex_1().min_w_0().flex().flex_col().gap(pt(1.0)).child(title).child(number);
        let head = div().w_full().flex().items_center().gap(pt(10.0)).child(picture).child(lines);

        let quiet = || div().role_text(TextRole::Label).text_color(pal.text_muted);
        let failed = offer.failed.map(|why| quiet().pt(pt(GAP + 4.0)).child(words.written(why)));
        let own = offer.own.then(|| quiet().child(words.written(OWN)));
        let buttons = offer.buttons.into_iter().enumerate().map(|(place, button)| {
            let press = Press::new(("contact-button", place), button.label()).radius(PILL * 0.5);
            let press = match button.action() {
                Some(action) => press.on_click(Some(act(action, cx))),
                None => press.enabled(false).fade_disabled(),
            };
            pill(press.render(window, cx), button, pal)
        });
        let buttons: Vec<_> = buttons.collect();
        // The time goes below the buttons when the row is too narrow for both.
        let time = time.map(|time| div().flex_auto().self_end().flex().justify_end().child(time));
        let holds_more = own.is_some() || !buttons.is_empty();
        let foot = (holds_more || time.is_some()).then(|| {
            let row = div().w_full().flex().flex_wrap().items_center().gap(pt(8.0)).pb(pt(2.0));
            let row = row.when(holds_more, |row| row.pt(pt(GAP + 6.0)));
            row.children(own).children(buttons).children(time)
        });
        div().w_full().flex().flex_col().pt(pt(2.0)).child(head).children(failed).children(foot)
    }

    /// The number, which a press copies.
    fn contact_number(
        &self,
        phone: &str,
        card: &ContactCard,
        pal: &Palette,
        words: &MessageTexts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        const COPY: &str = "Sao chép số điện thoại";
        let copied = window.use_keyed_state("contact-copied", cx, |_, _| false);
        let is_copied = *copied.read(cx);
        let number = phone.to_owned();
        let press = Press::new("contact-number", COPY).tooltip((!is_copied).then(|| COPY.into()));
        let press = press.on_click(Some(Rc::new(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(number.clone()));
            tell_copied(&copied, cx);
        })));
        let (glyph, ink) = if is_copied { (lucide::CHECK, pal.primary_text) } else { (lucide::COPY, pal.text_muted) };
        let told = is_copied.then(|| div().role_text(TextRole::Label).strong().text_color(ink).child("Đã chép"));
        let line = press.render(window, cx).max_w_full().ml(pt(-HOVER)).px(pt(HOVER)).gap(pt(7.0)).whitespace_nowrap();
        let line = line.role_text(TextRole::Body).text_color(pal.text_secondary);
        let line = line.hover(|style| style.bg(pal.bg_hover));
        let shown = card.shown_phone().unwrap_or_else(|| phone.to_owned());
        let line = line.child(words.passed(shown).min_w_0().truncate());
        div().flex().child(line.child(icon(glyph, GLYPH).text_color(ink)).children(told))
    }

    /// Do `action` with the person on `card`, once their account is known.
    fn act_on_card(&mut self, card: &ContactCard, action: SheetAction, cx: &mut Context<Self>) {
        let Some(open) = self.data.selected() else { return };
        let thread_id = open.id.clone();
        if let Some(person) = self.cards.person(card, &thread_id) {
            return self.act_on(&person, action, cx);
        }
        let Some(phone) = card.phone() else { return };
        if self.stored_only {
            return cx.emit(WorkspaceEvent::Told(LOGIN_ENDED.to_owned()));
        }
        let asked = Asked { action, card: card.clone(), thread_id };
        if let Some(command) = self.cards.search(phone, asked, self.stamp()) {
            send(command);
        }
        cx.notify();
    }

    /// The account behind `phone` is known, or why it is not. What was asked of a card is done if
    /// its conversation is still the one on screen.
    pub fn card_answered(
        &mut self,
        phone: &str,
        result: &Result<PhoneLookupResult, String>,
        cx: &mut Context<Self>,
    ) {
        let asked = self.cards.answered(phone, result);
        cx.notify();
        let (Some(asked), Ok(found)) = (asked, result) else { return };
        self.phone_found(found, cx);
        let is_open = self.data.selected().is_some_and(|open| open.id == asked.thread_id);
        if !is_open || !self.shows_messages(cx) {
            return;
        }
        let is_own = found.user_id == self.account.uin;
        if let Some(person) = self.cards.person(&asked.card, &asked.thread_id) {
            if !is_own || asked.action == SheetAction::Profile {
                self.act_on(&person, asked.action, cx);
            }
        }
    }

    /// Ask once how the account of the card at `place` stands to the signed-in one.
    pub(super) fn ask_about_card(&mut self, place: usize) {
        let first = self.chat.rows.get(place).and_then(|row| row.messages.first());
        let message = first.and_then(|at| self.data.selected()?.messages.get(*at));
        let Some(message) = message.filter(|message| message.kind == MessageKind::Contact) else { return };
        let card = ContactCard::of(message);
        let Some(uid) = self.cards.account(&card).map(str::to_owned) else { return };
        if !self.stored_only && !self.friend_ids.contains(&uid) && self.cards.is_new(&uid) {
            self.ask_friendship(&uid);
        }
    }
}
