//! "Thiết bị đang đăng nhập" in the settings: the phone and the computers of the account.

use gpui::{div, AnyElement, App, Context, Div, IntoElement, ParentElement, Styled};

use super::settings::SettingsWindow;
use super::settings_rows::{accent_button, body, button, caption, card, label, parted, LINE};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, soft_tint};
use crate::linked_devices::LinkedDevices;
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

const TITLE: &str = "Thiết bị đang đăng nhập";
const GLYPH: f32 = 17.0;

/// A device: what it is, what is known of it, and what stands at the end of its row.
fn device(glyph: &'static str, name: String, about: &str, end: Option<Div>, cx: &App) -> AnyElement {
    let pal = palette(cx);
    let sign = div().flex().flex_none().items_center().justify_center().size(pt(34.0)).rounded(pt(9.0));
    let sign = sign.bg(pal.bg_input_track).text_color(pal.text_secondary).child(icon(glyph, GLYPH));
    let words = div().flex().flex_col().flex_1().min_w_0().gap(pt(3.0)).child(body(name).truncate());
    let words = words.child(caption(about.to_owned(), cx));
    div().flex().items_center().gap(pt(14.0)).py(pt(4.0)).child(sign).child(words).children(end).into_any_element()
}

/// When the link of a device ends, in words.
fn until(until_ms: i64) -> String {
    match crate::clock::local_datetime(until_ms).filter(|_| until_ms > 0) {
        Some(at) => format!("Đã liên kết · hết hạn {}", at.format("%d/%m/%Y")),
        None => "Đã liên kết".to_owned(),
    }
}

impl SettingsWindow {
    /// The section with its button to read the list again.
    pub(super) fn devices(&self, cx: &mut Context<Self>) -> Div {
        let read = &self.workspace.read(cx).desk.devices;
        let (is_reading, error) = (read.is_reading(), read.error().map(str::to_owned));
        let known = read.known().cloned();
        let again = accent_button("devices-again", if is_reading { "Đang tải…" } else { "Làm mới" });
        let again = again.letter(lucide::REFRESH).on_click(cx.listener(|view, _, _, cx| {
            view.workspace.update(cx, |page, cx| page.read_devices(cx));
        }));
        let about = "Điện thoại và máy tính đang dùng tài khoản này";
        let top = div().flex().items_center().justify_between().min_h(pt(LINE)).child(label(TITLE)).child(again);
        let heading = div()
            .relative()
            .flex()
            .flex_col()
            .pb(pt(12.0))
            .gap(pt(8.0))
            .child(self.anchor(TITLE))
            .child(top)
            .child(caption(about, cx));
        let mut rows: Vec<AnyElement> = known.iter().filter_map(|devices| Self::phone(devices, cx)).collect();
        rows.push(Self::this_device(cx));
        rows.extend(known.iter().flat_map(|devices| Self::others(devices, cx)));
        if let Some(error) = error {
            let retry = button("devices-retry", "Thử lại").on_click(cx.listener(|view, _, _, cx| {
                view.workspace.update(cx, |page, cx| page.read_devices(cx));
            }));
            let told = label(format!("Chưa tải được danh sách. {error}")).text_color(palette(cx).danger_text);
            let row = div().flex().items_center().justify_between().gap(pt(12.0));
            rows.push(row.child(told.flex_1().min_w_0()).child(retry).into_any_element());
        }
        rows.push(Self::unknown_help(cx));
        div().flex().flex_col().child(heading).child(parted(card(cx), rows, cx))
    }

    fn phone(devices: &LinkedDevices, cx: &App) -> Option<AnyElement> {
        let about = "Điện thoại đăng ký tài khoản";
        devices.has_phone.then(|| device(lucide::SMARTPHONE, "Điện thoại chính".to_owned(), about, None, cx))
    }

    fn this_device(cx: &App) -> AnyElement {
        let pal = palette(cx);
        let tag = div().flex_none().px(pt(8.0)).py(pt(2.0)).rounded(pt(6.0)).bg(soft_tint(&pal, pal.primary));
        let tag = tag.role_text(TextRole::Caption).text_color(pal.primary_text).child("Máy này");
        device(lucide::MONITOR, "1807zalo".to_owned(), "Đang hoạt động", Some(tag), cx)
    }

    fn others(devices: &LinkedDevices, cx: &App) -> Vec<AnyElement> {
        let (named, unnamed) = devices.named();
        let mut rows: Vec<_> = named
            .into_iter()
            .map(|one| device(lucide::GLOBE, one.name.clone(), &until(one.until_ms), None, cx))
            .collect();
        if unnamed > 0 {
            let about = "Có thể gồm cả máy này. Zalo không cho biết đó là máy nào.";
            rows.push(device(lucide::INFO, format!("{unnamed} máy tính đã liên kết"), about, None, cx));
        }
        rows
    }

    /// What to do about a device nobody knows.
    fn unknown_help(cx: &App) -> AnyElement {
        let steps = [
            "1. Mở Zalo trên điện thoại, vào Cài đặt, mục Tài khoản và bảo mật.",
            "2. Đăng xuất thiết bị lạ ở đó.",
            "3. Đổi mật khẩu Zalo.",
        ];
        let end = "1807zalo chỉ xem được danh sách, không đăng xuất hộ thiết bị khác.";
        div()
            .flex()
            .flex_col()
            .gap(pt(4.0))
            .child(label("Không nhận ra một thiết bị?").strong())
            .children(steps.map(|step| caption(step, cx)))
            .child(caption(end, cx))
            .into_any_element()
    }
}
