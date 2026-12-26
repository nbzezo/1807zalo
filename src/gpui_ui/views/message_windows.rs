//! Small windows about a message: who reacted to it, and what it said before it was edited.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, AnyElement, App, AppContext, Context, Div, Entity, EventEmitter, FocusHandle, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Window,
};

use super::workspace::Workspace;
use crate::app_core::model::message_actions::Reactor;
use crate::clock::message_time;
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::pictures;
use crate::gpui_ui::text::{sign, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, view_size};
use crate::store::{db_path_for_account, MessageEditRecord};
use crate::text_norm::nfc;
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

const FACE: f32 = 34.0;

pub struct WindowClosed;

/// Who reacted to a message.
pub struct ReactorWindow {
    workspace: Entity<Workspace>,
    /// Conversation and message.
    message: (String, String),
    tab: Option<i32>,
    focus: FocusHandle,
    _followed: Subscription,
}

impl EventEmitter<WindowClosed> for ReactorWindow {}

impl ReactorWindow {
    /// Takes the focus.
    pub fn new(
        message: (String, String),
        workspace: Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let followed = cx.observe(&workspace, |view, page, cx| {
            if page.read(cx).reactors(&view.message.0, &view.message.1, None).is_none() {
                cx.emit(WindowClosed);
            }
            cx.notify();
        });
        Self { workspace, message, tab: None, focus, _followed: followed }
    }
}

/// An emoji `side` points large.
fn emoji(text: &str, side: f32, cx: &mut App) -> AnyElement {
    match pictures::reaction(text, cx) {
        Some(picture) => img(picture).size(pt(side)).flex_none().into_any_element(),
        None => div().flex_none().role_text(TextRole::Title).child(text.to_owned()).into_any_element(),
    }
}

fn reactor_row(row: &Reactor, cx: &mut App) -> Div {
    let pal = palette(cx);
    let face = match &row.who {
        Some((name, avatar)) => photo(name, false, avatar.as_deref(), FACE, cx).flex_none(),
        None => {
            let face = div().flex().flex_none().items_center().justify_center().size(pt(FACE));
            face.rounded(pt(FACE * 0.5)).bg(pal.bg_input).text_color(pal.text_muted).child(sign("?", 15.0))
        }
    };
    let ink = if row.who.is_some() { pal.text_primary } else { pal.text_muted };
    let name = div().flex_1().min_w_0().pl(pt(6.0)).role_text(TextRole::Body).text_color(ink);
    let marks = row.emoji.iter().rev().flat_map(|(text, count)| {
        let count = (*count > 1).then(|| {
            let count = div().role_text(TextRole::Label).text_color(pal.text_secondary).child(count.to_string());
            count.into_any_element()
        });
        std::iter::once(emoji(text, 20.0, cx)).chain(count)
    });
    let marks: Vec<_> = marks.collect();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(pt(8.0))
        .pb(pt(10.0))
        .child(face)
        .child(name.child(nfc(row.name()).into_owned()))
        .children(marks)
}

impl Render for ReactorWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let view = view_size(window);
        let size = ((view.0 - 24.0).clamp(240.0, 340.0), (view.1 - 32.0).clamp(240.0, 380.0));
        let shown = self.workspace.read(cx).reactors(&self.message.0, &self.message.1, self.tab);
        let shown = shown.map(|reactors| {
            let chip = |id: usize, name: String, kind: Option<i32>, cx: &Context<Self>| {
                let on = reactors.tab == kind;
                let pick = cx.listener(move |view, _, _, cx| {
                    view.tab = kind;
                    cx.notify();
                });
                let chip = Press::new(("reactor-tab", id), name).toggle(gpui::accesskit::Role::Tab, on);
                (chip.radius(8.0).on_click(Some(std::rc::Rc::new(pick))), on)
            };
            let dress = |(chip, on): (Press, bool), window: &mut Window, cx: &mut App| {
                let chip = chip.render(window, cx).flex_none().gap(pt(4.0)).px(pt(9.0)).py(pt(5.0)).border(pt(1.0));
                let chip = chip.role_text(TextRole::Label).whitespace_nowrap();
                chip.map(|el| {
                    if on {
                        el.bg(pal.bg_selected).border_color(pal.bg_selected)
                    } else {
                        let el = el.bg(pal.bg_elevated).border_color(pal.border);
                        el.hover(|style| style.bg(pal.bg_hover).border_color(pal.primary))
                    }
                })
            };
            let all = format!("Tất cả {}", reactors.total);
            let first = dress(chip(0, all.clone(), None, cx), window, cx).child(all).into_any_element();
            let kinds = reactors.tabs.iter().enumerate().map(|(at, tab)| {
                let chip = chip(at + 1, format!("{} {}", tab.emoji, tab.count), Some(tab.kind), cx);
                let picture = emoji(&tab.emoji, 16.0, cx);
                dress(chip, window, cx).child(picture).child(tab.count.to_string()).into_any_element()
            });
            let kinds: Vec<_> = kinds.collect();
            let clear = (reactors.total > 0).then(|| {
                let clear =
                    FormButton::raised("reactor-clear", "Bỏ thả cảm xúc").letter(lucide::X).role(TextRole::Label);
                clear.ink(pal.danger_text).on_click(cx.listener(|view, _, _, cx| {
                    view.workspace.update(cx, |page, _| page.unreact(&view.message.0, &view.message.1));
                    cx.emit(WindowClosed);
                }))
            });
            let tabs = div().flex().flex_none().flex_wrap().gap(pt(4.0)).child(first).children(kinds).children(clear);
            let line = div().flex_none().h(pt(1.0)).my(pt(8.5)).bg(pal.border);
            let none = reactors
                .rows
                .is_empty()
                .then(|| div().role_text(TextRole::Label).text_color(pal.text_muted).child("Chưa có dữ liệu cảm xúc."));
            let rows = reactors.rows.iter().map(|row| reactor_row(row, cx));
            let rows: Vec<_> = rows.collect();
            let list = div().id("reactors").flex().flex_col().flex_1().min_h_0().overflow_y_scroll();
            let content = div().flex().flex_col().h(pt(size.1 - 48.0));
            content.child(tabs).child(line).child(list.children(none).children(rows))
        });
        let close = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        let card = FloatingWindow::new("reactor-window", "Cảm xúc", div().children(shown), close).sized(size.0, size.1);
        card.track_focus(&self.focus)
    }
}

/// What a message said before it was edited.
pub struct HistoryWindow {
    /// What it says now.
    text: String,
    /// `None` until the store answered.
    edits: Option<Vec<MessageEditRecord>>,
    focus: FocusHandle,
}

impl EventEmitter<WindowClosed> for HistoryWindow {}

impl HistoryWindow {
    /// Takes the focus.
    pub fn new(
        msg_id: String,
        text: String,
        workspace: &Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        if workspace.read(cx).is_wiping() {
            return Self { text, edits: Some(Vec::new()), focus };
        }
        let (reply, answer) = std::sync::mpsc::channel();
        crate::store_jobs::shared().submit_with_reply(
            db_path_for_account(&workspace.read(cx).account().uin),
            "gpui::edit_history",
            move |store| Ok(store.list_message_edits(&msg_id)),
            move |edits| drop(reply.send(edits.unwrap_or_default())),
        );
        let answer = cx.background_spawn(async move { answer.recv() });
        cx.spawn(async move |view, cx| {
            let edits = answer.await.unwrap_or_default();
            let _ = view.update(cx, |view, cx| {
                view.edits = Some(edits);
                cx.notify();
            });
        })
        .detach();
        Self { text, edits: None, focus }
    }

    pub fn edits(&self) -> Option<&[MessageEditRecord]> {
        self.edits.as_deref()
    }
}

impl Render for HistoryWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let view = view_size(window);
        let size = ((view.0 - 24.0).clamp(260.0, 420.0), (view.1 - 32.0).clamp(220.0, 320.0));
        let quiet = |text: &'static str| div().role_text(TextRole::Label).text_color(pal.text_muted).child(text);
        let before = match &self.edits {
            None => quiet("Đang tải lịch sử sửa…").into_any_element(),
            Some(edits) if edits.is_empty() => quiet("Không tìm thấy bản cũ (có thể DB đã xóa).").into_any_element(),
            Some(edits) => {
                let rows = edits.iter().enumerate().map(|(at, edit)| {
                    let when = format!("Bản {} · {}", at + 1, message_time(edit.edited_at * 1000));
                    let when = div().role_text(TextRole::Caption).text_color(pal.text_muted).child(when);
                    let text = div().role_text(TextRole::Body).text_color(pal.text_secondary);
                    let text = text.child(edit.old_text.clone());
                    div().flex().flex_col().flex_none().gap(pt(6.0)).pb(pt(18.0)).child(when).child(text)
                });
                let list = div().id("edits").flex().flex_col().min_h_0().overflow_y_scroll();
                list.children(rows).into_any_element()
            }
        };
        let line = div().flex_none().h(pt(1.0)).my(pt(2.5)).bg(pal.border);
        let now = div().flex_none().role_text(TextRole::Caption).text_color(pal.text_muted);
        let text = div().flex_none().role_text(TextRole::Body).text_color(pal.text_primary).child(self.text.clone());
        let content = div().flex().flex_col().flex_1().min_h_0().gap(pt(6.0));
        let content = content.child(before).child(line).child(now.child("Bản hiện tại:")).child(text);
        let close = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        let card =
            FloatingWindow::new("history-window", "Lịch sử sửa", content, close).in_corner(size.0).movable(size.1);
        card.track_focus(&self.focus)
    }
}
