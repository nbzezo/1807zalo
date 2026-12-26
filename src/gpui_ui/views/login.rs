//! Login screen: QR code or password, and the accounts saved on this device.

use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    div, ease_in_out, img, px, Animation, AnimationExt, App, AppContext, ClipboardItem, Context, Div, Entity,
    EventEmitter, Image, ImageFormat, InteractiveElement, IntoElement, ParentElement, Pixels, Render, RenderImage,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Task, Window,
};
use gpui_component::input::{InputEvent, InputState};

use crate::account_manager::{self, AccountProfile};
use crate::app_core::app_icon::APP_ICON_PNG;
use crate::app_core::model::login::{LoginModel, LoginTab, QrVisualState};
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, soft_tint, view_size, white, Palette};
use crate::login_error::LoginFailure;
use crate::saved_accounts_cache::SavedAccountsCache;
use crate::text_norm::truncate_chars;
use crate::ui_core::login::{
    blur_qr_image, compute_login_layout, format_qr_error_summary, format_qr_remaining, quick_guide, LoginLayoutMetrics,
};
use crate::ui_core::lucide;
use crate::ui_core::title_bar;
use crate::ui_core::toast::ToastKind;
use crate::ui_core::type_scale::{self, TextRole};

/// Space between two rows, on top of the gap named at each place.
const ROW: f32 = 6.0;
const TAB_SLIDE: f32 = 0.16;
/// Least height of the left pane above its footer.
const BRAND_HEIGHT: f32 = 340.0;
/// Saved accounts scroll in a box this high when there are more than [`ACCOUNTS_SHOWN`].
const ACCOUNTS_HEIGHT: f32 = 216.0;
const ACCOUNTS_SHOWN: usize = 3;
const ADD_TITLE: &str = "Thêm tài khoản Zalo";
const SECOND: Duration = Duration::from_secs(1);

pub(super) static LOGO: LazyLock<Arc<Image>> =
    LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, APP_ICON_PNG.to_vec())));

pub enum LoginEvent {
    Toast(String, ToastKind),
    /// Sign in with an account saved on this device.
    OpenAccount(String),
    /// The saved account with this id is gone from this device.
    AccountDeleted(String),
}

/// A QR code as received, and drawn at the size it has on screen.
struct Picture {
    source: image::RgbaImage,
    drawn: Option<(u32, Arc<RenderImage>)>,
    /// Whether its dots keep sharp edges.
    sharp: bool,
}

impl Picture {
    fn new(source: image::RgbaImage, sharp: bool) -> Self {
        Self { source, drawn: None, sharp }
    }

    fn at(&mut self, side: Pixels, window: &mut Window, cx: &mut App) -> Arc<RenderImage> {
        let side = (f32::from(side) * window.scale_factor()).round().max(1.0) as u32;
        if let Some((_, drawn)) = self.drawn.as_ref().filter(|(drawn_side, _)| *drawn_side == side) {
            return drawn.clone();
        }
        self.release(window, cx);
        let filter = if self.sharp { image::imageops::Nearest } else { image::imageops::Triangle };
        let mut pixels = image::imageops::resize(&self.source, side, side, filter);
        // GPUI reads blue first.
        pixels.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
        let drawn = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
        self.drawn = Some((side, drawn.clone()));
        drawn
    }

    /// Free the copy on the graphics card.
    fn release(&mut self, window: &mut Window, cx: &mut App) {
        if let Some((_, old)) = self.drawn.take() {
            cx.drop_image(old, Some(window));
        }
    }
}

pub struct LoginView {
    model: LoginModel,
    /// The code as long as it logs in, and a blurred copy that stays behind the notices.
    code: Option<Picture>,
    blurred: Option<Picture>,
    phone: Entity<InputState>,
    password: Entity<InputState>,
    saved: SavedAccountsCache<AccountProfile>,
    /// Account to go back to, while one more is being added.
    adding_to: Option<String>,
    epoch: Instant,
    /// How long the tab marker slides; `None` without animations.
    slide: Option<Duration>,
    /// Whether the tab was changed, so that the marker slides only then.
    tab_changed: bool,
    clock: Option<Task<()>>,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<LoginEvent> for LoginView {}

impl LoginView {
    /// `speed` is the user's animation speed; `None` turns animations off.
    pub fn new(speed: Option<f32>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let phone = cx.new(|cx| InputState::new(window, cx).placeholder("Ví dụ: 0912345678"));
        let password = cx.new(|cx| InputState::new(window, cx).placeholder("Nhập mật khẩu Zalo").masked(true));
        let submit = cx.subscribe_in(&password, window, |view, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) && !view.phone.read(cx).value().trim().is_empty() {
                view.submit(window, cx);
            }
        });
        let redraw = [&phone, &password].map(|field| cx.observe(field, |_, _, cx| cx.notify()));
        let [phone_drawn, password_drawn] = redraw;
        let mut view = Self {
            model: LoginModel::default(),
            code: None,
            blurred: None,
            phone,
            password,
            saved: SavedAccountsCache::default(),
            adding_to: None,
            epoch: cx.background_executor().now(),
            slide: speed.map(|speed| Duration::from_secs_f32((TAB_SLIDE / speed).max(0.02))),
            tab_changed: false,
            clock: None,
            _subscriptions: [submit, phone_drawn, password_drawn],
        };
        view.load_accounts(cx);
        view
    }

    pub fn model(&self) -> &LoginModel {
        &self.model
    }

    /// Sign in one more account; `uin` is the one used until now.
    pub fn add_to(&mut self, uin: String, cx: &mut Context<Self>) {
        self.adding_to = Some(uin);
        cx.notify();
    }

    fn back_button(&self, cx: &mut Context<Self>) -> Option<FormButton> {
        let uin = self.adding_to.clone()?;
        let button = FormButton::raised("login-back", "Quay lại tài khoản hiện tại")
            .glyph(lucide::CHEVRON_LEFT)
            .role(TextRole::Label)
            .full_width()
            .height(34.0)
            .tooltip("Thoát thêm tài khoản và quay lại phiên đang dùng")
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(LoginEvent::OpenAccount(uin.clone()))));
        Some(button)
    }

    pub fn accounts(&self) -> &[AccountProfile] {
        self.saved.list()
    }

    fn now(&self, cx: &App) -> f64 {
        cx.background_executor().now().duration_since(self.epoch).as_secs_f64()
    }

    pub fn qr_ready(
        &mut self,
        timeout_secs: u64,
        picture: image::RgbaImage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drop_pictures(window, cx);
        self.blurred = Some(Picture::new(blur_qr_image(&picture), false));
        self.code = Some(Picture::new(picture, true));
        self.model.qr_ready(timeout_secs, self.now(cx));
        if self.clock.is_none() {
            self.clock = Some(cx.spawn(async move |view, cx| loop {
                cx.background_executor().timer(SECOND).await;
                if !view.update(cx, Self::tick).unwrap_or(false) {
                    break;
                }
            }));
        }
        cx.notify();
    }

    /// Count the code's time down. Returns whether to go on.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let counting = self.model.qr.remaining_secs(self.now(cx)).is_some();
        self.load_accounts(cx);
        cx.notify();
        if !counting {
            self.clock = None;
        }
        counting
    }

    pub fn qr_scanned(&mut self, name: String, cx: &mut Context<Self>) {
        self.model.qr.scanned(name);
        cx.notify();
    }

    pub fn qr_failed(&mut self, error: String, cx: &mut Context<Self>) {
        self.model.qr_failed(error);
        cx.notify();
    }

    pub fn failed(&mut self, failure: LoginFailure, cx: &mut Context<Self>) {
        self.model.failed(failure);
        cx.notify();
    }

    /// Opening a saved account failed, which also ended the login under way.
    pub fn switch_failed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.model.switch_failed();
        self.drop_retired_code(window, cx);
        cx.notify();
    }

    /// Wait for a code that somebody else asked for.
    pub fn wait(&mut self, status: String, window: &mut Window, cx: &mut Context<Self>) {
        self.model.qr.reset(status);
        self.drop_pictures(window, cx);
        cx.notify();
    }

    /// Ask for a new code, whatever is under way.
    pub fn restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.model.in_progress = false;
        self.request_code(window, cx);
    }

    fn request_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.request_qr() {
            self.drop_pictures(window, cx);
            cx.notify();
        }
    }

    fn drop_pictures(&mut self, window: &mut Window, cx: &mut App) {
        for mut picture in self.code.take().into_iter().chain(self.blurred.take()) {
            picture.release(window, cx);
        }
    }

    fn drop_retired_code(&mut self, window: &mut Window, cx: &mut App) {
        if !self.model.qr.has_code {
            if let Some(mut code) = self.code.take() {
                code.release(window, cx);
            }
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.in_progress {
            return;
        }
        self.model.phone = self.phone.read(cx).value().to_string();
        self.model.password = self.password.read(cx).value().to_string();
        self.model.submit_password();
        self.model.password.clear();
        self.drop_retired_code(window, cx);
        cx.notify();
    }

    fn pick_tab(&mut self, tab: LoginTab, cx: &mut Context<Self>) {
        self.tab_changed |= tab != self.model.tab;
        self.model.tab = tab;
        cx.notify();
    }

    /// Read the saved accounts in the background when the shown list is old or outdated.
    fn load_accounts(&mut self, cx: &mut Context<Self>) {
        let Some(ticket) = self.saved.request_now("") else {
            return;
        };
        let list = cx.background_spawn(async { account_manager::list_saved_accounts("") });
        cx.spawn(async move |view, cx| {
            let list = list.await;
            let _ = view.update(cx, |view, cx| {
                if view.saved.install_now(ticket, list) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn delete_account(&mut self, uin: &str, cx: &mut Context<Self>) {
        let (text, kind) = match account_manager::delete_saved_account(uin) {
            Ok(()) => {
                cx.emit(LoginEvent::AccountDeleted(uin.to_owned()));
                ("Đã xóa tài khoản đã lưu khỏi thiết bị".to_owned(), ToastKind::Info)
            }
            Err(e) => (format!("⚠️ {e}"), ToastKind::Warning),
        };
        cx.emit(LoginEvent::Toast(text, kind));
        self.saved.invalidate();
        self.load_accounts(cx);
    }

    fn brand_pane(&self, inner: f32, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let version = concat!("v", env!("CARGO_PKG_VERSION"));
        let names = div()
            .child(div().role_text(TextRole::Title).strong().text_color(pal.text_primary).child("1807zalo"))
            .child(div().pt(pt(ROW)).role_text(TextRole::Caption).text_color(pal.text_muted).child(version));
        let logo = img(LOGO.clone()).flex_none().size(pt(44.0));
        let details = if self.saved.list().is_empty() {
            self.quick_guide(pal)
        } else {
            self.saved_accounts(inner, pal, window, cx)
        };
        let (title, about) = if self.adding_to.is_some() {
            (ADD_TITLE, "Tài khoản hiện tại vẫn được giữ nguyên phiên hoạt động.")
        } else {
            ("Đăng nhập", "Nhẹ, bảo mật và đồng bộ tin nhắn thời gian thực.")
        };
        let back = self.back_button(cx).map(|back| div().pt(pt(16.0 + ROW)).child(back));
        let top = div()
            .min_h(pt(BRAND_HEIGHT))
            .pb(pt(22.0 + ROW))
            .child(div().flex().gap(pt(18.0)).child(logo).child(names))
            .child(heading(title, pal).pt(pt(18.0 + ROW)))
            .child(div().pt(pt(5.0 + ROW)).role_text(TextRole::Body).text_color(pal.text_secondary).child(about))
            .child(divider(pal).my(pt(16.0 + ROW)))
            .child(details)
            .children(back);
        let footer = div()
            .flex()
            .items_center()
            .gap(pt(12.0))
            .text_color(pal.text_muted)
            .child(icon(lucide::LOCK, 11.5))
            .child(div().role_text(TextRole::Caption).child("Phiên đăng nhập lưu riêng trên thiết bị này"));
        div().child(top).child(footer)
    }

    fn quick_guide(&self, pal: &Palette) -> Div {
        let qr = self.model.tab == LoginTab::QrCode;
        let (title, steps) = quick_guide(qr);
        let rows = steps.map(|(badge, text)| {
            let size = if qr { 11.5 } else { 12.5 };
            let badge = if qr { div().sized_text(size).strong().child(badge) } else { icon(badge, size) };
            div()
                .flex()
                .items_center()
                .gap(pt(16.0))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(pt(22.0))
                        .rounded(pt(6.0))
                        .border(pt(1.0))
                        .border_color(pal.border)
                        .bg(pal.bg_elevated)
                        .text_color(pal.text_secondary)
                        .child(badge),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .mr(pt(-6.0))
                        .role_text(TextRole::Label)
                        .text_color(pal.text_secondary)
                        .child(text),
                )
        });
        div()
            .child(div().role_text(TextRole::Label).strong().text_color(pal.text_primary).child(title))
            .child(div().flex().flex_col().pt(pt(10.0 + ROW)).gap(pt(9.0 + ROW)).children(rows))
    }

    fn saved_accounts(&self, width: f32, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let accounts = self.saved.list().to_vec();
        let scrolls = accounts.len() > ACCOUNTS_SHOWN;
        let rows: Vec<_> = accounts.iter().map(|account| Self::account(account, width, pal, window, cx)).collect();
        let list = div()
            .id("login-accounts")
            .flex()
            .flex_col()
            .mt(pt(10.0 + ROW))
            .mr(pt(2.0))
            .gap(pt(2.0 * ROW))
            .when(scrolls, |list| list.max_h(pt(ACCOUNTS_HEIGHT)).overflow_y_scroll())
            .children(rows);
        div()
            .child(div().role_text(TextRole::Label).strong().text_color(pal.text_primary).child("Tài khoản đã lưu"))
            .child(
                div()
                    .pt(pt(2.0 + ROW))
                    .role_text(TextRole::Caption)
                    .text_color(pal.text_muted)
                    .child("Chọn để đăng nhập nhanh không cần quét QR"),
            )
            .child(list)
    }

    fn account(
        account: &AccountProfile,
        width: f32,
        pal: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let compact = width < 305.0;
        let max_chars = match width {
            w if w < 280.0 => 13,
            w if w < 330.0 => 17,
            _ => 22,
        };
        let name = truncate_chars(&account.display_name, max_chars).into_owned();
        let detail = truncate_chars(&account.subtitle(), max_chars + 2).into_owned();
        let texts = div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .child(div().role_text(TextRole::Label).text_color(pal.text_primary).child(name))
            .child(div().pt(pt(ROW)).role_text(TextRole::Caption).text_color(pal.text_muted).child(detail));
        let uin = account.uin.clone();
        let open = FormButton::primary(id("open", &uin), if compact { "Mở" } else { "Đăng nhập" }, true)
            .role(TextRole::Label)
            .radius(6.0)
            .width(if compact { 54.0 } else { 82.0 })
            .height(30.0)
            .tooltip("Đăng nhập ngay bằng phiên đã lưu")
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(LoginEvent::OpenAccount(uin.clone()))));
        let uin = account.uin.clone();
        let hint = "Xóa tài khoản này khỏi thiết bị";
        let delete = Press::new(id("delete", &uin), hint)
            .tooltip(Some(hint.into()))
            .on_click(Some(std::rc::Rc::new(cx.listener(move |view, _, _, cx| view.delete_account(&uin, cx)))))
            .render(window, cx)
            .justify_center()
            .size(pt(30.0))
            .border(pt(1.0))
            .border_color(gpui::transparent_black())
            .text_color(pal.text_muted)
            .hover(|style| {
                style
                    .bg(soft_tint(pal, pal.danger))
                    .border_color(soft_stroke(pal, pal.danger))
                    .text_color(pal.danger_text)
            })
            .child(icon(lucide::TRASH_2, 13.5));
        div()
            .flex()
            .flex_none()
            .items_center()
            .px(pt(11.0))
            .py(pt(9.0))
            .rounded(pt(8.0))
            .border(pt(1.0))
            .border_color(pal.border)
            .bg(pal.bg_input)
            .child(photo(&account.display_name, false, account.avatar.as_deref(), 34.0, cx))
            .child(texts.pl(pt(10.0)))
            .child(open)
            .child(div().pl(pt(8.0)).child(delete))
    }

    fn auth_pane(
        &mut self,
        metrics: LoginLayoutMetrics,
        inner: f32,
        pal: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let content = match self.model.tab {
            LoginTab::QrCode => self.qr_panel(metrics, inner, pal, window, cx),
            LoginTab::Password => self.password_form(inner, pal, window, cx),
        };
        div().child(self.tabs(inner, pal, window, cx)).child(content.pt(pt(18.0 + ROW)))
    }

    fn tabs(&self, inner: f32, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const HEIGHT: f32 = 34.0;
        let track = (inner - 8.0).max(120.0);
        let width = ((track - 4.0) / 2.0).max(60.0);
        let far = track - width;
        let password = self.model.tab == LoginTab::Password;
        let end = if password { far } else { 0.0 };
        let marker = div().absolute().top_0().left(pt(end)).h(pt(HEIGHT)).w(pt(width)).rounded(pt(8.0)).bg(pal.primary);
        let marker = match self.slide.filter(|_| self.tab_changed) {
            Some(slide) => {
                let animation = Animation::new(slide).with_easing(ease_in_out);
                let slid = move |marker: Div, done: f32| {
                    marker.left(pt(if password { far * done } else { far * (1.0 - done) }))
                };
                marker.with_animation(("login-tab-marker", usize::from(password)), animation, slid).into_any_element()
            }
            None => marker.into_any_element(),
        };
        let tab = |tab: LoginTab, title: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            let selected = self.model.tab == tab;
            Press::new(title, title)
                .toggle(gpui::accesskit::Role::Button, selected)
                .radius(8.0)
                .on_click(Some(std::rc::Rc::new(cx.listener(move |view, _, _, cx| view.pick_tab(tab, cx)))))
                .render(window, cx)
                .justify_center()
                .h(pt(HEIGHT))
                .w(pt(width))
                .role_text(TextRole::Body)
                .strong()
                .text_color(if selected { pal.primary_fg } else { pal.text_secondary })
                .when(!selected, |el| el.hover(|style| style.text_color(pal.text_primary)))
                .child(title)
        };
        let qr = tab(LoginTab::QrCode, "Quét mã QR", window, cx);
        let phone = tab(LoginTab::Password, "Số điện thoại", window, cx);
        div().p(pt(4.0)).rounded(pt(11.0)).bg(pal.bg_input_track).child(
            div().relative().flex().justify_between().w(pt(track)).h(pt(HEIGHT)).child(marker).child(qr).child(phone),
        )
    }

    fn qr_panel(
        &mut self,
        metrics: LoginLayoutMetrics,
        inner: f32,
        pal: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let side = metrics.qr_box_side;
        let remaining = self.model.qr.remaining_secs(self.now(cx));
        let panel = div().flex().flex_col().items_center().text_center();
        let status = |text: SharedString, color| {
            div().pt(pt(12.0 + ROW)).max_w_full().role_text(TextRole::Label).text_color(color).child(text)
        };
        let code = self.code.as_mut().filter(|_| self.model.qr.state == QrVisualState::Ready);
        let code = code.map(|code| code.at(pt_px(metrics.qr_img_side, window), window, cx));
        if let Some(code) = code {
            let left = remaining.map(|secs| {
                let color = if secs <= 20 { pal.danger_text } else { pal.text_muted };
                let text = format!("Hiệu lực còn {}", format_qr_remaining(secs));
                glyph_line(lucide::CLOCK, text, TextRole::Label).pt(pt(4.0 + ROW)).text_color(color)
            });
            let refresh = self.new_code_button("login-refresh", "Làm mới mã QR", inner, 36.0, cx);
            return panel
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(pt(inner))
                        .h(pt(metrics.qr_img_side + 24.0))
                        .rounded(pt(12.0))
                        .border(pt(1.0))
                        .border_color(pal.border)
                        .bg(white())
                        .child(img(code).size(pt(metrics.qr_img_side))),
                )
                .child(status(self.model.qr.status.clone().into(), pal.text_secondary))
                .children(left)
                .child(div().pt(pt(12.0 + ROW)).child(refresh));
        }
        match self.model.qr.state {
            QrVisualState::ExpiredOrFailed => {
                let (title, hint, detail) = format_qr_error_summary(&self.model.qr.status);
                let card = notice_card(side, 124.0, pal);
                let retry = FormButton::primary("login-retry", "Tải mã mới", true)
                    .glyph(lucide::REFRESH)
                    .role(TextRole::Label)
                    .width(card.inner)
                    .height(34.0)
                    .enabled(!self.model.in_progress)
                    .on_click(cx.listener(|view, _, window, cx| view.request_code(window, cx)));
                let body = card
                    .element
                    .child(notice_title(title, pal))
                    .child(notice_hint(hint.into(), pal))
                    .child(div().pt(pt(10.0 + ROW)).child(retry));
                panel
                    .child(self.covered_code(side, pal, window, cx).child(body))
                    .child(status(detail.into(), pal.danger_text))
            }
            QrVisualState::Scanned => {
                let check = div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(pt(28.0))
                    .rounded(pt(14.0))
                    .bg(pal.accent_online)
                    .text_color(pal.primary_fg)
                    .child(icon(lucide::CHECK, 14.0));
                let hint = format!("Bấm Đăng nhập trên điện thoại ({})", self.model.qr.scanned_name);
                let body = notice_card(side, 118.0, pal)
                    .element
                    .child(check)
                    .child(notice_title("Đã quét mã QR", pal).pt(pt(6.0 + ROW)))
                    .child(notice_hint(hint.into(), pal));
                let other = self.new_code_button("login-other", "Dùng mã QR khác", inner, 34.0, cx);
                panel
                    .child(self.covered_code(side, pal, window, cx).child(body))
                    .child(div().pt(pt(12.0 + ROW)).child(other))
            }
            QrVisualState::Loading | QrVisualState::Ready => {
                let line = type_scale::size(TextRole::Body) * crate::gpui_ui::fonts::line_ratio();
                let mark = icon(lucide::REFRESH, 18.0).absolute().left_0().right_0().w_full();
                let waiting = qr_box(side, pal)
                    .bg(pal.bg_input_track)
                    .child(mark.top(pt(side * 0.5 - 14.0 - 9.0 - 1.0 - 18.0 * 0.1325)).text_color(pal.text_muted))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(pt((side - line) * 0.5 + 12.0 - 1.0))
                            .role_text(TextRole::Body)
                            .text_color(pal.text_secondary)
                            .child("Đang tạo mã QR…"),
                    );
                panel.child(waiting).child(status(self.model.qr.status.clone().into(), pal.text_secondary))
            }
        }
    }

    fn new_code_button(
        &self,
        id: &'static str,
        text: &'static str,
        inner: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> FormButton {
        FormButton::plain(id, text)
            .glyph(lucide::REFRESH)
            .width(inner.min(220.0))
            .height(height)
            .enabled(!self.model.in_progress)
            .on_click(cx.listener(|view, _, window, cx| view.request_code(window, cx)))
    }

    /// The box of the code while it cannot be scanned, for a notice on top.
    fn covered_code(&mut self, side: f32, pal: &Palette, window: &mut Window, cx: &mut App) -> Div {
        let Some(blurred) = self.blurred.as_mut() else {
            return qr_box(side, pal).bg(pal.bg_input_track);
        };
        let picture = blurred.at(pt_px(side - 24.0, window), window, cx);
        let veil = pal.bg_elevated.opacity(if pal.is_dark { 172.0 } else { 190.0 } / 255.0);
        qr_box(side, pal)
            .bg(white())
            .child(img(picture).absolute().top(pt(11.0)).left(pt(11.0)).size(pt(side - 24.0)))
            .child(div().absolute().inset_0().rounded(pt(11.0)).bg(veil))
    }

    fn password_form(&self, inner: f32, pal: &Palette, _: &mut Window, cx: &mut Context<Self>) -> Div {
        let label =
            |text: &'static str| div().role_text(TextRole::Label).strong().text_color(pal.text_secondary).child(text);
        let field = |state, name| div().pt(pt(4.0 + ROW)).child(TextField::new(state, name).height(34.0));
        let model = &self.model;
        let status = (!model.status.is_empty()).then(|| {
            let (fill, border, color) = if model.in_progress {
                (pal.bg_input_track, pal.border, pal.text_secondary)
            } else {
                (soft_tint(pal, pal.danger), soft_stroke(pal, pal.danger), pal.danger_text)
            };
            let copy = model.failure_detail().map(|detail| {
                let detail = detail.to_owned();
                FormButton::raised("login-copy-detail", "Sao chép chi tiết kỹ thuật")
                    .small()
                    .role(TextRole::Caption)
                    .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(detail.clone())))
            });
            div()
                .px(pt(9.0))
                .py(pt(7.0))
                .mb(pt(12.0 + ROW))
                .rounded(pt(8.0))
                .border(pt(1.0))
                .border_color(border)
                .bg(fill)
                .role_text(TextRole::Label)
                .text_color(color)
                .child(SharedString::from(model.status.clone()))
                .children(copy.map(|copy| div().flex().pt(pt(ROW)).child(copy)))
        });
        let text = if model.in_progress { "Đang đăng nhập…" } else { "Đăng nhập" };
        let submit = FormButton::primary("login-submit", text, true)
            .width(inner)
            .height(38.0)
            .align_left()
            .enabled(!model.in_progress)
            .on_click(cx.listener(|view, _, window, cx| view.submit(window, cx)));
        div()
            .child(label("Số điện thoại"))
            .child(field(&self.phone, "Số điện thoại"))
            .child(label("Mật khẩu").pt(pt(12.0 + ROW)))
            .child(field(&self.password, "Mật khẩu").pb(pt(14.0 + ROW)))
            .children(status)
            .child(submit)
            .child(
                div()
                    .pt(pt(10.0 + ROW))
                    .role_text(TextRole::Caption)
                    .text_color(pal.text_muted)
                    .child("Mẹo: Quét mã QR nhanh hơn và ổn định hơn trên máy mới."),
            )
    }

    fn two_columns(
        &mut self,
        metrics: LoginLayoutMetrics,
        pal: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pad = |pane: Div| pane.flex_none().px(pt(metrics.pane_pad_x)).py(pt(metrics.pane_pad_y));
        let brand = self.brand_pane((metrics.left_w - metrics.pane_pad_x * 2.0).max(160.0), pal, window, cx);
        let auth = self.auth_pane(metrics, (metrics.right_w - metrics.pane_pad_x * 2.0).max(180.0), pal, window, cx);
        div()
            .relative()
            .flex()
            .child(pad(div()).w(pt(metrics.left_w)).rounded_l(pt(12.0)).bg(pal.bg_sidebar).child(brand))
            .child(div().flex_none().w(pt(1.0)).bg(pal.border))
            .child(pad(div()).w(pt(metrics.right_w)).rounded_r(pt(12.0)).bg(pal.bg_elevated).child(auth))
            .child(div().absolute().inset_0().rounded(pt(12.0)).border(pt(1.0)).border_color(pal.border))
    }

    fn one_column(
        &mut self,
        metrics: LoginLayoutMetrics,
        pal: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let inner = (metrics.shell_w - metrics.pane_pad_x * 2.0).max(140.0);
        let (title, about) = if self.adding_to.is_some() {
            (ADD_TITLE, "Tài khoản hiện tại vẫn được giữ nguyên")
        } else {
            ("1807zalo", "Nhẹ, bảo mật và đồng bộ thời gian thực")
        };
        let names = div()
            .child(heading(title, pal))
            .child(div().pt(pt(ROW)).role_text(TextRole::Label).text_color(pal.text_secondary).child(about));
        let logo = img(LOGO.clone()).flex_none().size(pt(36.0));
        let auth = self.auth_pane(metrics, inner, pal, window, cx);
        let back = self.back_button(cx).map(|back| div().pt(pt(14.0 + ROW)).child(back));
        let accounts = (!self.saved.list().is_empty()).then(|| {
            let accounts = self.saved_accounts(inner, pal, window, cx);
            div().pt(pt(14.0 + ROW)).child(divider(pal)).child(accounts.pt(pt(12.0 + ROW)))
        });
        div()
            .px(pt(metrics.pane_pad_x - 1.0))
            .py(pt(metrics.pane_pad_y - 1.0))
            .rounded(pt(12.0))
            .border(pt(1.0))
            .border_color(pal.border)
            .bg(pal.bg_elevated)
            .child(div().flex().gap(pt(18.0)).child(logo).child(names))
            .child(divider(pal).mt(pt(12.0 + ROW)).mb(pt(14.0 + ROW)))
            .child(auth)
            .children(back)
            .children(accounts)
    }
}

impl Render for LoginView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let (width, height) = view_size(window);
        let metrics = compute_login_layout(width, height - title_bar::HEIGHT);
        let (card, top) = if metrics.two_column {
            (self.two_columns(metrics, &pal, window, cx), metrics.top_pad + 9.0)
        } else {
            (self.one_column(metrics, &pal, window, cx), metrics.top_pad)
        };
        div()
            .id("login-screen")
            .flex()
            .flex_col()
            .items_center()
            .size_full()
            .overflow_y_scroll()
            .bg(pal.bg_chat_canvas)
            .child(card.flex_none().w(pt(metrics.shell_w)).mt(pt(top)).mb(pt(24.0)))
    }
}

/// Outline around something drawn in [`soft_tint`].
fn soft_stroke(pal: &Palette, accent: gpui::Hsla) -> gpui::Hsla {
    accent.opacity(if pal.is_dark { 0.42 } else { 0.30 })
}

fn id(action: &str, uin: &str) -> SharedString {
    format!("login-{action}-{uin}").into()
}

fn heading(text: &'static str, pal: &Palette) -> Div {
    div().role_text(TextRole::Heading).strong().text_color(pal.text_primary).child(text)
}

fn divider(pal: &Palette) -> Div {
    div().h(px(1.0)).bg(pal.border)
}

/// An icon before a line of text, as wide apart as two spaces.
fn glyph_line(glyph: &'static str, text: String, role: TextRole) -> Div {
    let size = type_scale::size(role);
    div().flex().items_center().gap(pt(size * 0.5)).role_text(role).child(icon(glyph, size)).child(text)
}

fn qr_box(side: f32, pal: &Palette) -> Div {
    div().relative().flex_none().size(pt(side)).rounded(pt(12.0)).border(pt(1.0)).border_color(pal.border)
}

struct NoticeCard {
    element: Div,
    inner: f32,
}

/// Card over a code that cannot be scanned; `height` is about what it takes up.
fn notice_card(side: f32, height: f32, pal: &Palette) -> NoticeCard {
    let width = (side - 36.0).clamp(148.0, 196.0);
    let element = div()
        .absolute()
        .top(pt(((side - height) * 0.5).max(12.0) - 1.0))
        .left(pt(((side - width) * 0.5).max(8.0) - 1.0))
        .w(pt(width))
        .flex()
        .flex_col()
        .items_center()
        .px(pt(13.0))
        .py(pt(11.0))
        .rounded(pt(12.0))
        .border(pt(1.0))
        .border_color(pal.border)
        .bg(pal.bg_elevated);
    NoticeCard { element, inner: (width - 28.0).max(120.0) }
}

fn notice_title(text: &'static str, pal: &Palette) -> Div {
    div().role_text(TextRole::Body).strong().text_color(pal.text_primary).child(text)
}

fn notice_hint(text: SharedString, pal: &Palette) -> Div {
    div().pt(pt(3.0 + ROW)).role_text(TextRole::Label).text_color(pal.text_secondary).child(text)
}
