//! Finds a Zalo account by its phone number, to write to it or to make friends.

use gpui::{
    div, AnyElement, AppContext, Context, Div, Entity, EventEmitter, FocusHandle, Hsla, InteractiveElement,
    IntoElement, ParentElement, Render, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::settings_rows::{caption, label};
use super::workspace::Workspace;
use crate::app_core::model::phone_lookup::{friendship_name, PhoneLookup};
use crate::app_core::worker::WORKER_TX;
use crate::chat::{FriendshipStatus, PhoneLookupResult};
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::paint::{spinner, SPINNER};
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, soft_stroke, soft_tint, view_size, Palette};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

const TITLE: &str = "Tìm kiếm Số điện thoại & Kết bạn Zalo";
const ABOUT: &str = "Nhập số điện thoại để tìm tài khoản Zalo (VD: 0912345678 hoặc +84...):";
const FIELD_HINT: &str = "Số điện thoại Zalo...";

/// The user is done with the dialog.
pub struct PhoneDialogClosed;

pub struct PhoneDialog {
    model: PhoneLookup,
    /// The main screen of the account that asks.
    workspace: Entity<Workspace>,
    field: Entity<InputState>,
    focus: FocusHandle,
    _entered: Subscription,
}

impl EventEmitter<PhoneDialogClosed> for PhoneDialog {}

fn friendship_color(status: FriendshipStatus, pal: &Palette) -> Hsla {
    match status {
        FriendshipStatus::Friend => pal.accent_online,
        FriendshipStatus::IncomingPending => pal.primary_hover,
        FriendshipStatus::OutgoingPending => pal.warning,
        FriendshipStatus::Stranger => pal.stranger_fg(),
        FriendshipStatus::Unknown => pal.text_muted,
    }
}

impl PhoneDialog {
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(FIELD_HINT));
        let entered = cx.subscribe(&field, |view, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                view.ask(cx);
            }
        });
        Self { model: PhoneLookup::default(), workspace, field, focus: cx.focus_handle(), _entered: entered }
    }

    pub fn model(&self) -> &PhoneLookup {
        &self.model
    }

    /// Take the focus. `search` is the text of the search box; `ask` looks it up at once.
    pub fn open(&mut self, search: &str, ask: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.model.text = if ask { search.to_owned() } else { self.field.read(cx).value().to_string() };
        self.model.open_with(search);
        let text = self.model.text.clone();
        if self.field.read(cx).value() != text.as_str() {
            self.field.update(cx, |field, cx| field.set_value(text, window, cx));
        }
        self.focus.focus(window, cx);
        if ask {
            self.ask(cx);
        }
        cx.notify();
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        self.model.text = self.field.read(cx).value().to_string();
        if let Some(command) = self.model.ask(self.workspace.read(cx).stamp()) {
            if !WORKER_TX.get().is_some_and(|tx| tx.send(command).is_ok()) {
                self.model.not_sent();
            }
        }
        cx.notify();
    }

    /// Take the answer for `phone`. Returns what the user is told.
    pub fn answered(
        &mut self,
        phone: &str,
        result: Result<PhoneLookupResult, String>,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let told = self.model.answered(phone, result);
        cx.notify();
        told
    }

    pub fn set_friendship(&mut self, user_id: &str, status: FriendshipStatus, cx: &mut Context<Self>) {
        self.model.set_friendship(user_id, status);
        cx.notify();
    }

    fn found(&self, found: &PhoneLookupResult, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let color = friendship_color(found.friendship, &pal);
        let known = friendship_name(found.friendship);
        let check = |text: &str| format!("{} {text}", lucide::CHECK);
        let badge = if found.friendship == FriendshipStatus::Friend { check(known) } else { known.to_owned() };
        let badge = div()
            .flex_none()
            .px(pt(5.0))
            .py(pt(1.0))
            .bg(soft_tint(&pal, color))
            .border(pt(1.0))
            .border_color(soft_stroke(&pal, color))
            .rounded(pt(5.0))
            .role_text(TextRole::Caption)
            .text_color(color)
            .child(badge);
        let name = crate::text_norm::nfc(&found.display_name).into_owned();
        let name = div().min_w_0().truncate().role_text(TextRole::Title).child(name);
        let numbers = label(format!("SĐT: {} · UID: {}", found.phone, found.user_id)).text_color(pal.text_secondary);
        let texts = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(pt(6.0))
            .child(div().flex().items_center().gap(pt(8.0)).child(name).child(badge))
            .child(numbers)
            .children((!found.status.is_empty()).then(|| caption(found.status.clone(), cx)));
        let face = photo(&found.display_name, false, Some(found.avatar.as_str()), 54.0, cx);
        let button = |button: FormButton| button.role(TextRole::Label).width(155.0).height(32.0);
        let account = found.clone();
        let chat = button(FormButton::primary("found-chat", "Nhắn tin ngay", true));
        let chat = chat.on_click(cx.listener(move |view, _, window, cx| {
            // Closed first, so that a question about the PIN keeps the focus.
            cx.emit(PhoneDialogClosed);
            view.workspace.update(cx, |page, cx| page.write_to(account.clone(), window, cx));
        }));
        let account = found.clone();
        let befriend = cx.listener(move |view, _, _, cx| {
            view.workspace.update(cx, |page, cx| page.befriend(&account, cx));
        });
        let online = pal.accent_online;
        let friend = match found.friendship {
            FriendshipStatus::Friend => {
                button(FormButton::tinted("found-friend", "Đã là bạn bè", online)).letter(lucide::CHECK).enabled(false)
            }
            FriendshipStatus::OutgoingPending => {
                button(FormButton::tinted("found-friend", "Đã gửi lời mời", pal.warning)).enabled(false)
            }
            FriendshipStatus::IncomingPending => {
                let accept = button(FormButton::solid("found-friend", "Đồng ý kết bạn", online));
                accept.letter(lucide::CHECK).on_click(befriend)
            }
            FriendshipStatus::Stranger | FriendshipStatus::Unknown => {
                let invite = button(FormButton::tinted("found-friend", "Kết bạn Zalo", online));
                invite.letter(lucide::USER_PLUS).on_click(befriend)
            }
        };
        div()
            .w(pt(346.0))
            .max_w_full()
            .px(pt(13.0))
            .py(pt(11.0))
            .bg(pal.bg_input)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .child(div().flex().items_center().gap(pt(14.0)).child(face).child(texts))
            .child(div().flex().flex_wrap().gap(pt(8.0)).pt(pt(20.0)).child(chat).child(friend))
    }

    fn answer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pal = palette(cx);
        if self.model.is_busy() {
            let text = label("Đang tra cứu hồ sơ Zalo theo số điện thoại…").text_color(pal.text_secondary);
            let busy = div().flex().flex_col().items_center().w_full().pt(pt(16.0)).pb(pt(12.0)).gap(pt(12.0));
            return Some(busy.child(spinner("phone-busy", SPINNER, pal.text_primary)).child(text).into_any_element());
        }
        if let Some(error) = &self.model.error {
            let card = div()
                .px(pt(11.0))
                .py(pt(9.0))
                .bg(pal.danger.opacity(0.14))
                .border(pt(1.0))
                .border_color(pal.danger)
                .rounded(pt(10.0));
            let text = label(format!("Không tìm thấy: {error}")).text_color(pal.text_primary);
            return Some(card.child(text).into_any_element());
        }
        let found = self.model.found.clone()?;
        Some(self.found(&found, cx).into_any_element())
    }
}

impl Render for PhoneDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let width = (view_size(window).0 * 0.78).clamp(280.0, 390.0);
        let search = FormButton::primary("phone-search", "Tìm kiếm", true)
            .role(TextRole::Label)
            .width(86.0)
            .height(30.0)
            .on_click(cx.listener(|view, _, _, cx| view.ask(cx)));
        let field = TextField::new(&self.field, FIELD_HINT).height(31.0).tight();
        let line = div().flex().items_center().gap(pt(9.0)).pt(pt(12.0)).pb(pt(20.0));
        let line = line.child(div().flex_1().min_w_0().max_w(pt(250.0)).child(field)).child(search);
        let content = div()
            .min_h(pt(91.0))
            .child(label(ABOUT).text_color(pal.text_secondary))
            .child(line)
            .children(self.answer(cx));
        let close = cx.listener(|_, _, _, cx| cx.emit(PhoneDialogClosed));
        let card = FloatingWindow::new("phone-window", TITLE, content, close).framed(width);
        div().absolute().inset_0().track_focus(&self.focus).child(card)
    }
}
