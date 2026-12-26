//! Page of the settings about the room that the app takes on the disk.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, relative, AnyElement, AppContext, Context, Div, Hsla, InteractiveElement, IntoElement, ParentElement, Styled,
    Window,
};

use super::settings::{SettingsEvent, SettingsWindow};
use super::settings_rows::{body, button, caption, card, divider, label, LINE, ROW_GAP};
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::paint;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::tooltip;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, soft_tint};
use crate::storage_manager::{
    clear_all_caches, ensure_media_category_dir, format_bytes, is_scanning, latest_snapshot, open_in_file_manager,
    storage_root, trigger_scan, MediaCategory, StorageSnapshot,
};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

const CLEAR: &str = "Dọn dẹp bộ nhớ đệm";
const MEDIA: &str = "Tin nhắn media";

/// Row about one kind of data: what it is, and how much there is at its right.
fn kind(glyph: impl IntoElement, title: &'static str, about: &'static str, end: Div, cx: &gpui::App) -> Div {
    let glyph = div().flex().flex_none().items_center().justify_center().size(pt(28.0)).child(glyph);
    let texts =
        div().flex().flex_col().flex_1().min_w_0().gap(pt(ROW_GAP)).child(body(title)).child(caption(about, cx));
    div().flex().items_center().w_full().gap(pt(12.0)).child(glyph).child(texts).child(end.flex_none())
}

fn legend(color: Hsla, name: &'static str) -> Div {
    let mark = div().flex_none().size(pt(10.0)).rounded(pt(2.0)).bg(color);
    div().flex().items_center().gap(pt(8.0)).child(mark).child(label(name))
}

impl SettingsWindow {
    pub(super) fn storage(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let used = latest_snapshot().unwrap_or_default();
        let overview = self.disk_use(&used, window, cx);
        let kinds = div()
            .flex()
            .flex_col()
            .gap(pt(16.0))
            .child(self.media(&used, window, cx))
            .child(self.cache(&used, window, cx))
            .child(self.system_data(&used, cx))
            .child(self.counted_at(&used, window, cx));
        let sections = [
            self.section("Tổng quan dung lượng", None, overview, cx),
            self.section("Chi tiết dữ liệu lưu trên máy", None, kinds, cx),
        ];
        sections.map(IntoElement::into_any_element).into()
    }

    fn disk_use(&self, used: &StorageSnapshot, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let others = pal.text_muted.opacity(0.55);
        let root = if used.storage_root.as_os_str().is_empty() { storage_root() } else { used.storage_root.clone() };
        let root = root.display().to_string();
        let place = if used.drive_label.is_empty() { root.clone() } else { used.drive_label.clone() };
        let size =
            div().role_text(TextRole::Heading).text_color(pal.primary).child(format_bytes(used.zalo_total_bytes));
        let total = label("Dữ liệu Zalo đang dùng").text_color(pal.text_secondary);
        let total = div().flex().flex_col().gap(pt(ROW_GAP)).child(total).child(size);
        let change = button("move-storage", "Thay đổi vị trí")
            .tooltip(format!("Thư mục gốc hiện tại:\n{root}"))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::MoveStorage)));
        let place = label(format!("Vị trí lưu trữ: {place}")).text_color(pal.text_secondary);
        let place = tooltip::attach(place.id("storage-place"), "storage-place".into(), root.into(), window, cx);

        let part = |bytes: u64| bytes as f32 / used.disk_total_bytes.max(1) as f32;
        let ours = if used.zalo_total_bytes == 0 || used.disk_total_bytes == 0 {
            0.0
        } else {
            part(used.zalo_total_bytes).max(4.0 / self.card.max(4.0)).min(1.0)
        };
        let taken = used.disk_total_bytes.saturating_sub(used.disk_free_bytes);
        let rest = part(taken.saturating_sub(used.zalo_total_bytes)).min(1.0 - ours);
        let fill = |width: f32, color: Hsla| {
            div().absolute().top_0().left_0().h_full().w(relative(width)).rounded(pt(5.0)).bg(color)
        };
        let has_others = rest * self.card > 0.5;
        let bar = div()
            .relative()
            .w_full()
            .h(pt(10.0))
            .rounded(pt(5.0))
            .overflow_hidden()
            .bg(pal.bg_input_track)
            .when(has_others, |el| el.child(fill(ours + rest, others)))
            .when(ours > 0.0, |el| el.child(fill(ours, pal.primary).when(has_others, |el| el.rounded_r(pt(0.0)))));
        let free =
            (used.disk_total_bytes > 0).then(|| caption(format!("{} trống", format_bytes(used.disk_free_bytes)), cx));
        let names = div()
            .flex()
            .gap(pt(18.0))
            .text_color(pal.text_secondary)
            .child(legend(pal.primary, "Zalo"))
            .child(legend(others, "Ứng dụng khác"));
        card(cx)
            .child(div().flex().items_center().justify_between().gap(pt(8.0)).child(total).child(change))
            .child(div().pt(pt(10.0)).child(place))
            .child(div().pt(pt(14.0)).child(bar))
            .child(
                div().flex().items_center().justify_between().min_h(pt(LINE)).mt(pt(12.0)).child(names).children(free),
            )
    }

    fn media(&self, used: &StorageSnapshot, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let open = self.media_open;
        let mark = if open { lucide::CHEVRON_DOWN } else { lucide::CHEVRON_RIGHT };
        let mark = div().flex().items_center().justify_center().size(pt(24.0)).child(icon(mark, 14.5));
        let end = div().flex().items_center().gap(pt(14.0)).child(body(format_bytes(used.media_total_bytes)));
        let end = end.child(mark.text_color(pal.text_secondary));
        let glyph = icon(lucide::IMAGE, 16.5).text_color(pal.text_secondary);
        let about = "Ảnh, video, tệp và tin nhắn thoại lưu trên máy này";
        let head = Press::new("storage-media", MEDIA)
            .expanded(open)
            .radius(8.0)
            .on_click(Some(std::rc::Rc::new(cx.listener(|view, _, _, cx| {
                view.media_open = !view.media_open;
                cx.notify();
            }))))
            .render(window, cx)
            .w_full()
            .hover(|style| style.bg(pal.bg_hover))
            .child(kind(glyph, MEDIA, about, end, cx));
        let rows = [
            (MediaCategory::Photos, lucide::IMAGE, used.media_photos_bytes),
            (MediaCategory::Videos, lucide::FILM, used.media_videos_bytes),
            (MediaCategory::Files, lucide::FILE_TEXT, used.media_files_bytes),
            (MediaCategory::Voices, lucide::MIC, used.media_voices_bytes),
        ];
        let rows = rows.map(|(category, glyph, bytes)| {
            let open = FormButton::filled(category.folder_name(), "Mở")
                .letter(lucide::FOLDER_OPEN)
                .role(TextRole::Label)
                .radius(6.0)
                .width(66.0)
                .height(26.0)
                .on_click(cx.listener(move |view, _, _, _| {
                    open_in_file_manager(&ensure_media_category_dir(&view.uin, category));
                }));
            let glyph =
                div().flex().flex_none().items_center().justify_center().size(pt(20.0)).child(icon(glyph, 13.5));
            let size = label(format_bytes(bytes)).text_color(pal.text_secondary);
            div()
                .flex()
                .items_center()
                .gap(pt(8.0))
                .child(glyph.text_color(pal.text_secondary))
                .child(label(category.label_vi()).flex_1())
                .child(size)
                .child(div().pl(pt(8.0)).child(open))
        });
        let rows = open.then(|| div().flex().flex_col().gap(pt(14.0)).children(rows));
        card(cx).child(head).when_some(rows, |el, rows| el.child(divider(cx)).child(rows))
    }

    fn cache(&self, used: &StorageSnapshot, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let clear = Press::new("clear-cache", CLEAR)
            .tooltip(Some(CLEAR.into()))
            .radius(6.0)
            .on_click(Some(std::rc::Rc::new(cx.listener(|view, _, _, cx| view.clear_caches(cx)))))
            .render(window, cx)
            .justify_center()
            .size(pt(28.0))
            .text_color(pal.text_secondary)
            .hover(|style| style.bg(soft_tint(&pal, pal.danger)).text_color(pal.danger_text))
            .child(icon(lucide::TRASH_2, 15.0));
        let end = div().flex().items_center().gap(pt(14.0)).child(body(format_bytes(used.cache_bytes))).child(clear);
        let about = "Dữ liệu tạm để tăng tốc ứng dụng, có thể dọn dẹp an toàn";
        card(cx).child(kind(paint::cylinder(pal.text_secondary, None), "Bộ nhớ đệm", about, end, cx))
    }

    fn system_data(&self, used: &StorageSnapshot, cx: &Context<Self>) -> Div {
        let pal = palette(cx);
        let end = div().pr(pt(6.0)).child(body(format_bytes(used.system_bytes)));
        let glyph = paint::cylinder(pal.text_secondary, Some(pal.bg_elevated));
        card(cx).child(kind(glyph, "Dữ liệu hệ thống", "Cơ sở dữ liệu tin nhắn và dữ liệu vận hành ứng dụng", end, cx))
    }

    fn counted_at(&self, used: &StorageSnapshot, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const AGAIN: &str = "Làm mới";
        let scanning = is_scanning();
        let text = match used.updated_at_label.as_str() {
            _ if scanning => "Đang tính toán dung lượng dữ liệu…".to_owned(),
            "" => "Chưa cập nhật.".to_owned(),
            at => format!("Cập nhật lần cuối lúc {at}."),
        };
        let again = (!scanning).then(|| {
            Press::new("count-again", AGAIN)
                .on_click(Some(std::rc::Rc::new(cx.listener(|_, _, _, cx| {
                    trigger_scan();
                    cx.notify();
                }))))
                .render(window, cx)
                .text_color(palette(cx).link_text)
                .child(label(AGAIN))
        });
        div().flex().items_center().min_h(pt(LINE)).gap(pt(8.0)).child(caption(text, cx)).children(again)
    }

    fn clear_caches(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.clearing, true) {
            return;
        }
        let freed = cx.background_spawn(async { clear_all_caches() });
        cx.spawn(async move |view, cx| {
            let freed = freed.await;
            trigger_scan();
            let _ = view.update(cx, |view, cx| {
                view.clearing = false;
                view.told(format!("🗑 Đã dọn bộ nhớ đệm (giải phóng {})", format_bytes(freed)), cx);
                cx.notify();
            });
        })
        .detach();
    }
}
