//! Dialog that shares a message with other conversations.

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, uniform_list, AnyElement, AppContext, Context, Div, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Render, StatefulInteractiveElement, Styled,
    Subscription, UniformListScrollHandle, Window,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::FocusTrapElement;

use super::chat::send;
use super::label_filter::{label_filter, LabelPick};
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::model::labels::keep_known;
use crate::app_core::model::message_actions::{Share, ShareKind, SharePreview, ShareTab, ShareTarget};
use crate::app_core::textures::thumb_cache_key;
use crate::chat::ChatMessage;
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::pictures;
use crate::gpui_ui::scrolling;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, share_scrim, share_shadow, soft_tint, solid, view_size};
use crate::ui_core::lucide;
use crate::ui_core::message_kind::photo_primary_url;
use crate::ui_core::type_scale::TextRole;

const TITLE: &str = "Chia sẻ";
const ROW: f32 = 48.0;
const FACE: f32 = 34.0;

pub struct ShareClosed;

pub struct ShareDialog {
    workspace: Entity<Workspace>,
    share: Share,
    filter: Entity<InputState>,
    note: Entity<InputState>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<ShareClosed> for ShareDialog {}

impl ShareDialog {
    /// Takes the focus.
    pub fn new(
        message: ChatMessage,
        workspace: Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Tìm kiếm…"));
        let note = cx.new(|cx| InputState::new(window, cx).placeholder("Nhập tin nhắn…"));
        let filtered = cx.subscribe(&filter, |view, field, event, cx| {
            if matches!(event, InputEvent::Change) {
                view.share.filter = field.read(cx).value().to_string();
                cx.notify();
            }
        });
        let noted = cx.subscribe(&note, |view, field, event, cx| {
            if matches!(event, InputEvent::Change) {
                view.share.note = field.read(cx).value().to_string();
            }
        });
        let followed = cx.observe(&workspace, |view, page, cx| {
            if let Some(labels) = &page.read(cx).labels {
                keep_known(&mut view.share.labels, &labels.catalog);
            }
            cx.notify();
        });
        let scroll = UniformListScrollHandle::new();
        Self {
            workspace,
            share: Share::new(message),
            filter,
            note,
            scroll,
            focus,
            _subscriptions: [filtered, noted, followed],
        }
    }

    pub fn share(&self) -> &Share {
        &self.share
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let share = &self.share;
        let sent = self.workspace.update(cx, |view, cx| {
            if view.switching {
                cx.emit(WorkspaceEvent::Told("Đang chuyển tài khoản…".to_owned()));
                return false;
            }
            if let Some((commands, told)) = share.send(&view.data.threads, &view.stamp()) {
                commands.into_iter().for_each(send);
                cx.emit(WorkspaceEvent::Told(told));
            }
            true
        });
        if sent {
            cx.emit(ShareClosed);
        }
    }

    fn tabs(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let tabs = ShareTab::ALL.map(|tab| {
            let on = self.share.tab == tab;
            let pick = cx.listener(move |view, _, _, cx| {
                view.share.tab = tab;
                view.scroll.0.borrow().base_handle.set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
                cx.notify();
            });
            Press::new(("share-tab", tab as usize), tab.label())
                .toggle(Role::Tab, on)
                .on_click(Some(std::rc::Rc::new(pick)))
                .render(window, cx)
                .relative()
                .flex_none()
                .h(pt(26.0))
                .px(pt(2.0))
                .pb(pt(6.0))
                .role_text(TextRole::Body)
                .whitespace_nowrap()
                .text_color(if on { pal.primary } else { pal.text_secondary })
                .when(!on, |el| el.hover(|style| style.text_color(pal.text_primary)))
                .when(on, |el| {
                    let line = div().absolute().left_0().right_0().bottom_0().h(pt(2.5)).rounded(pt(1.25));
                    el.child(line.bg(pal.primary))
                })
                .child(tab.label())
        });
        let (view, page) = (cx.entity(), self.workspace.clone());
        let shown = move |cx: &gpui::App| {
            let catalog = page.read(cx).labels.as_ref().map_or(Vec::new(), |labels| labels.catalog.clone());
            (catalog, view.read(cx).share.labels.clone())
        };
        let (view, page) = (cx.entity(), self.workspace.clone());
        let labels = label_filter("share-labels", self.share.labels.len(), shown, move |pick, _, cx| match pick {
            LabelPick::Manage => {
                page.update(cx, |_, cx| cx.emit(WorkspaceEvent::ManageLabels { create: false }));
            }
            LabelPick::Clear | LabelPick::Flip(_) => view.update(cx, |view, cx| {
                pick.apply(&mut view.share.labels);
                cx.notify();
            }),
        });
        div().flex().items_center().gap(pt(14.0)).children(tabs).child(div().flex_1()).child(labels)
    }

    fn row(&self, target: &ShareTarget, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let on = self.share.picked.contains(&target.id);
        let id = target.id.clone();
        let flip = cx.listener(move |view, _, _, cx| {
            view.share.toggle(&id);
            cx.notify();
        });
        let check = div().flex().flex_none().items_center().justify_center().size(pt(17.0)).rounded(pt(4.0));
        let check = check.map(|el| {
            if on {
                el.bg(pal.primary).text_color(pal.primary_fg).child(icon(lucide::CHECK, 11.0).top_0())
            } else {
                el.border(pt(1.2)).border_color(pal.border)
            }
        });
        let face = if target.is_cloud {
            let face = div().flex().flex_none().items_center().justify_center().size(pt(FACE));
            let face = face.rounded(pt(FACE * 0.5)).bg(pal.primary).text_color(pal.primary_fg);
            face.child(icon(lucide::FOLDER_OPEN, 15.5).top_0())
        } else {
            photo(&target.name, target.is_group, target.avatar.as_deref(), FACE, cx).flex_none()
        };
        let group = target.is_group.then(|| {
            let ink = if on { pal.text_secondary } else { pal.text_muted };
            div().flex_none().role_text(TextRole::Caption).text_color(ink).child("Nhóm")
        });
        let dots = target.labels.iter().take(4).map(|color| div().size(pt(9.0)).rounded(pt(4.5)).bg(solid(*color)));
        let more = target.labels.len().saturating_sub(4);
        let more = (more > 0)
            .then(|| div().role_text(TextRole::Caption).text_color(pal.text_secondary).child(format!("+{more}")));
        let dots = div().flex().flex_none().items_center().gap(pt(3.0)).children(dots).children(more);
        Press::new(gpui::ElementId::Name(format!("share-{}", target.id).into()), target.name.clone())
            .toggle(Role::CheckBox, on)
            .radius(8.0)
            .on_click(Some(std::rc::Rc::new(flip)))
            .render(window, cx)
            .w_full()
            .h(pt(ROW))
            .pl(pt(5.5))
            .pr(pt(10.0))
            .gap(pt(8.5))
            .map(|el| if on { el.bg(pal.bg_selected) } else { el.hover(|style| style.bg(pal.bg_hover)) })
            .child(check)
            .child(face)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(pt(2.5))
                    .truncate()
                    .role_text(TextRole::Body)
                    .text_color(pal.text_primary)
                    .child(target.name.clone()),
            )
            .children(group)
            .when(!target.labels.is_empty(), |el| el.child(dots))
            .into_any_element()
    }

    fn preview(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let SharePreview { kind, title, detail } = self.share.preview();
        let picture = photo_primary_url(&self.share.message).filter(|_| kind == ShareKind::Photo);
        let picture = picture.and_then(|url| match pictures::fitted(thumb_cache_key(url), url, 72.0, window, cx) {
            pictures::Shown::Ready(picture) => Some(picture),
            pictures::Shown::Waiting | pictures::Shown::Missing => None,
        });
        let side = div().flex().flex_none().items_center().justify_center().size(pt(36.0));
        let side = match picture {
            Some(picture) => side.child(img(picture).size_full()),
            None => {
                let side = side.rounded(pt(6.0)).bg(soft_tint(&pal, pal.primary)).text_color(pal.primary_hover);
                side.child(icon(kind.glyph(), 16.0).top_0())
            }
        };
        let title = div().role_text(TextRole::Body).text_color(pal.text_primary).child(title);
        let detail = detail.map(|text| div().role_text(TextRole::Label).text_color(pal.text_secondary).child(text));
        div()
            .flex()
            .flex_none()
            .gap(pt(14.0))
            .px(pt(11.0))
            .py(pt(8.0))
            .rounded(pt(8.0))
            .bg(if pal.is_dark { pal.bg_hover } else { pal.bg_input_track })
            .border(pt(1.0))
            .border_color(pal.border)
            .child(side)
            .child(div().flex().flex_col().flex_1().min_w_0().gap(pt(6.0)).child(title).children(detail))
    }
}

impl Render for ShareDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let view = view_size(window);
        let width = (view.0 - 24.0).clamp(320.0, 470.0);
        // The list gives way first; the card never leaves the window.
        let height = ((view.1 - 32.0).clamp(400.0, 590.0) + 63.0).min(view.1);
        let targets = self.workspace.read(cx).share_targets(&self.share, cx);
        let line = || {
            div()
                .flex_none()
                .h(pt(6.0))
                .px(pt(6.0))
                .flex()
                .items_center()
                .child(div().w_full().h(pt(1.0)).bg(pal.border))
        };
        let close = cx.listener(|_, _, _, cx| cx.emit(ShareClosed));
        let cross = Press::new("share-close", "Đóng").radius(6.0).on_click(Some(std::rc::Rc::new(close)));
        let cross = cross.render(window, cx).size(pt(26.0)).justify_center().text_color(pal.text_secondary);
        let cross = cross.hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary));
        let cross = cross.child(icon(lucide::X, 14.5).top_0());
        let title = div().flex_1().role_text(TextRole::Title).text_color(pal.text_primary).child(TITLE);
        let list = if targets.is_empty() {
            let none = "Không tìm thấy người dùng hoặc nhóm phù hợp";
            let none = div().role_text(TextRole::Label).text_color(pal.text_muted).child(none);
            div().flex_1().min_h_0().flex().flex_col().items_center().child(div().h(gpui::relative(0.32))).child(none)
        } else {
            let count = targets.len();
            let rows = cx.processor(move |view, range: std::ops::Range<usize>, window, cx| {
                let shown = targets.get(range).unwrap_or_default().iter();
                shown
                    .map(|target| div().pr(pt(12.0)).pb(pt(6.0)).child(view.row(target, window, cx)))
                    .collect::<Vec<_>>()
            });
            let rows = uniform_list("share-targets", count, rows).track_scroll(&self.scroll).size_full();
            let bar = scrolling::bar(&self.scroll, window, cx);
            div().relative().flex_1().min_h_0().child(rows).child(bar)
        };
        let ready = !self.share.picked.is_empty();
        let send = FormButton::primary("share-send", self.share.button(), true).enabled(ready);
        let send = send.role(TextRole::Label).height(30.0).on_click(cx.listener(|view, _, _, cx| view.submit(cx)));
        let cancel = FormButton::filled("share-cancel", "Huỷ").role(TextRole::Label).height(30.0);
        let cancel = cancel.on_click(cx.listener(|_, _, _, cx| cx.emit(ShareClosed)));
        let card = div()
            .flex()
            .flex_col()
            .w(pt(width))
            .h(pt(height))
            .px(pt(17.0))
            .pt(pt(13.0))
            .pb(pt(15.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .shadow(share_shadow(&pal, window))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().flex().flex_none().items_center().child(title.pb(pt(4.0))).child(cross))
            .child(line().mt(pt(14.0)).mb(pt(12.0)))
            .child(TextField::new(&self.filter, "Tìm kiếm").search())
            .child(self.tabs(window, cx).pt(pt(14.0)))
            .child(line().mt(pt(5.0)).mb(pt(7.0)))
            .child(list)
            .child(self.preview(window, cx).mt(pt(14.0)))
            .child(div().pt(pt(14.0)).child(TextField::new(&self.note, "Nhập tin nhắn").height(34.0).tight()))
            .child(line().mt(pt(13.0)).mb(pt(13.0)))
            .child(div().flex().flex_none().justify_end().gap(pt(8.0)).child(cancel).child(send));
        div()
            .id("share-dialog")
            .role(Role::Dialog)
            .aria_label(TITLE)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(share_scrim(&pal))
            .occlude()
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(ShareClosed)))
            .child(card)
            .focus_trap("share-dialog-focus", &self.focus)
    }
}
