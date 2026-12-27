//! Small window beside the button of the sync in the navigation.

use std::sync::atomic::Ordering;
use std::time::Duration;

use gpui::accesskit::Role;
use gpui::{
    div, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, InteractiveElement, IntoElement, MouseDownEvent,
    ParentElement, Render, StatefulInteractiveElement, Styled, Task, Window,
};

use super::chat::send;
use super::settings_rows::{accent_button, body, button, danger_button, label, main_button};
use super::settings_sync::{act, buttons, phone_controls, tone_color};
use super::sync_work::is_syncing;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::model::phone_sync::SyncTone;
use crate::app_core::worker::WorkerCmd;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, soft_stroke, soft_tint, view_edges, view_size};
use crate::history_sync::{PHONE_SYNC_RUNNING, RUNNING};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

/// Height of the foot of the navigation. A click there toggles the window itself.
const FOOT: f32 = 120.0;
const LOOK: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SyncMenuEvent {
    Closed,
    /// Open the page of the settings about the sync.
    Settings,
}

pub struct SyncMenu {
    workspace: Entity<Workspace>,
    focus: FocusHandle,
    _progress: Task<()>,
}

impl EventEmitter<SyncMenuEvent> for SyncMenu {}

fn line(cx: &Context<SyncMenu>) -> Div {
    div().flex_none().h(pt(1.0)).mt(pt(19.0)).mb(pt(15.0)).bg(palette(cx).border)
}

/// Read the list of conversations from the server again.
fn read_list(_: &mut Workspace, cx: &mut Context<Workspace>) {
    send(WorkerCmd::RefreshThreads);
    cx.emit(WorkspaceEvent::Told("Đang làm mới danh sách hội thoại…".to_owned()));
}

impl SyncMenu {
    /// Takes the focus.
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let progress = cx.spawn(async move |view, cx| {
            let mut was_busy = false;
            loop {
                cx.background_executor().timer(LOOK).await;
                let busy = is_syncing();
                if (busy || was_busy) && view.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
                was_busy = busy;
            }
        });
        Self { workspace, focus, _progress: progress }
    }

    fn head(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let mark = self.workspace.read(cx).sync().mark();
        let (text, color) = match mark.dot {
            _ if PHONE_SYNC_RUNNING.load(Ordering::Relaxed) => (mark.label, pal.accent_online),
            _ if RUNNING.load(Ordering::Relaxed) => ("Nhóm & Cloud".to_owned(), pal.primary_hover),
            Some(SyncTone::Failed) => ("Lỗi gần nhất".to_owned(), pal.danger_text),
            Some(tone) => ("Cảnh báo".to_owned(), tone_color(tone, cx)),
            None => ("Sẵn sàng".to_owned(), pal.text_secondary),
        };
        let state = label(text)
            .flex_none()
            .px(pt(7.0))
            .py(pt(2.0))
            .bg(soft_tint(&pal, color))
            .border(pt(1.0))
            .border_color(soft_stroke(&pal, color))
            .rounded(pt(10.0))
            .text_color(color)
            .font_weight(FontWeight::BOLD);
        let close = std::rc::Rc::new(cx.listener(|_, _, _, cx| cx.emit(SyncMenuEvent::Closed)));
        let close = Press::new("sync-menu-close", "Đóng")
            .tooltip(Some("Đóng".into()))
            .radius(6.0)
            .on_click(Some(close))
            .render(window, cx)
            .w(pt(32.0))
            .h(pt(28.0))
            .justify_center()
            .border(pt(1.0))
            .border_color(pal.border)
            .text_color(pal.text_secondary)
            .hover(|style| style.bg(pal.bg_hover))
            .child(icon(lucide::X, 13.0));
        let title = div().flex().flex_1().min_w_0().items_center().gap(pt(12.0));
        let title = title.child(body("Đồng bộ tin nhắn").flex_none()).child(state);
        div().flex().flex_none().items_center().child(title).child(close)
    }

    fn chats(&self, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let workspace = self.workspace.read(cx);
        let (threads, messages) = workspace.stored_counts();
        let status = workspace.sync().chats.clone();
        let kept = format!("Đã lưu {threads} hội thoại ({messages} tin nhắn) trên máy.");
        let top = div()
            .flex()
            .flex_col()
            .child(body("Đồng bộ Nhóm & Cloud của tôi"))
            .child(label(kept).pt(pt(9.0)).text_color(pal.text_secondary));
        if RUNNING.load(Ordering::Relaxed) {
            let stop = danger_button("sync-chats-stop", "Dừng");
            let stop = stop.on_click(act(&self.workspace, |view, cx| view.stop_chats_sync(cx)));
            let status = label(status).pt(pt(10.0)).text_color(pal.primary_hover);
            return top.child(status).child(div().flex().pt(pt(8.0)).child(stop));
        }
        let start = main_button("sync-chats", "Đồng bộ Nhóm & Cloud").letter(lucide::REFRESH);
        let start = start.on_click(act(&self.workspace, |view, cx| view.sync_chats(cx)));
        let list = button("sync-list", "Làm mới danh sách").on_click(act(&self.workspace, read_list));
        top.child(buttons().pt(pt(14.0)).child(start).child(list))
    }
}

impl Render for SyncMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let (width, height) = view_size(window);
        let nav_width = self.workspace.read(cx).nav_width();
        let about = "Cập nhật tin nhắn cá nhân và nhóm gần đây từ Zalo trên điện thoại (Sync V2/V1).";
        let phone = div()
            .flex()
            .flex_col()
            .child(body("Đồng bộ từ điện thoại"))
            .child(label(about).pt(pt(9.0)).text_color(pal.text_secondary))
            .children(phone_controls(&self.workspace, 14.0, cx));
        let settings = accent_button("sync-settings", "Mở Cài đặt đồng bộ & Nhập sao lưu…").letter(lucide::SETTINGS);
        let settings = settings.on_click(cx.listener(|_, _, _, cx| cx.emit(SyncMenuEvent::Settings)));
        let page = div()
            .id("sync-menu-page")
            .flex()
            .flex_col()
            .max_h(pt((height - 56.0).clamp(220.0, 560.0)))
            .overflow_y_scroll()
            .child(phone)
            .child(line(cx))
            .child(self.chats(cx))
            .child(line(cx))
            .child(div().flex().child(settings));
        let (left, _, _, bottom) = view_edges(window);
        let own_area = (pt_px(left + nav_width, window), pt_px(bottom - FOOT, window));
        let outside = cx.listener(move |_, event: &MouseDownEvent, _, cx| {
            if event.position.x > own_area.0 || event.position.y < own_area.1 {
                cx.emit(SyncMenuEvent::Closed);
            }
        });
        div()
            .id("sync-menu")
            .role(Role::Dialog)
            .aria_label("Đồng bộ tin nhắn")
            .track_focus(&self.focus)
            .absolute()
            .left(pt(nav_width + 6.0))
            .bottom(pt(14.0))
            .w(pt((width - 84.0).clamp(280.0, 360.0) + 24.0))
            .p(pt(11.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .text_color(pal.text_primary)
            .role_text(TextRole::Body)
            .occlude()
            .on_mouse_down_out(outside)
            .child(self.head(window, cx))
            .child(line(cx))
            .child(page)
    }
}
