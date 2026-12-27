//! Page of the settings about messages from the phone, the server and backups.

use std::sync::atomic::Ordering;

use gpui::{
    div, relative, AnyElement, App, ClickEvent, Context, Div, Entity, Hsla, InteractiveElement, IntoElement,
    ParentElement, Styled, Window,
};

use super::settings::{SettingsEvent, SettingsWindow};
use super::settings_rows::{body, button, caption, card, danger_button, divider, label, main_button, LINE, ROW_GAP};
use super::workspace::Workspace;
use crate::app_core::model::phone_sync::{live_snapshot, step_lines, SyncTone};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::paint;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt};
use crate::history_sync::{PHONE_SYNC_RUNNING, RUNNING};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

pub(super) const KEY_HINT: &str = "UIN nội bộ (32 ký tự)";
const KEY_GUIDE: &str = "https://imtien.com/software-development/decrypting-zalo-desktop-backups/";
const KEY_GUIDE_NAME: &str = "Hướng dẫn lấy UIN từ phiên Zalo đã đăng nhập";
const KEY_STEPS_NAME: &str = "Các bước lấy UIN thủ công trên Windows";
const KEY_STEPS: [&str; 3] = [
    "1. Thoát hoàn toàn Zalo từ khay hệ thống. Mở Zalo.exe với --remote-debugging-address=127.0.0.1 --remote-debugging-port=9229.",
    "2. Trong Chrome/Edge, mở chrome://inspect, kết nối localhost:9229, chọn trang Zalo chính để lấy UIN nội bộ.",
    "3. Thoát phiên debugger, mở Zalo bình thường rồi nhập UIN vào ô bên dưới.",
];

pub(super) fn tone_color(tone: SyncTone, cx: &App) -> Hsla {
    let pal = palette(cx);
    match tone {
        SyncTone::Plain => pal.text_secondary,
        SyncTone::Working => pal.primary_hover,
        SyncTone::Good => pal.accent_online,
        SyncTone::Warning => pal.warning,
        SyncTone::Failed => pal.danger_text,
    }
}

/// Buttons next to each other, below each other where there is no room.
pub(super) fn buttons() -> Div {
    div().flex().flex_wrap().items_center().gap(pt(8.0))
}

/// Handler of a button that has `act` done by the workspace.
pub(super) fn act(
    workspace: &Entity<Workspace>,
    act: fn(&mut Workspace, &mut Context<Workspace>),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let workspace = workspace.clone();
    move |_, _, cx| workspace.update(cx, act)
}

/// Start, repeat or stop reading messages over from the phone, and how far that is. `top` is the
/// room above.
pub(super) fn phone_controls(workspace: &Entity<Workspace>, top: f32, cx: &App) -> Vec<AnyElement> {
    let pal = palette(cx);
    let sync = &workspace.read(cx).sync().phone;
    let (status, tone, done) = (sync.status.clone(), sync.tone(), sync.shown_progress());
    let has_status = !status.is_empty();
    if !PHONE_SYNC_RUNNING.load(Ordering::Relaxed) {
        let start = main_button("sync-phone", "Bắt đầu đồng bộ").letter(lucide::REFRESH);
        let start = start.on_click(act(workspace, |view, cx| view.sync_phone(false, cx)));
        let status = has_status.then(|| label(status).pt(pt(top * 0.75)).text_color(tone_color(tone, cx)));
        let start = div().flex().pt(pt(top)).child(start).into_any_element();
        return [start].into_iter().chain(status.map(IntoElement::into_any_element)).collect();
    }
    let percent = (done * 100.0).round();
    let counted = div()
        .flex()
        .items_center()
        .pt(pt(top))
        .gap(pt(12.0))
        .child(paint::spinner("sync-phone-spinner", paint::SPINNER, pal.primary))
        .child(label(format!("Tiến độ đồng bộ: {percent}%")));
    let bar = div().h_full().w(relative(done)).rounded(pt(4.0)).bg(pal.primary);
    let bar = div().mt(pt(10.0)).w_full().h(pt(8.0)).rounded(pt(4.0)).bg(pal.bg_input_track).child(bar);
    let steps = live_snapshot().map(|snapshot| step_lines(&snapshot)).unwrap_or_default().into_iter().enumerate();
    let steps = steps.map(|(index, (step, tone))| {
        let step = label(step).pt(pt(if index == 0 { 12.0 } else { 9.0 }));
        step.text_color(tone_color(tone, cx)).into_any_element()
    });
    let steps: Vec<_> = steps.collect();
    let again = button("sync-phone-again", "Gửi lại yêu cầu").letter(lucide::REFRESH);
    let again = again.on_click(act(workspace, |view, cx| view.sync_phone(true, cx)));
    let stop = danger_button("sync-phone-stop", "Dừng đồng bộ điện thoại");
    let stop = stop.on_click(act(workspace, |view, cx| view.stop_phone_sync(cx)));
    let mut rows = vec![counted.into_any_element(), bar.into_any_element()];
    rows.extend(steps);
    rows.extend(has_status.then(|| label(status).pt(pt(10.0)).into_any_element()));
    rows.push(buttons().pt(pt(14.0)).child(again).child(stop).into_any_element());
    rows
}

impl SettingsWindow {
    pub(super) fn sync(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let phone = self.phone_messages(cx);
        let chats = self.server_messages(cx);
        let files = self.message_files(cx);
        let backup = self.desktop_backup(window, cx);
        let about = "Đăng nhập đúng tài khoản đã tạo bản sao lưu; khóa UIN nội bộ chỉ dùng tại máy và không lưu lại";
        let sections = [
            self.section("Đồng bộ tin nhắn từ điện thoại", None, phone, cx),
            self.section("Đồng bộ lịch sử Nhóm & Cloud của tôi", None, chats, cx),
            self.section("Nhập lịch sử tin nhắn", None, files, cx),
            self.section("Nhập bản sao lưu Zalo Desktop (.zl.zip)", Some(about), backup, cx),
        ];
        sections.map(IntoElement::into_any_element).into()
    }

    fn phone_messages(&self, cx: &mut Context<Self>) -> Div {
        let about =
            "Gửi yêu cầu đến ứng dụng Zalo trên điện thoại để cập nhật tin nhắn cá nhân và nhóm gần đây về máy tính.";
        let need = "Điện thoại cần kết nối mạng và mở ứng dụng Zalo để xác nhận yêu cầu đồng bộ.";
        let top = card(cx).child(body(about)).child(caption(need, cx).pt(pt(10.0)));
        top.children(phone_controls(&self.workspace, 16.0, cx))
    }

    fn server_messages(&self, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let about =
            "Tải lịch sử tin nhắn nhóm và Cloud của tôi từ máy chủ Zalo (tối đa 1.000 tin nhắn mỗi cuộc trò chuyện).";
        let workspace = self.workspace.read(cx);
        let (threads, messages) = workspace.stored_counts();
        let status = workspace.sync().chats.clone();
        let kept = format!("Đã lưu {threads} cuộc trò chuyện ({messages} tin nhắn) trên máy.");
        let top = card(cx).child(body(about)).child(caption(kept, cx).pt(pt(10.0)));
        if RUNNING.load(Ordering::Relaxed) {
            let ink = if pal.is_dark { pal.primary_hover } else { pal.primary };
            let stop = act(&self.workspace, |view, cx| view.stop_chats_sync(cx));
            let stop = danger_button("sync-chats-stop", "Dừng").on_click(stop);
            return top.child(label(status).pt(pt(16.0)).text_color(ink)).child(div().flex().pt(pt(12.0)).child(stop));
        }
        let start = main_button("sync-chats", "Đồng bộ Nhóm & Cloud")
            .letter(lucide::REFRESH)
            .on_click(act(&self.workspace, |view, cx| view.sync_chats(cx)));
        top.child(div().flex().pt(pt(16.0)).child(start))
    }

    fn message_files(&self, cx: &mut Context<Self>) -> Div {
        let about = "Nhập dữ liệu tin nhắn từ tệp sao lưu (.db, .sqlite, .json) hoặc thư mục dữ liệu Zalo mà không làm mất tin nhắn hiện có.";
        let file = button("import-file", "Chọn tệp sao lưu…")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::ImportFile)));
        let folder = button("import-folder", "Chọn thư mục dữ liệu Zalo…")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::ImportFolder)));
        let about = label(about).text_color(palette(cx).text_secondary);
        card(cx).child(about).child(buttons().pt(pt(16.0)).child(file).child(folder))
    }

    /// How the key of a backup is found by hand.
    fn key_steps(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let open = self.key_steps_open;
        let toggle = Press::new("key-steps", KEY_STEPS_NAME)
            .expanded(open)
            .on_click(Some(std::rc::Rc::new(cx.listener(|view, _, _, cx| {
                view.key_steps_open = !view.key_steps_open;
                cx.notify();
            }))))
            .render(window, cx)
            .h(pt(LINE))
            .pl(pt(2.0))
            .gap(pt(2.0))
            .text_color(pal.text_secondary)
            .hover(|style| style.text_color(pal.text_primary))
            .child(paint::fold_mark(open))
            .child(body(KEY_STEPS_NAME));
        let steps = open.then(|| {
            let steps = KEY_STEPS.map(|step| label(step).text_color(pal.text_secondary));
            let line = div().flex_none().w(pt(1.0)).ml(pt(8.0)).bg(pal.border);
            div()
                .flex()
                .gap(pt(9.0))
                .pt(pt(ROW_GAP))
                .child(line)
                .child(div().flex().flex_col().flex_1().min_w_0().gap(pt(ROW_GAP)).children(steps))
        });
        div().flex().flex_col().child(div().flex().child(toggle)).children(steps)
    }

    fn desktop_backup(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let backup = &self.workspace.read(cx).sync().backup;
        let (busy, may_stop, ready) = (backup.is_busy(), backup.may_stop(), backup.is_ready());
        let other = self.workspace.read(cx).is_backing_up();
        let status = backup.status.clone();
        let file = backup
            .file
            .as_ref()
            .map(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default());
        let has_file = file.is_some();
        let guide = Press::new("key-guide", KEY_GUIDE_NAME)
            .role(gpui::accesskit::Role::Link)
            .on_click(Some(std::rc::Rc::new(cx.listener(|_, _, _, cx| {
                if let Err(error) = crate::app_core::desktop::open_external_url(KEY_GUIDE) {
                    cx.emit(SettingsEvent::Failed(error));
                }
            }))))
            .render(window, cx)
            .hover(|style| style.underline())
            .child(label(KEY_GUIDE_NAME));
        let steps = self.key_steps(window, cx);
        let pick = button("pick-backup", "Chọn bản sao lưu…").enabled(!busy && !other).on_click(
            cx.listener(|view, _, _, cx| view.workspace.update(cx, |workspace, cx| workspace.pick_backup(cx))),
        );
        let quit = "Thoát Zalo Desktop hoàn toàn từ khay hệ thống trước khi bấm Tự tìm khóa.";
        let find = button("find-key", "Tự tìm khóa").enabled(!busy && !other && has_file).on_click(
            cx.listener(|view, _, _, cx| view.workspace.update(cx, |workspace, cx| workspace.find_backup_key(cx))),
        );
        let field = TextField::new(&self.backup_key, KEY_HINT).height(LINE).tight();
        let field = div().w(pt((self.card - 150.0).max(160.0))).child(field);
        let mut end = div().flex().flex_wrap().items_center().gap(pt(8.0)).pt(pt(16.0));
        if busy {
            let stop =
                cx.listener(|view, _, _, cx| view.workspace.update(cx, |workspace, cx| workspace.stop_backup(cx)));
            let stop = danger_button("stop-backup", "Dừng tác vụ").enabled(may_stop).on_click(stop);
            end = end.child(paint::spinner("backup-spinner", paint::SPINNER, pal.primary)).child(stop);
        } else {
            let import = main_button("import-backup", "Nhập bản sao lưu").enabled(ready && !other).on_click(
                cx.listener(|view, _, _, cx| view.workspace.update(cx, |workspace, cx| workspace.import_backup(cx))),
            );
            end = end.child(import);
        }
        let status = (!status.is_empty()).then(|| label(status).min_w_0().text_color(pal.text_secondary));
        card(cx)
            .child(div().flex().child(guide))
            .child(steps.pt(pt(9.0)))
            .child(divider(cx))
            .child(buttons().child(pick).children(file.map(|file| div().role_text(TextRole::Label).child(file))))
            .child(caption(quit, cx).pt(pt(12.0)))
            .child(buttons().pt(pt(14.0)).child(field).child(find))
            .child(end.children(status))
    }
}
