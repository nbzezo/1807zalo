//! Page of the settings about the accounts kept on this device.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, AppContext, ClickEvent, Context, Div, IntoElement, ParentElement, SharedString, Styled, Window,
};

use super::settings::{Field, SettingsEvent, SettingsWindow};
use super::settings_rows::{accent_button, body, caption, card, danger_button, divider, label, main_button, LINE};
use crate::account_manager::{delete_saved_account, list_saved_accounts, AccountProfile};
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

const PROFILE_NAME: &str = "Tên hồ sơ";
const DELETE: &str = "Xóa tài khoản này khỏi danh sách lưu";

impl SettingsWindow {
    /// Read the saved accounts from disk again.
    pub(super) fn load_accounts(&mut self, cx: &mut Context<Self>) {
        self.accounts.invalidate();
        let Some(ticket) = self.accounts.request_now(&self.uin) else { return };
        let uin = self.uin.clone();
        let list = cx.background_spawn(async move { list_saved_accounts(&uin) });
        cx.spawn(async move |view, cx| {
            let list = list.await;
            let _ = view.update(cx, |view, cx| {
                if view.accounts.install_now(ticket, list) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn delete_account(&mut self, uin: String, cx: &mut Context<Self>) {
        let deleted = cx.background_spawn(async move { delete_saved_account(&uin).map_err(|error| error.to_string()) });
        cx.spawn(async move |view, cx| {
            let deleted = deleted.await;
            let _ = view.update(cx, |view, cx| {
                match deleted {
                    Ok(()) => view.told("✅ Đã xóa tài khoản đã lưu khỏi thiết bị.", cx),
                    Err(error) => {
                        cx.emit(SettingsEvent::Failed(format!("Không thể xóa hết dữ liệu tài khoản: {error}")));
                    }
                }
                view.load_accounts(cx);
            });
        })
        .detach();
    }

    fn open_window(&mut self, cx: &mut Context<Self>) {
        self.take_marked(cx);
        match crate::app_core::desktop::open_second_window(self.settings.read(cx)) {
            Ok(told) => {
                self.save(cx);
                self.told(told, cx);
            }
            Err(why) => cx.emit(SettingsEvent::Warned(why)),
        }
    }

    pub(super) fn account(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let add = accent_button("add-account", "Thêm tài khoản")
            .letter(lucide::PLUS)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::AddAccount)));
        let title = "Tài khoản đã lưu trên thiết bị";
        let about = "Chuyển đổi nhanh giữa các tài khoản Zalo đã lưu trên thiết bị";
        let top = div().flex().items_center().justify_between().min_h(pt(LINE)).child(label(title)).child(add);
        let heading = div()
            .relative()
            .flex()
            .flex_col()
            .pb(pt(12.0))
            .gap(pt(8.0))
            .child(self.anchor(title))
            .child(top)
            .child(caption(about, cx));
        let saved = div().flex().flex_col().child(heading).child(self.saved_accounts(window, cx));
        let current = self.current_account(cx);
        let another = self.second_window(cx);
        let about = "Khởi chạy thêm một cửa sổ Zalo riêng biệt với hồ sơ dữ liệu độc lập";
        let sections = [
            self.section("Tài khoản đang đăng nhập", None, current, cx),
            saved,
            self.devices(cx),
            self.section("Mở nhiều cửa sổ độc lập", Some(about), another, cx),
        ];
        sections.map(IntoElement::into_any_element).into()
    }

    fn current_account(&self, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let account = self.workspace.read(cx).account().clone();
        let name = if account.name.is_empty() { "Người dùng Zalo".to_owned() } else { account.name };
        let face = photo(&name, false, account.avatar.as_deref(), 44.0, cx);
        let dot = div().flex().items_center().justify_center().size(pt(8.0));
        let dot = dot.child(div().size(pt(7.0)).rounded(pt(3.5)).bg(pal.accent_online));
        let state = div()
            .flex()
            .items_center()
            .gap(pt(8.0))
            .child(dot)
            .child(label("Đang hoạt động").text_color(pal.accent_online))
            .children((!account.uin.is_empty()).then(|| caption(format!("· UIN {}", account.uin), cx)));
        let texts = div().flex().flex_col().flex_1().min_w_0().gap(pt(17.0)).child(body(name).truncate()).child(state);
        let leave = cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::LogOut));
        let leave = danger_button("log-out", "Đăng xuất").on_click(leave);
        card(cx).child(div().flex().items_center().pb(pt(6.0)).gap(pt(18.0)).child(face).child(texts).child(leave))
    }

    fn saved_accounts(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let list = self.accounts.list();
        if list.is_empty() {
            let text = if self.accounts.loaded() {
                "Chưa có tài khoản khác được lưu trên thiết bị."
            } else {
                "Đang tải danh sách tài khoản…"
            };
            return card(cx).child(label(text).text_color(palette(cx).text_muted));
        }
        let mut rows = card(cx);
        for (index, account) in list.iter().enumerate() {
            let row = self.saved_account(account, window, cx);
            rows = rows.when(index > 0, |el| el.child(divider(cx))).child(row);
        }
        rows
    }

    fn saved_account(&self, account: &AccountProfile, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let id = |action: &str| SharedString::from(format!("{action}-{}", account.uin));
        let face = photo(&account.display_name, false, account.avatar.as_deref(), 34.0, cx);
        let name = body(crate::text_norm::nfc(&account.display_name).into_owned()).truncate();
        let texts = div().flex().flex_col().flex_1().min_w_0().gap(pt(6.0)).child(name);
        let texts = texts.child(caption(account.subtitle(), cx).truncate());
        let row = div().flex().items_center().gap(pt(16.0)).child(face).child(texts);
        if account.is_current {
            let used = div().flex().flex_none().items_center().gap(pt(4.0)).text_color(pal.accent_online);
            let used = used.child(icon(lucide::CHECK, 12.5)).child(label("Đang sử dụng"));
            return row.px(pt(10.0)).py(pt(8.0)).rounded(pt(8.0)).bg(pal.bg_selected).child(used);
        }
        let uin = account.uin.clone();
        let open = accent_button(id("switch"), "Chuyển sang")
            .letter(lucide::REFRESH)
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::OpenAccount(uin.clone()))));
        let uin = account.uin.clone();
        let delete = Press::new(id("delete"), DELETE)
            .tooltip(Some(DELETE.into()))
            .radius(6.0)
            .on_click(Some(std::rc::Rc::new(cx.listener(move |view, _, _, cx| view.delete_account(uin.clone(), cx)))))
            .render(window, cx)
            .justify_center()
            .size(pt(LINE))
            .bg(if pal.is_dark { pal.bg_hover } else { pal.bg_input_track })
            .border(pt(1.0))
            .border_color(pal.border)
            .text_color(pal.text_muted)
            .child(icon(lucide::X, 12.5));
        let buttons = div().flex().flex_none().gap(pt(8.0)).child(open).child(delete);
        row.p(pt(4.0)).child(buttons)
    }

    fn second_window(&self, cx: &Context<Self>) -> Div {
        let field = self.field(Field::Profile).map(|field| {
            div().w(pt(150.0)).child(TextField::new(field, PROFILE_NAME).height(LINE).tight()).into_any_element()
        });
        let name = label(PROFILE_NAME).flex_none().text_color(palette(cx).text_secondary);
        let open = main_button("open-window", "Mở cửa sổ mới")
            .letter(lucide::PLUS)
            .on_click(cx.listener(|view, _, _, cx| view.open_window(cx)));
        let start = div().flex().items_center().gap(pt(8.0)).role_text(TextRole::Label).child(name).children(field);
        card(cx).child(div().flex().flex_wrap().items_center().justify_between().gap(pt(8.0)).child(start).child(open))
    }
}
