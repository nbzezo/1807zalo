//! Menu of the account at the top of the navigation.

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, AppContext, Context, Div, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement,
    MouseDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::settings_rows::{caption, label};
use super::workspace::Workspace;
use crate::account_manager::{list_saved_accounts, AccountProfile};
use crate::app_core::model::other_accounts::OtherAccounts;
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, white};
use crate::ui_core::count_pill::{badge_count_label, BADGE_PILL_HEIGHT};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

/// Below the title bar, over the account in the navigation.
const TOP: f32 = 44.0;
const ACCOUNT_BOTTOM: f32 = 96.0;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum AccountMenuEvent {
    Closed,
    /// Open the saved account with this id.
    Open(String),
    Add,
    /// What the account tells about itself.
    Profile,
    /// The code others scan to add the account.
    OwnCode,
    Manage,
    Feed,
    Refresh,
    Theme,
    Update,
    Wipe,
    LogOut,
    Quit,
}

pub struct AccountMenu {
    workspace: Entity<Workspace>,
    others: Entity<OtherAccounts>,
    accounts: Vec<AccountProfile>,
    focus: FocusHandle,
}

impl EventEmitter<AccountMenuEvent> for AccountMenu {}

impl AccountMenu {
    /// Takes the focus.
    pub fn new(
        workspace: Entity<Workspace>,
        others: Entity<OtherAccounts>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&others, |_, _, cx| cx.notify()).detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let uin = workspace.read(cx).account().uin.clone();
        let list = cx.background_spawn(async move { list_saved_accounts(&uin) });
        cx.spawn(async move |view, cx| {
            let accounts = list.await;
            let _ = view.update(cx, |view, cx| {
                view.accounts = accounts;
                cx.notify();
            });
        })
        .detach();
        Self { workspace, others, accounts: Vec::new(), focus }
    }

    fn pick(cx: &Context<Self>, event: AccountMenuEvent) -> crate::gpui_ui::components::press::ClickHandler {
        std::rc::Rc::new(cx.listener(move |_, _, _, cx| cx.emit(event.clone())))
    }

    fn item(
        id: &'static str,
        glyph: &'static str,
        text: impl Into<SharedString>,
        event: AccountMenuEvent,
        cx: &Context<Self>,
    ) -> FormButton {
        let pick = Self::pick(cx, event);
        let item = FormButton::raised(id, text).glyph(glyph).role(TextRole::Label).width(200.0).height(28.0);
        item.radius(7.0).on_click(move |event, window, cx| pick(event, window, cx))
    }

    fn saved_account(
        &self,
        saved: &AccountProfile,
        uin: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = palette(cx);
        let current = saved.uin == uin;
        let unread = if current { 0 } else { self.others.read(cx).unread(&saved.uin) };
        let face = photo(&saved.display_name, false, saved.avatar.as_deref(), 26.0, cx);
        let name = label(crate::text_norm::nfc(&saved.display_name).into_owned()).truncate();
        let hint = "Chuyển sang tài khoản này";
        let spoken = match unread {
            0 => saved.display_name.clone(),
            _ => format!("{}, {unread} tin chưa đọc", saved.display_name),
        };
        let row = Press::new(SharedString::from(format!("account-{}", saved.uin)), spoken)
            .radius(8.0)
            .tooltip((!current).then(|| hint.into()))
            .on_click((!current).then(|| Self::pick(cx, AccountMenuEvent::Open(saved.uin.clone()))))
            .render(window, cx);
        row.w(pt(200.0))
            .h(pt(38.0))
            .pl(pt(6.0))
            .pr(pt(if unread > 0 { 8.0 } else { 10.0 }))
            .gap(pt(8.0))
            .map(|el| if current { el.bg(pal.bg_selected) } else { el.hover(|style| style.bg(pal.bg_input)) })
            .child(face)
            .child(name.flex_1().min_w_0())
            .children(current.then(|| icon(lucide::CHECK, 13.0).text_color(pal.accent_online)))
            .children((unread > 0).then(|| unread_badge(unread, cx)))
            .into_any_element()
    }

    fn add_account(window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let hint = "Đăng nhập thêm tài khoản bằng mã QR hoặc số điện thoại";
        let plus = div().flex().flex_none().items_center().justify_center().size(pt(26.0)).rounded(pt(13.0));
        let plus = plus.bg(pal.primary.opacity(0.16)).child(icon(lucide::PLUS, 14.0));
        Press::new("account-add", "Thêm tài khoản")
            .radius(8.0)
            .tooltip(Some(hint.into()))
            .on_click(Some(Self::pick(cx, AccountMenuEvent::Add)))
            .render(window, cx)
            .w(pt(200.0))
            .h(pt(36.0))
            .pl(pt(6.0))
            .gap(pt(8.0))
            .text_color(pal.primary_hover)
            .hover(|style| style.bg(pal.bg_input))
            .child(plus)
            .child(label("Thêm tài khoản"))
            .into_any_element()
    }
}

/// How many messages came for an account that is not on screen.
fn unread_badge(unread: usize, cx: &gpui::App) -> Div {
    let text = badge_count_label(unread, 99);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(pt(if text.len() > 2 { 28.0 } else { 20.0 }))
        .h(pt(BADGE_PILL_HEIGHT))
        .rounded(pt(BADGE_PILL_HEIGHT * 0.5))
        .bg(palette(cx).danger)
        .role_text(TextRole::Caption)
        .text_color(white())
        .child(text)
}

fn separator(top: f32, bottom: f32, cx: &gpui::App) -> Div {
    div().flex_none().h(pt(1.0)).mt(pt(top)).mb(pt(bottom)).bg(palette(cx).border)
}

impl Render for AccountMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let workspace = self.workspace.read(cx);
        let account = workspace.account().clone();
        let (nav_width, feed) = (workspace.nav_width(), workspace.shows_feed(cx));
        let name = if account.name.is_empty() { "Người dùng Zalo".to_owned() } else { account.name };
        let dot = div().size(pt(7.6)).rounded(pt(3.8)).bg(pal.accent_online);
        let state = div().flex().items_center().gap(pt(8.0)).child(dot).child(label("Đang hoạt động"));
        let head = div()
            .flex()
            .flex_col()
            .gap(pt(8.0))
            .child(div().role_text(TextRole::Body).truncate().child(name))
            .child(state.text_color(pal.text_secondary))
            .children((!account.uin.is_empty()).then(|| caption(format!("UIN: {}", account.uin), cx)));
        let saved: Vec<AnyElement> =
            self.accounts.clone().iter().map(|saved| self.saved_account(saved, &account.uin, window, cx)).collect();
        let theme = if pal.is_dark {
            (lucide::SUN, "Chuyển giao diện Sáng")
        } else {
            (lucide::MOON, "Chuyển giao diện Tối")
        };
        let refresh = Self::item("menu-refresh", lucide::REFRESH, "Làm mới hội thoại", AccountMenuEvent::Refresh, cx);
        let framed = |button: FormButton, height: f32, event| {
            let pick = Self::pick(cx, event);
            let button = button.role(TextRole::Label).width(200.0).height(height).radius(7.0);
            button.on_click(move |event, window, cx| pick(event, window, cx))
        };
        let updates = self.workspace.read(cx).updates().read(cx);
        let (newer, text) = (updates.newer().is_some(), updates.menu_text());
        let glyph = if newer { lucide::PACKAGE_CHECK } else { lucide::REFRESH };
        let update = Self::item("menu-update", glyph, text.0, AccountMenuEvent::Update, cx);
        let update = update.second_line(text.1).height(42.0);
        let update = if newer { update.ink(pal.accent_online) } else { update };
        let items = div()
            .flex()
            .flex_col()
            .gap(pt(6.0))
            .child(Self::item("menu-profile", lucide::USER, "Thông tin cá nhân", AccountMenuEvent::Profile, cx))
            .child(Self::item("menu-code", lucide::QR_CODE, "Mã QR của tôi", AccountMenuEvent::OwnCode, cx))
            .child(Self::item("menu-manage", lucide::USERS, "Quản lý tài khoản", AccountMenuEvent::Manage, cx))
            .children(feed.then(|| {
                Self::item("menu-feed", lucide::NEWSPAPER, "Nhật ký & Hồ sơ Social", AccountMenuEvent::Feed, cx)
            }))
            .child(refresh.tooltip("Làm mới danh bạ, nhóm và tin nhắn mới từ máy chủ Zalo"))
            .child(Self::item("menu-theme", theme.0, theme.1, AccountMenuEvent::Theme, cx))
            .child(update);
        let wipe = FormButton::plain("menu-wipe", "Xoá dữ liệu tin nhắn cục bộ").ink(pal.text_secondary);
        let wipe = framed(wipe, 30.0, AccountMenuEvent::Wipe)
            .tooltip("Xoá zalo_history.db và threads_cache.json. Phiên đăng nhập giữ nguyên.");
        let leave = FormButton::soft_danger("menu-log-out", "Đăng xuất tài khoản");
        let leave = framed(leave, 30.0, AccountMenuEvent::LogOut);
        let quit = FormButton::plain("menu-quit", "Thoát hoàn toàn (Ctrl+Q)").glyph(lucide::X).ink(pal.text_secondary);
        let quit = framed(quit, 28.0, AccountMenuEvent::Quit);
        let own_area = (pt_px(nav_width, window), pt_px(ACCOUNT_BOTTOM, window));
        let outside = cx.listener(move |_, event: &MouseDownEvent, _, cx| {
            // A click on the account itself closes the menu too.
            if event.position.x > own_area.0 || event.position.y > own_area.1 {
                cx.emit(AccountMenuEvent::Closed);
            }
        });
        div()
            .id("account-menu")
            .role(Role::Dialog)
            .aria_label("Menu tài khoản")
            .track_focus(&self.focus)
            .absolute()
            .left(pt(nav_width + 6.0))
            .top(pt(TOP))
            .max_h(gpui::relative(0.93))
            .overflow_y_scroll()
            .w(pt(240.0))
            .p(pt(9.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .text_color(pal.text_primary)
            .occlude()
            .on_mouse_down_out(outside)
            .child(head)
            .child(separator(12.0, 13.0, cx))
            .child(caption("Tài khoản đã đăng nhập", cx).pb(pt(10.0)))
            .child(div().flex().flex_col().gap(pt(6.0)).children(saved).child(Self::add_account(window, cx)))
            .child(separator(12.0, 13.0, cx))
            .child(items)
            .child(separator(12.0, 13.0, cx))
            .child(wipe)
            .child(separator(12.0, 13.0, cx))
            .child(div().flex().flex_col().gap(pt(10.0)).child(leave).child(quit))
    }
}
