//! Page of the settings about the room that the app takes on the disk.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, relative, AnyElement, App, AppContext, Context, Div, Hsla, InteractiveElement, IntoElement, ParentElement,
    Styled, Window,
};

use super::settings::{SettingsEvent, SettingsWindow};
use super::settings_rows::{body, button, caption, card, label, main_button, rows, LINE, ROW_GAP};
use crate::app_core::model::backup_page::{BackupPage, NOT_CONNECTED, NOT_CONNECTED_ABOUT, SIGN_IN_FOR_DRIVE};
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::segmented::Segmented;
use crate::gpui_ui::components::{paint, tooltip};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::storage_manager::{
    clear_all_caches, ensure_media_category_dir, format_bytes, is_scanning, latest_snapshot, open_in_file_manager,
    storage_root, trigger_scan, MediaCategory, StorageSnapshot,
};
use crate::ui_core::lucide;
use crate::ui_core::settings_search::SettingsTab;
use crate::ui_core::type_scale::TextRole;

/// What the search finds the place for Drive by.
pub(super) const DRIVE_STORAGE: &str = "Dung lượng trên Drive";
/// Width of the buttons at the end of the rows.
const ACT_W: f32 = 84.0;

/// Whose room the page is about.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum StoragePlace {
    #[default]
    Machine,
    Drive,
}

/// Row about one kind of data: what it is, how much there is, and what can be done with it.
fn kind(
    glyph: impl IntoElement,
    title: &'static str,
    about: &'static str,
    bytes: u64,
    act: Option<FormButton>,
    cx: &App,
) -> AnyElement {
    let glyph = div().flex().flex_none().items_center().justify_center().size(pt(28.0)).child(glyph);
    let texts =
        div().flex().flex_col().flex_1().min_w_0().gap(pt(ROW_GAP)).child(body(title)).child(caption(about, cx));
    let size = body(format_bytes(bytes)).flex_none();
    let row = div().flex().items_center().w_full().gap(pt(12.0)).child(glyph).child(texts).child(size);
    row.children(act).into_any_element()
}

fn legend(color: Hsla, name: &'static str) -> Div {
    let mark = div().flex_none().size(pt(10.0)).rounded(pt(2.0)).bg(color);
    div().flex().items_center().gap(pt(8.0)).child(mark).child(label(name))
}

impl SettingsWindow {
    pub(super) fn storage(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let places = [(StoragePlace::Machine, "Trên máy này"), (StoragePlace::Drive, "Google Drive")];
        let view = cx.entity();
        let choose = move |place, _: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| view.show_storage_of(place, cx));
        };
        let places = div().flex().child(Segmented::new("storage-place", self.storage_place, places, choose));
        let content = match self.storage_place {
            StoragePlace::Machine => self.machine_storage(window, cx),
            StoragePlace::Drive => self.drive_place(window, cx).relative().child(self.anchor(DRIVE_STORAGE)),
        };
        vec![div().flex().flex_col().gap(pt(16.0)).child(places).child(content).into_any_element()]
    }

    /// Show the room taken in `place`, which is measured again for Drive.
    pub(super) fn show_storage_of(&mut self, place: StoragePlace, cx: &mut Context<Self>) {
        self.storage_place = place;
        if place == StoragePlace::Drive {
            self.on_work(cx, |work, cx| work.on_drive_files(cx, |files, _| files.storage.reset()));
        }
        cx.notify();
    }

    /// Open the page with what the files take on Drive.
    pub(super) fn show_drive_storage(&mut self, cx: &mut Context<Self>) {
        self.show(SettingsTab::DataStorage, cx);
        self.show_storage_of(StoragePlace::Drive, cx);
    }

    fn machine_storage(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let used = latest_snapshot().unwrap_or_default();
        let overview = self.disk_use(&used, window, cx).relative().child(self.anchor("Tổng quan dung lượng"));
        let media = self.media(&used, cx).relative().child(self.anchor("Chi tiết dữ liệu lưu trên máy"));
        let page = div().flex().flex_col().gap(pt(16.0)).child(overview).child(media);
        page.child(self.working_data(&used, cx)).child(self.counted_at(&used, window, cx))
    }

    fn drive_place(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if self.uin.is_empty() || self.workspace.read(cx).is_stored_only() {
            return div().child(body(SIGN_IN_FOR_DRIVE).text_color(palette(cx).text_secondary));
        }
        let (title, about) = match self.on_work(cx, |work, _| work.saved_backup()) {
            Ok(view) if view.drive_email.is_some() => return self.drive_storage(&view, window, cx),
            Ok(_) => (NOT_CONNECTED, NOT_CONNECTED_ABOUT.to_owned()),
            Err(reason) => ("Cần thiết lập lại sao lưu", BackupPage::unreadable(&reason)),
        };
        let open = main_button("storage-backup", "Mở trang Sao lưu")
            .on_click(cx.listener(|view, _, _, cx| view.show(SettingsTab::Backup, cx)));
        let about = body(about).text_color(palette(cx).text_secondary).pt(pt(6.0));
        let card = card(cx).child(div().role_text(TextRole::Title).child(title)).child(about);
        card.child(div().flex().pt(pt(14.0)).child(open))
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

    fn media(&self, used: &StorageSnapshot, cx: &mut Context<Self>) -> Div {
        const ABOUT: &str = "Lưu trên máy này";
        let ink = palette(cx).text_secondary;
        let kinds = [
            (MediaCategory::Photos, lucide::IMAGE, "Ảnh", used.media_photos_bytes),
            (MediaCategory::Videos, lucide::FILM, "Video", used.media_videos_bytes),
            (MediaCategory::Files, lucide::FILE_TEXT, "Tệp", used.media_files_bytes),
            (MediaCategory::Voices, lucide::MIC, "Tin nhắn thoại", used.media_voices_bytes),
        ];
        let kinds = kinds.map(|(category, glyph, title, bytes)| {
            let open = button(category.folder_name(), "Mở").tooltip(format!("Mở thư mục {}", title.to_lowercase()));
            let open = open.width(ACT_W).on_click(cx.listener(move |view, _, _, _| {
                open_in_file_manager(&ensure_media_category_dir(&view.uin, category));
            }));
            kind(icon(glyph, 16.5).text_color(ink), title, ABOUT, bytes, Some(open), cx)
        });
        rows(kinds, cx)
    }

    /// What the app needs to work: data that can be made again, and data that cannot.
    fn working_data(&self, used: &StorageSnapshot, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let clear = button("clear-cache", "Dọn dẹp").width(ACT_W).enabled(!self.clearing);
        let clear = clear.on_click(cx.listener(|view, _, _, cx| view.clear_caches(cx)));
        let cache = "Dữ liệu tạm để tăng tốc ứng dụng, có thể dọn dẹp an toàn";
        let system = "Cơ sở dữ liệu tin nhắn và dữ liệu vận hành ứng dụng";
        let glyph = |behind| paint::cylinder(pal.text_secondary, behind);
        let kinds = [
            kind(glyph(None), "Bộ nhớ đệm", cache, used.cache_bytes, Some(clear), cx),
            kind(glyph(Some(pal.bg_elevated)), "Dữ liệu hệ thống", system, used.system_bytes, None, cx),
        ];
        rows(kinds, cx)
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
        cx.notify();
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
