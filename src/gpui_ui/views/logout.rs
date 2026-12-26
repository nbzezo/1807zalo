//! What the window asks before the user is logged out.

use gpui::{div, App, ClickEvent, ParentElement, Styled, Window};

use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, view_size};
use crate::ui_core::type_scale::TextRole;

const TITLE: &str = "Xác nhận đăng xuất";
const ABOUT: &str = "Phiên đăng nhập và lịch sử trò chuyện vẫn được lưu trong danh sách tài khoản trên thiết bị để bạn có thể đăng nhập lại chỉ với 1 cú nhấp mà không cần quét lại mã QR.";

/// `name`: the name of the account, if it has one.
pub fn question(
    name: &str,
    leave: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    stay: impl Fn(&ClickEvent, &mut Window, &mut App) + Clone + 'static,
    window: &Window,
    cx: &App,
) -> FloatingWindow {
    let pal = palette(cx);
    let (width, height) = view_size(window);
    let account = if name.trim().is_empty() {
        "tài khoản hiện tại".to_owned()
    } else {
        format!("tài khoản \"{name}\"")
    };
    let button = |button: FormButton, width: f32| button.role(TextRole::Label).radius(7.0).width(width).height(32.0);
    let leave = button(FormButton::soft_danger("confirm-log-out", "Đăng xuất"), 140.0).on_click(leave);
    let back = button(FormButton::plain("stay-logged-in", "Hủy"), 105.0).ink(pal.text_secondary).on_click(stay.clone());
    let asked = div()
        .child(div().role_text(TextRole::Body).child(format!("Bạn có chắc chắn muốn đăng xuất khỏi {account}?")))
        .child(div().pt(pt(12.0)).role_text(TextRole::Label).text_color(pal.text_secondary).child(ABOUT))
        .child(div().flex().flex_wrap().gap(pt(8.0)).pt(pt(20.0)).child(leave).child(back));
    let size = ((width - 24.0).clamp(260.0, 390.0), (height - 32.0).clamp(165.0, 220.0));
    FloatingWindow::new("log-out-window", TITLE, asked, stay).sized(size.0, size.1)
}
