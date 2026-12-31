//! "Mã QR của tôi": the code others scan to become a friend of the account.

use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use gpui::{
    div, img, AppContext, Context, Div, Entity, EventEmitter, FocusHandle, IntoElement,
    ParentElement, Render, RenderImage, Styled, Subscription, Window,
};

use super::chat_tools::{ToolAnswer, Waiting};
use super::form_parts::{about, room_for};
use super::message_windows::WindowClosed;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::attachments::pick_save_path;
use crate::app_core::desktop::FolderPick;
use crate::app_core::model::fetched::Fetched;
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::button::Button;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::notice::{Notice, Tone};
use crate::gpui_ui::components::paint::{spinner, SPINNER};
use crate::gpui_ui::pictures::drawable;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, soft_tint, view_size, white};
use crate::gpui_ui::toasts::ToastAction;
use crate::storage_manager::ensure_user_download_dir;
use crate::ui_core::lucide;
use crate::ui_core::toast::ToastKind;
use crate::ui_core::type_scale::TextRole;
use crate::zalo_tools::{ToolDone, ToolJob};

const WIDTH: f32 = 420.0;
const CODE: f32 = 220.0;
const EDGE: f32 = 10.0;
/// Room around the code and the name of its owner.
const CARD: f32 = 16.0;
const NOT_READ: &str = "Không đọc được mã QR Zalo gửi về.";

/// Name of the file the picture `bytes` is saved in.
fn file_name(bytes: &[u8]) -> String {
    let kind = image::guess_format(bytes).ok().and_then(|format| format.extensions_str().first().copied());
    format!("ma-qr-zalo.{}", kind.unwrap_or("png"))
}

/// Put `bytes` in a new file at `path`.
fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::OpenOptions::new().write(true).create_new(true).open(path)?.write_all(bytes)
}

impl Workspace {
    /// Put a picture on the clipboard.
    fn copy_picture_bytes(&mut self, bytes: Arc<Vec<u8>>, cx: &mut Context<Self>) {
        let copied = cx.background_spawn(async move { crate::clipboard_image_copy::copy_image_bytes(&bytes) });
        cx.spawn(async move |view, cx| {
            let copied = copied.await;
            let _ = view.update(cx, |_, cx| match copied {
                Ok(()) => cx.emit(WorkspaceEvent::Told("Đã chép ảnh mã QR".to_owned())),
                Err(error) => cx.emit(WorkspaceEvent::Failed(format!("Không chép được ảnh: {error}"))),
            });
        })
        .detach();
    }

    /// Keep a picture in a file of the user's choice.
    fn save_picture_bytes(&mut self, bytes: Arc<Vec<u8>>, cx: &mut Context<Self>) {
        let folder = self.settings.read(cx).download_dir.clone();
        let saved = cx.background_spawn(async move {
            let start = ensure_user_download_dir(&folder).unwrap_or_else(|_| crate::account_manager::os_downloads_dir());
            match pick_save_path(&start, &file_name(&bytes)) {
                FolderPick::Picked(path) => {
                    std::fs::write(&path, bytes.as_slice()).map(|()| Some(path)).map_err(|error| error.to_string())
                }
                FolderPick::Cancelled => Ok(None),
                FolderPick::LaunchFailed(why) => Err(why),
            }
        });
        cx.spawn(async move |view, cx| {
            let saved = saved.await;
            let _ = view.update(cx, |_, cx| match saved {
                Ok(None) => {}
                Ok(Some(path)) => cx.emit(WorkspaceEvent::Offered {
                    text: "Đã lưu ảnh mã QR".to_owned(),
                    kind: ToastKind::Info,
                    action: ToastAction::Reveal(path.to_string_lossy().into_owned()),
                }),
                Err(why) => cx.emit(WorkspaceEvent::Failed(format!("Không lưu được ảnh: {why}"))),
            });
        })
        .detach();
    }

    /// Let a picture wait in the box of the open conversation.
    fn attach_picture_bytes(&mut self, bytes: Arc<Vec<u8>>, cx: &mut Context<Self>) {
        let Some((to_id, _)) = self.open_chat().filter(|_| self.can_compose(cx)) else { return };
        let written = cx.background_spawn(async move {
            let folder = std::env::temp_dir().join(format!("zalo_qr_{}", crate::chat::next_client_message_id()));
            std::fs::create_dir(&folder)?;
            let path = folder.join(file_name(&bytes));
            write_new(&path, &bytes).map(|()| path)
        });
        cx.spawn(async move |view, cx| {
            let written = written.await;
            let _ = view.update(cx, |view, cx| match written {
                Ok(path) => view.prepare_files(to_id, vec![path]),
                Err(error) => cx.emit(WorkspaceEvent::Failed(format!("Không gửi được ảnh: {error}"))),
            });
        })
        .detach();
    }
}

struct Code {
    /// The file as Zalo sent it.
    bytes: Arc<Vec<u8>>,
    image: Arc<RenderImage>,
}

pub struct OwnCodeWindow {
    workspace: Entity<Workspace>,
    code: Fetched<Code>,
    waiting: Option<Waiting>,
    focus: FocusHandle,
    _answers: Subscription,
}

impl EventEmitter<WindowClosed> for OwnCodeWindow {}

impl OwnCodeWindow {
    /// Takes the focus.
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let answers = cx.subscribe(&workspace, |view, _, answer: &ToolAnswer, cx| view.answered(answer, cx));
        let mut code = Self { workspace, code: Fetched::default(), waiting: None, focus, _answers: answers };
        code.read(cx);
        code
    }

    /// Whether the code is on screen.
    pub fn has_code(&self) -> bool {
        self.code.known().is_some()
    }

    pub fn error(&self) -> Option<&str> {
        self.code.error()
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.code.start();
        self.waiting = self.workspace.update(cx, |page, cx| page.ask_tool(ToolJob::ReadQr, None, cx));
        if self.waiting.is_none() {
            self.code.answered(Err("Chưa gửi được yêu cầu.".to_owned()));
        }
        cx.notify();
    }

    fn answered(&mut self, answer: &ToolAnswer, cx: &mut Context<Self>) {
        if !self.waiting.as_ref().is_some_and(|waiting| waiting.is_for(answer)) {
            return;
        }
        self.waiting = None;
        let bytes = match &answer.result {
            Ok(ToolDone::Qr(bytes)) => bytes.clone(),
            Ok(_) => return self.code_read(Err(NOT_READ.to_owned()), cx),
            Err(trouble) => return self.code_read(Err(trouble.text.clone()), cx),
        };
        let read = cx.background_spawn(async move {
            let pixels = image::load_from_memory(&bytes).map_err(|_| NOT_READ.to_owned())?.into_rgba8();
            Ok(Code { bytes, image: drawable(pixels) })
        });
        cx.spawn(async move |view, cx| {
            let read = read.await;
            let _ = view.update(cx, |view, cx| view.code_read(read, cx));
        })
        .detach();
    }

    fn code_read(&mut self, read: Result<Code, String>, cx: &mut Context<Self>) {
        self.code.answered(read);
        cx.notify();
    }

    fn copy(&self, cx: &mut Context<Self>) {
        let Some(code) = self.code.known() else { return };
        let bytes = code.bytes.clone();
        self.workspace.update(cx, |page, cx| page.copy_picture_bytes(bytes, cx));
    }

    fn save(&self, cx: &mut Context<Self>) {
        let Some(code) = self.code.known() else { return };
        let bytes = code.bytes.clone();
        self.workspace.update(cx, |page, cx| page.save_picture_bytes(bytes, cx));
    }

    fn send(&self, cx: &mut Context<Self>) {
        let Some(code) = self.code.known() else { return };
        let bytes = code.bytes.clone();
        self.workspace.update(cx, |page, cx| page.attach_picture_bytes(bytes, cx));
        cx.emit(WindowClosed);
    }

    fn picture(&self, side: f32, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let frame = div().flex().items_center().justify_center().size(pt(side + 2.0 * EDGE)).rounded(pt(12.0));
        if let Some(code) = self.code.known() {
            return frame.bg(white()).child(img(code.image.clone()).size(pt(side)));
        }
        let frame = frame.bg(pal.bg_elevated).text_color(pal.text_secondary);
        if self.code.error().is_none() {
            return frame.child(spinner("own-code-reading", SPINNER, pal.primary));
        }
        let again = Button::secondary("code-again", "Thử lại");
        let again = again.on_click(cx.listener(|view, _, _, cx| view.read(cx)));
        let failed = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(pt(6.0))
            .child(icon(lucide::QR_CODE, 26.0))
            .child(div().role_text(TextRole::Body).strong().text_color(pal.text_primary).child("Chưa tải được mã QR"))
            .child(div().role_text(TextRole::Label).child("Kiểm tra mạng rồi thử lại."))
            .child(again);
        frame.child(failed)
    }
}

impl Render for OwnCodeWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let view = view_size(window);
        let width = room_for(WIDTH, window);
        let side = CODE.min(width - 2.0 * (EDGE + CARD)).min((view.1 - 370.0).max(120.0));
        let account = self.workspace.read(cx).account().clone();
        let is_closed = !self.workspace.read(cx).settings.read(cx).friend_src_qr;
        let can_send = self.workspace.read(cx).open_chat().is_some();
        let who = div()
            .max_w_full()
            .flex()
            .items_center()
            .gap(pt(10.0))
            .child(photo(&account.name, false, account.avatar.as_deref(), 40.0, cx).flex_none())
            .child(
                div()
                    .min_w_0()
                    .child(div().truncate().role_text(TextRole::Body).strong().child(account.name.clone()))
                    .child(div().role_text(TextRole::Label).text_color(pal.text_secondary).child("Zalo")),
            );
        let has_code = self.has_code();
        let all = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .w_full()
            .gap(pt(8.0))
            .child(
                Button::secondary("code-copy", "Chép ảnh")
                    .glyph(lucide::COPY)
                    .enabled(has_code)
                    .on_click(cx.listener(|view, _, _, cx| view.copy(cx))),
            )
            .child(
                Button::secondary("code-save", "Lưu ảnh")
                    .glyph(lucide::DOWNLOAD)
                    .enabled(has_code)
                    .on_click(cx.listener(|view, _, _, cx| view.save(cx))),
            )
            .child(
                Button::primary("code-send", "Gửi vào trò chuyện")
                    .enabled(has_code && can_send)
                    .on_click(cx.listener(|view, _, _, cx| view.send(cx))),
            );
        let notice = is_closed.then(|| {
            let open = Button::secondary("code-privacy", "Mở Quyền riêng tư");
            let open = open.on_click(cx.listener(|view, _, _, cx| {
                view.workspace.update(cx, |_, cx| cx.emit(WorkspaceEvent::PrivacySettings));
                cx.emit(WindowClosed);
            }));
            let text = "Bạn đang tắt “Qua mã QR của tôi” trong Quyền riêng tư, nên người quét có thể không kết bạn được.";
            Notice::new("code-closed", Tone::Warning, text).action(open)
        });
        let card = div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(pt(12.0))
            .p(pt(CARD))
            .rounded(pt(12.0))
            .bg(soft_tint(&pal, pal.primary))
            .child(who)
            .child(self.picture(side, cx))
            .child(about("Mở Zalo trên điện thoại và quét để kết bạn", cx).text_center());
        let content = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(pt(14.0))
            .child(card)
            .child(all)
            .children(notice);
        let close = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        FloatingWindow::new("own-code-window", "Mã QR của tôi", content, close)
            .for_form(width)
            .track_focus(&self.focus)
    }
}
