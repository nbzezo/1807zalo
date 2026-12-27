//! Pages of the settings window, all but the one for the looks of the app.

use std::path::Path;

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, Styled, Window};

use super::settings::{Field, Helpers, SettingsEvent, SettingsWindow};
use super::settings_rows::{
    act, body, button, caption, card, danger_button, divider, label, line, main_button, ring, rows, titled, LINE,
    ROW_GAP,
};
use crate::api_mcp::{load_autoreply_rules, save_autoreply_rules, AutoReplyRule};
use crate::app_core::model::hidden_pin::PinTask;
use crate::app_core::model::settings_page::{reset_quick_replies, Choice, Slider, Switch, MAX_QUICK_REPLIES};
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::select::Select;
use crate::gpui_ui::components::toggle::Toggle;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, soft_stroke, soft_tint};
use crate::media::{self, list_media_devices_nonblocking};
use crate::native_notifications::NotificationError;
use crate::storage_manager::{ensure_user_download_dir, try_open_in_file_manager};
use crate::ui_core::lucide;
use crate::ui_core::settings_search::SettingsTab;
use crate::ui_core::type_scale::TextRole;

const SYSTEM_DEVICE: &str = "Mặc định hệ thống";
const DEVICE_WIDTH: f32 = 220.0;
const HIDDEN_CHATS: &str = "Thiết lập ẩn trò chuyện";
const QUICK_REPLIES: &str = "Phản hồi nhanh khi từ chối cuộc gọi";

/// Name of a device kind behind its icon.
fn device_name(glyph: &'static str, name: &'static str) -> impl IntoElement {
    div().flex().items_center().gap(pt(4.0)).child(icon(glyph, 13.0)).child(body(name))
}

fn open_folder(dir: Result<std::path::PathBuf, String>, cx: &mut Context<SettingsWindow>) {
    if let Err(error) = dir.and_then(|dir| try_open_in_file_manager(Path::new(&dir))) {
        cx.emit(SettingsEvent::Told(error));
    }
}

impl SettingsWindow {
    pub(super) fn general(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut contacts = self.options(Choice::Contacts, window, cx);
        contacts.push(self.switch(Switch::BookNames, cx));
        let contacts = rows(contacts, cx);
        let language = self.field(Field::Translate).map(|field| {
            let field = TextField::new(field, "Dịch tin nhắn sang ngôn ngữ").height(LINE).tight();
            let title = "Dịch tin nhắn sang ngôn ngữ";
            line(body(title), div().w(pt(68.0)).child(field)).relative().child(self.anchor(title)).into_any_element()
        });
        let languages = std::iter::once(self.dropdown(Choice::Language, 156.0, cx)).chain(language);
        let languages = rows(languages, cx);
        let start = self.start_and_storage(window, cx);
        let calls = self.call_devices(cx);
        let proxy = self.proxy(cx);
        let about_contacts = "Tùy chọn danh sách liên hệ hiển thị trong danh bạ";
        let about_proxy = "Định tuyến kết nối mạng của ứng dụng qua máy chủ Proxy";
        let sections = [
            self.section("Danh bạ", Some(about_contacts), contacts, cx),
            self.section("Ngôn ngữ & Dịch thuật", None, languages, cx),
            self.section("Khởi động & Lưu trữ", None, start, cx),
            self.section("Âm thanh & Video cuộc gọi", None, calls, cx),
            self.section("Máy chủ Proxy", Some(about_proxy), proxy, cx),
        ];
        sections.map(IntoElement::into_any_element).into()
    }

    fn start_and_storage(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let chosen = self.settings.read(cx).download_dir.trim().to_owned();
        let shown =
            if chosen.is_empty() { crate::account_manager::os_downloads_dir().display().to_string() } else { chosen };
        let title = "Thư mục lưu tệp";
        let path = Self::path_line("download-dir", shown, window, cx);
        let text = div().flex().flex_col().flex_1().min_w_0().gap(pt(ROW_GAP)).child(body(title)).child(path);
        let open = button("open-downloads", "Mở thư mục").on_click(cx.listener(|view, _, _, cx| {
            let dir = ensure_user_download_dir(&view.settings.read(cx).download_dir);
            open_folder(dir, cx);
        }));
        let pick = button("pick-downloads", "Thay đổi")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::PickDownloads)));
        let buttons = div().flex().gap(pt(8.0)).child(open).child(pick);
        let folder = line(text, buttons).relative().child(self.anchor(title)).into_any_element();
        #[cfg(windows)]
        let first = Some(self.autostart_row(cx));
        #[cfg(not(windows))]
        let first = None;
        let switches = [self.switch(Switch::CloseToTray, cx), self.switch(Switch::RememberLogin, cx), folder];
        rows(first.into_iter().chain(switches), cx)
    }

    #[cfg(windows)]
    fn autostart_row(&self, cx: &Context<Self>) -> AnyElement {
        use crate::autostart::{is_enabled, launch_command, set_enabled, SYSTEM_KEYS};
        let command = || launch_command(&std::env::current_exe()?, &std::env::current_dir()?);
        let on = self.autostart.unwrap_or_else(|| {
            command().and_then(|command| is_enabled(SYSTEM_KEYS, &command)).unwrap_or_else(|error| {
                crate::logger::log_error("settings::autostart_read", &error.to_string());
                false
            })
        });
        let detail = Some("Tự mở 1807zalo sau khi bạn đăng nhập vào máy");
        let change = move |view: &mut Self, on: bool, _: &mut Window, cx: &mut Context<Self>| {
            match command().and_then(|command| set_enabled(SYSTEM_KEYS, &command, on)) {
                Ok(()) => view.autostart = Some(on),
                Err(error) => {
                    crate::logger::log_error("settings::autostart_write", &error.to_string());
                    let told = format!("Không đổi được cài đặt khởi động cùng Windows: {error}");
                    cx.emit(SettingsEvent::Failed(told));
                }
            }
            cx.notify();
        };
        self.toggle_row("Khởi động cùng Windows", detail, on, change, cx)
    }

    fn call_devices(&self, cx: &mut Context<Self>) -> gpui::Div {
        let (mics, cameras, searching) = list_media_devices_nonblocking(false);
        let settings = self.settings.read(cx);
        let (mic, camera) = (settings.selected_mic_device.clone(), settings.selected_camera_device.clone());
        let place = |devices: &[String], chosen: &str| match chosen {
            "" => Some(0),
            chosen => devices.iter().position(|device| device == chosen).map(|index| index + 1),
        };
        // A device that is not plugged in now stays chosen and is listed last.
        let listed = |first: &str, devices: &[String], chosen: &str| {
            let absent = place(devices, chosen).is_none().then(|| chosen.to_owned());
            let names = std::iter::once(first.to_owned()).chain(devices.iter().cloned()).chain(absent);
            let names: Vec<String> = names.collect();
            let chosen = place(devices, chosen).unwrap_or(names.len() - 1);
            (names, chosen)
        };
        let (mic_names, mic_chosen) = listed(SYSTEM_DEVICE, &mics, &mic);
        let (camera_names, camera_chosen) = listed("Tự động (Camera đầu tiên)", &cameras, &camera);
        let name_of = |names: &[String], index: usize| {
            if index == 0 {
                String::new()
            } else {
                names.get(index).cloned().unwrap_or_default()
            }
        };
        let names = mic_names.clone();
        let pick_mic = act(cx, move |view: &mut Self, index, _, cx| {
            let device = name_of(&names, index);
            media::set_selected_mic_device(&device);
            view.change(cx, |settings| settings.selected_mic_device = device);
        });
        let names = camera_names.clone();
        let pick_camera = act(cx, move |view: &mut Self, index, _, cx| {
            let device = name_of(&names, index);
            media::set_selected_camera_device(&device);
            view.change(cx, |settings| settings.selected_camera_device = device);
        });
        let mic_list =
            Select::new("mic", "Microphone", mic_names, mic_chosen, DEVICE_WIDTH.min(self.card), pick_mic).filled();
        let camera_list =
            Select::new("camera", "Camera", camera_names, camera_chosen, DEVICE_WIDTH.min(self.card), pick_camera)
                .filled();
        let recordings = button("open-recordings", "Mở thư mục ghi âm").on_click(cx.listener(|view, _, _, cx| {
            let dir = crate::call_recording::recordings_dir_for(&view.uin);
            let dir = dir.ok_or_else(|| "Cần đăng nhập để mở thư mục ghi âm".to_owned()).and_then(|dir| {
                let made = std::fs::create_dir_all(&dir);
                made.map(|()| dir).map_err(|error| format!("Không tạo được thư mục ghi âm: {error}"))
            });
            open_folder(dir, cx);
        }));
        let record = div().flex().flex_col().gap(pt(ROW_GAP)).child(self.switch(Switch::RecordCalls, cx));
        let answers = button("to-quick-replies", "Mẫu tin nhắn từ chối cuộc gọi →").letter(lucide::MESSAGE_SQUARE);
        let answers = answers.on_click(cx.listener(|view, _, _, cx| view.show(SettingsTab::Messages, cx)));
        let search = button("find-devices", if searching { "Đang quét…" } else { "Quét lại thiết bị" });
        let search = search.letter(lucide::REFRESH);
        let search = search.on_click(cx.listener(|view, _, _, cx| view.look_for_devices(true, cx)));
        let rows_of_card = [
            line(device_name(lucide::MIC, "Microphone"), mic_list).into_any_element(),
            line(device_name(lucide::VIDEO, "Camera"), camera_list).into_any_element(),
            self.slider(Slider::MicGain, true, cx),
            self.switch(Switch::EchoCancellation, cx),
            record.child(div().flex().child(recordings)).into_any_element(),
            Self::mic_level(cx).into_any_element(),
            div().flex().flex_wrap().justify_between().gap(pt(8.0)).child(answers).child(search).into_any_element(),
        ];
        rows(rows_of_card, cx)
    }

    /// How loud the microphone is while something records it.
    fn mic_level(cx: &App) -> impl IntoElement {
        let pal = palette(cx);
        let level = (media::mic_level_permille() as f32 / 1000.0).clamp(0.0, 1.0);
        let ink = match level {
            level if level > 0.85 => pal.danger,
            level if level > 0.6 => pal.warning,
            _ => pal.accent_online,
        };
        let filled = div().h_full().w(pt((DEVICE_WIDTH * level).max(4.0))).rounded(pt(4.0)).bg(ink);
        let bar = div().w(pt(DEVICE_WIDTH)).h(pt(8.0)).rounded(pt(4.0)).bg(pal.bg_input_track);
        let bar = bar.when(level > 0.005, |el| el.child(filled));
        line(label("Mức tín hiệu đầu vào").text_color(pal.text_secondary), bar)
    }

    fn proxy(&self, cx: &Context<Self>) -> gpui::Div {
        let field = self.field(Field::Proxy).map(|field| TextField::new(field, "Địa chỉ Proxy").height(LINE).tight());
        let apply = main_button("proxy-on", "Áp dụng");
        let apply = apply.on_click(cx.listener(|view, _, window, cx| view.use_proxy(true, window, cx)));
        let stop = button("proxy-off", "Tắt");
        let stop = stop.on_click(cx.listener(|view, _, window, cx| view.use_proxy(false, window, cx)));
        let line = div()
            .flex()
            .flex_wrap()
            .gap(pt(8.0))
            .child(div().flex_1().min_w(pt(140.0)).children(field))
            .child(apply)
            .child(stop);
        let name = label("Địa chỉ Proxy").relative().child(self.anchor("Địa chỉ Proxy"));
        card(cx).gap(pt(10.0)).child(name).child(line)
    }

    pub(super) fn privacy(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let switches =
            |switches: &[Switch], cx: &Context<Self>| rows(switches.iter().map(|switch| self.switch(*switch, cx)), cx);
        let title = "Khoá bảo mật ứng dụng";
        let lock = self.app_lock(window, cx);
        let own = rows([self.dropdown(Choice::Birthday, 180.0, cx), self.switch(Switch::OnlineStatus, cx)], cx);
        let hidden = [Switch::HideTyping, Switch::HideSeen, Switch::OutsidePreviews];
        let hidden = div()
            .flex()
            .flex_col()
            .child(self.heading("Quyền riêng tư nâng cao", None, Some("Ctrl+Shift+P"), cx))
            .child(switches(&hidden, cx));
        let from = [
            self.switch(Switch::SeenStatus, cx),
            self.dropdown(Choice::MessagesFrom, 180.0, cx),
            self.dropdown(Choice::CallsFrom, 238.0, cx),
        ];
        let from = rows(from, cx);
        let friends = [Switch::FindByPhone, Switch::FriendByQr, Switch::FriendByGroup, Switch::FriendByCard];
        let friends = switches(&friends, cx);
        let about_friends = "Quản lý cách người khác tìm thấy và kết bạn với bạn";
        let sections = [
            // Closer to its title than the others, and further from the next one.
            self.section(title, None, lock.mt(pt(-8.0)), cx).mt(pt(-4.0)).pb(pt(15.0)),
            self.section("Cá nhân", None, own, cx),
            hidden,
            self.section("Tin nhắn & Cuộc gọi", None, from, cx),
            self.section("Nguồn tìm kiếm & Kết bạn", Some(about_friends), friends, cx),
        ];
        sections.map(IntoElement::into_any_element).into()
    }

    /// What macOS says about notifications of the app, and buttons to ask it.
    fn notification_access(&self, cx: &mut Context<Self>) -> gpui::Div {
        let access = self.workspace.read(cx).notification_access.read(cx);
        let ready = access.pending.is_none();
        let state = match &access.result {
            _ if !ready => "Đang kiểm tra quyền…".to_owned(),
            Some(Ok(status)) => status.label().to_owned(),
            Some(Err(error)) => error.to_string(),
            None => "Chưa kiểm tra quyền thông báo".to_owned(),
        };
        let read = button("read-notification-access", "Đọc lại quyền")
            .enabled(ready)
            .on_click(cx.listener(|view, _, _, cx| view.ask_notification_access(false, cx)));
        let request = main_button("request-notification-access", "Yêu cầu quyền macOS")
            .enabled(ready)
            .on_click(cx.listener(|view, _, _, cx| view.ask_notification_access(true, cx)));
        let buttons = div().flex().flex_wrap().gap(pt(8.0)).child(read).child(request);
        card(cx).gap(pt(8.0)).child(label(state).strong()).child(buttons)
    }

    fn ask_notification_access(&self, request: bool, cx: &mut Context<Self>) {
        let access = self.workspace.read(cx).notification_access.clone();
        access.update(cx, |access, cx| {
            let Some(request_id) = access.begin() else { return };
            let command = if request {
                WorkerCmd::RequestNotificationAuthorization { request_id }
            } else {
                WorkerCmd::ReadNotificationAuthorization { request_id }
            };
            if !WORKER_TX.get().is_some_and(|tx| tx.send(command).is_ok()) {
                access.finish(request_id, Err(NotificationError::Io));
            }
            cx.notify();
        });
    }

    pub(super) fn notifications(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let width = ((self.card - 28.0) * 0.5).clamp(152.0, 168.0);
        let on = self.settings.read(cx).enable_notifications;
        let samples = [(true, "Bật"), (false, "Tắt")].map(|(value, name)| {
            let pal = palette(cx);
            let chosen = on == value;
            let pick = cx.listener(move |view, _, _, cx| view.change(cx, |all| all.enable_notifications = value));
            let edge = if chosen { pal.primary } else { pal.border };
            let part = |left: f32, top: f32, width: f32, height: f32| {
                div().absolute().left(pt(left)).top(pt(top)).w(pt(width)).h(pt(height)).rounded(pt(3.0))
            };
            let outline = |el: gpui::Div| {
                el.border(pt(1.4))
                    .border_color(edge)
                    .when(!chosen, |el| el.group_hover(name, |style| style.border_color(pal.text_secondary)))
            };
            let edge_width = if chosen { 1.5 } else { 1.0 };
            let screen = div()
                .relative()
                .flex_none()
                .w(pt(152.0))
                .h(pt(90.0))
                .rounded(pt(8.0))
                .border(pt(edge_width))
                .border_color(edge)
                .bg(if chosen { pal.bg_selected } else { pal.bg_input })
                .when(!chosen, |el| {
                    el.group_hover(name, |style| style.bg(pal.bg_hover).border_color(pal.text_secondary))
                })
                .child(outline(part(17.3 - edge_width, 9.3 - edge_width, 117.4, 61.4)).rounded(pt(4.0)))
                .child(outline(part(9.3 - edge_width, 70.3 - edge_width, 133.4, 9.4)))
                .when(value, |el| el.child(part(78.0 - edge_width, 18.0 - edge_width, 48.0, 18.0).bg(pal.primary)));
            let ink = if chosen { pal.primary } else { pal.text_primary };
            let text = label(name).text_color(ink).when(chosen, |el| el.strong());
            let text = div().flex().items_center().h(pt(20.0)).gap(pt(5.5)).child(ring(chosen, 7.0, cx)).child(text);
            Press::new(name, name)
                .toggle(gpui::accesskit::Role::RadioButton, chosen)
                .radius(8.0)
                .on_click(Some(std::rc::Rc::new(pick)))
                .render(window, cx)
                .group(name)
                .flex_col()
                .w(pt(width))
                .h(pt(123.0))
                .gap(pt(12.0))
                .child(screen)
                .child(text)
        });
        let samples = card(cx).child(div().flex().flex_wrap().justify_center().gap(pt(18.0)).children(samples));
        let sound = rows([self.switch(Switch::NotificationSound, cx)], cx);
        let tray = rows(self.options(Choice::TrayBubble, window, cx), cx);
        let about = "Hiển thị thông báo nổi trên màn hình khi có tin nhắn mới";
        let about_tray = "Chọn cách hiển thị thông báo nổi khi có tin nhắn mới ở khay hệ thống";
        let access = cfg!(target_os = "macos").then(|| {
            let about = "Cho phép gửi thông báo trực tiếp qua hệ thống macOS";
            self.section("Quyền thông báo macOS", Some(about), self.notification_access(cx), cx)
        });
        let sections = [
            self.section("Thông báo tin nhắn mới", Some(about), samples, cx),
            self.section("Âm thanh thông báo", None, sound, cx),
            self.section("Bong bóng chat ở khay hệ thống", Some(about_tray), tray, cx),
        ];
        access.into_iter().chain(sections).map(IntoElement::into_any_element).collect()
    }

    pub(super) fn messages(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let split = self.settings.read(cx).split_priority_inbox;
        let about = Some("Tách danh sách trò chuyện thành hai thẻ Ưu tiên và Khác");
        let change = |_: &mut Self, on: bool, _: &mut Window, cx: &mut Context<Self>| {
            cx.emit(SettingsEvent::SplitInbox(on));
        };
        let split = self.toggle_row("Chia mục Ưu tiên và Khác", about, split, change, cx);
        let organize = rows([self.switch(Switch::QuickMessages, cx), split], cx);
        let excel = rows(self.options(Choice::ExcelPaste, window, cx), cx);
        let keys = rows(self.options(Choice::SendKey, window, cx), cx);
        let writing = [Switch::Markdown, Switch::StarBold, Switch::DoubleClickReply, Switch::TypingIndicator];
        let writing = writing.map(|switch| self.switch(switch, cx)).into_iter();
        let speeds = [Slider::WheelSpeed, Slider::TrackpadSpeed].map(|slider| self.slider(slider, true, cx));
        let writing = rows(writing.chain(speeds), cx);
        let about_hidden = "Bảo vệ các cuộc trò chuyện riêng tư bằng mã PIN 4 số riêng biệt";
        let about_excel = "Định dạng hiển thị khi dán dữ liệu bảng tính vào khung chat";
        let hidden = self.hidden_chats(cx);
        let sections = [
            self.section("Tổ chức & Soạn thảo nhanh", None, organize, cx),
            self.quick_replies(window, cx),
            self.section(HIDDEN_CHATS, Some(about_hidden), hidden, cx),
            self.section("Hiển thị nội dung file Excel", Some(about_excel), excel, cx),
            self.section("Phím tắt gửi tin nhắn", None, keys, cx),
            self.section("Cài đặt soạn thảo & Cuộn", None, writing, cx),
        ];
        sections.map(IntoElement::into_any_element).into()
    }

    fn quick_replies(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let pal = palette(cx);
        let reset = button("reset-replies", "Khôi phục mặc định").on_click(cx.listener(|view, _, window, cx| {
            view.take_marked(cx);
            view.change(cx, reset_quick_replies);
            view.show_replies(window, cx);
        }));
        let about = caption("Từ chối cuộc gọi đến kèm tin nhắn soạn sẵn (tối đa 5 mẫu)", cx);
        let title = div().relative().flex().flex_col().flex_1().min_w_0().gap(pt(ROW_GAP));
        let title = title.child(self.anchor(QUICK_REPLIES)).child(label(QUICK_REPLIES)).child(about);
        let mut list = div().flex().flex_col().gap(pt(10.0));
        for (index, field) in self.replies.iter().enumerate() {
            let remove = cx.listener(move |view, _, window, cx| {
                view.take_marked(cx);
                view.change(cx, |settings| {
                    if index < settings.quick_reply_items.len() {
                        settings.quick_reply_items.remove(index);
                    }
                });
                view.show_replies(window, cx);
            });
            let remove = Press::new(("remove-reply", index), "Xóa mẫu này")
                .tooltip(Some("Xóa mẫu này".into()))
                .radius(6.0)
                .on_click(Some(std::rc::Rc::new(remove)))
                .render(window, cx)
                .justify_center()
                .size(pt(LINE))
                .bg(soft_tint(&pal, pal.danger))
                .border(pt(1.0))
                .border_color(soft_stroke(&pal, pal.danger))
                .text_color(pal.danger_text)
                .child(icon(lucide::X, 13.0));
            let field = TextField::new(field, format!("Mẫu {}", index + 1)).height(LINE).tight();
            list = list.child(div().flex().gap(pt(8.0)).child(div().flex_1().min_w_0().child(field)).child(remove));
        }
        if self.replies.len() < MAX_QUICK_REPLIES {
            let field = TextField::new(&self.new_reply, "Mẫu phản hồi nhanh mới").height(LINE).tight();
            let add = main_button("add-reply", "+ Thêm").width(78.0);
            let add = add.on_click(cx.listener(|view, _, window, cx| view.add_reply(window, cx)));
            list = list.child(div().flex().gap(pt(8.0)).child(div().flex_1().min_w_0().child(field)).child(add));
        }
        let card = card(cx).child(self.switch(Switch::QuickReplies, cx)).child(divider(cx)).child(list);
        div().flex().flex_col().gap(pt(12.0)).child(line(title, reset)).child(card)
    }

    fn hidden_chats(&self, cx: &mut Context<Self>) -> gpui::Div {
        let pal = palette(cx);
        let settings = self.settings.read(cx);
        let (has_pin, count) = (settings.has_hidden_chat_pin(), settings.hidden_threads.len());
        let manage = |task: PinTask| {
            cx.listener(move |_: &mut Self, _: &gpui::ClickEvent, _, cx| cx.emit(SettingsEvent::ManagePin(task)))
        };
        let [set, change, remove, forget] =
            [PinTask::Set, PinTask::Change, PinTask::Remove, PinTask::Forget].map(manage);
        if !has_pin {
            let text = label("Chưa thiết lập mã PIN ẩn trò chuyện").text_color(pal.text_secondary);
            return card(cx).child(line(text, main_button("set-pin", "Thiết lập mã PIN 4 số").on_click(set)));
        }
        let state = div().flex().items_center().gap(pt(8.0)).text_color(pal.accent_online);
        let state = state.child(icon(lucide::LOCK, 13.0)).child(body("Đang bật · Đã thiết lập mã PIN 4 số"));
        let about = format!("Đang ẩn {count} cuộc trò chuyện · Gõ mã PIN hoặc tên vào ô Tìm kiếm để mở lại.");
        let lock = cx.listener(|view, _: &gpui::ClickEvent, _, cx| {
            view.unlocked = false;
            cx.emit(SettingsEvent::LockHiddenChats);
            cx.notify();
        });
        let lock = self.unlocked.then(|| button("lock-hidden", "Khoá lại ngay").on_click(lock));
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap(pt(8.0))
            .child(button("change-pin", "Đổi mã PIN").on_click(change))
            .children(lock)
            .child(danger_button("stop-pin", "Tắt mã PIN").on_click(remove))
            .child(button("forgot-pin", "Quên mã PIN").on_click(forget));
        card(cx).gap(pt(14.0)).child(state.pt(pt(6.0))).child(caption(about, cx)).child(buttons.pt(pt(4.0)))
    }

    pub(super) fn utilities(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pal = palette(cx);
        let stickers = rows([self.switch(Switch::SuggestStickers, cx)], cx);
        let accent = pal.accent_online;
        let badges = [
            (Switch::SuggestMentions, lucide::USER, pal.danger, pal.danger_text),
            (Switch::GifSearch, "GIF", pal.primary, pal.primary_hover),
            (Switch::StickerKeywords, lucide::SMILE, accent, accent),
        ];
        let badges = badges.map(|(switch, mark, tint, ink)| {
            let badge = div().flex().flex_none().items_center().justify_center().size(pt(LINE)).rounded(pt(8.0));
            let badge = badge.bg(soft_tint(&pal, tint)).text_color(ink).child(match switch {
                Switch::GifSearch => div().role_text(TextRole::Caption).strong().child(mark),
                _ => icon(mark, 15.0),
            });
            let on = switch.is_on(self.settings.read(cx));
            let change = act(cx, move |view: &mut Self, on, _, cx| view.flip(switch, on, cx));
            let toggle = Toggle::switch(switch.title(), switch.title(), on, change);
            let text = titled(switch.title(), switch.detail().unwrap_or_default(), cx);
            let start = div().flex().flex_1().min_w_0().items_center().gap(pt(8.0)).child(badge).child(text);
            line(start, toggle).relative().child(self.anchor(switch.title())).into_any_element()
        });
        let sections = [
            self.section("Gợi ý nhãn dán", None, stickers, cx),
            self.section("Gợi ý khi soạn tin nhắn", None, rows(badges, cx), cx),
            self.section("Tự động trả lời & Tích hợp trợ lý AI", None, self.auto_reply(cx), cx),
            self.section("Cấu hình mô hình AI", None, self.ai_model(cx), cx),
        ];
        sections.map(IntoElement::into_any_element).into()
    }

    fn auto_reply(&self, cx: &Context<Self>) -> gpui::Div {
        let (active, all) = self.helpers.as_ref().map(|helpers| helpers.answers).unwrap_or_default();
        let count = format!("Quy tắc trả lời tự động: {active}/{all} đang hoạt động");
        let about = "Hỗ trợ kết nối cổng API cục bộ và giao thức MCP để tích hợp với các trợ lý AI (Claude, Cursor…).";
        let export = button("export-replies", "Xuất tệp mẫu quy tắc trả lời (JSON)");
        let export = export.on_click(cx.listener(|view, _, _, cx| {
            let mut rules = load_autoreply_rules();
            if rules.is_empty() {
                rules.push(AutoReplyRule::sample());
            }
            match save_autoreply_rules(&rules) {
                Ok(()) => view.told("Đã lưu cấu hình mẫu autoreply_rules.json", cx),
                Err(error) => cx.emit(SettingsEvent::Failed(format!("Lỗi lưu autoreply_rules.json: {error}"))),
            }
            view.helpers = Some(Helpers::read());
            cx.notify();
        }));
        card(cx)
            .child(label(count))
            .child(caption(about, cx).pt(pt(10.0)))
            .child(div().flex().pt(pt(16.0)).child(export))
    }

    fn ai_model(&self, cx: &Context<Self>) -> gpui::Div {
        let pal = palette(cx);
        let found = self.helpers.as_ref().and_then(|helpers| helpers.opencode.clone()).map(|(model, address)| {
            let texts = [format!("opencode đang dùng: {model}"), format!("Endpoint: {address}")];
            let [model_line, address_line] = texts;
            let take = cx.listener(move |view, _, window, cx| {
                let model = crate::llm::parse_opencode_model(&model).map(|(_, model)| model).unwrap_or_default();
                view.change(cx, |settings| {
                    settings.llm_base_url.clone_from(&address);
                    if settings.llm_model.trim().is_empty() {
                        settings.llm_model = model;
                    }
                });
                view.show_stored(&[Field::AiAddress, Field::AiModel], window, cx);
                view.told("Đã đồng bộ endpoint từ opencode", cx);
            });
            let take = button("take-opencode", "Đồng bộ model từ opencode").on_click(take);
            let frame = div().flex().flex_col().gap(pt(ROW_GAP)).px(pt(11.0)).py(pt(9.0)).mb(pt(16.0));
            let frame = frame.bg(pal.bg_input).border(pt(1.0)).border_color(pal.border).rounded(pt(8.0));
            let take = div().flex().pt(pt(8.0)).child(take);
            frame.child(label(model_line)).child(caption(address_line, cx)).child(take)
        });
        let fields = [
            ("Base URL (tương thích OpenAI)", Field::AiAddress),
            ("API key", Field::AiKey),
            ("Tên Model", Field::AiModel),
        ];
        let fields = fields.into_iter().filter_map(|(name, field)| {
            Some(Self::named_field(name, self.field(field)?).relative().child(self.anchor(name)))
        });
        let save = main_button("save-ai", "Lưu").on_click(cx.listener(|view, _, _, cx| {
            view.finish(cx);
            view.told("Đã lưu cấu hình AI", cx);
        }));
        let check = button("check-ai", "Kiểm tra kết nối").on_click(cx.listener(|view, _, _, cx| {
            view.take_marked(cx);
            let all = view.settings.read(cx);
            let (address, key, model) = (&all.llm_base_url, &all.llm_api_key, &all.llm_model);
            let used = crate::llm::UnifiedProvider::from_settings(address, key, model).ep;
            view.ai_check = Some(format!("→ {} · {}", used.source, used.model));
            cx.notify();
        }));
        let result = self.ai_check.clone().map(|text| label(text).text_color(pal.text_secondary));
        let buttons = div().flex().flex_wrap().items_center().gap(pt(8.0)).pt(pt(2.0));
        let note = "Biến môi trường CTDOZ_BASE_URL / CTDOZ_API_KEY / CTDOZ_MODEL luôn được ưu tiên.";
        card(cx)
            .children(found)
            .child(div().flex().flex_col().gap(pt(14.0)).children(fields))
            .child(buttons.mt(pt(14.0)).child(save).child(check).children(result))
            .child(caption(note, cx).pt(pt(10.0)))
    }
}
