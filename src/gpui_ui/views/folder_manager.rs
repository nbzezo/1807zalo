//! Window that manages the folders of the conversation list.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AppContext, Context, Div, ElementId, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::workspace::Workspace;
use crate::app_core::model::folders::{
    add, by_hand, new_name, set_rule, unlabel, FolderRule, ABOUT, ADD, DELETE, LABELS, NEW_NAME, NONE_YET, TITLE,
};
use crate::app_core::model::labels::LabelChange;
use crate::app_core::settings::ChatFolder;
use crate::gpui_ui::components::check_box::check_box;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::ClickHandler;
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, solid, view_size};
use crate::labels::LabelTarget;
use crate::ui_core::lucide;
use crate::ui_core::type_scale::{self, TextRole};

const GAP: f32 = 6.0;
/// Title row of the window with the room around its content.
const FRAME: f32 = 48.0;

pub struct FolderManagerClosed;

pub struct FolderManager {
    workspace: Entity<Workspace>,
    /// Name of the next folder.
    field: Entity<InputState>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    before: Option<FocusHandle>,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<FolderManagerClosed> for FolderManager {}

impl FolderManager {
    /// Takes the focus.
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let before = window.focused(cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(NEW_NAME));
        let typed = cx.subscribe(&field, |_, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let settings = workspace.read(cx).settings().clone();
        let changed = cx.observe(&settings, |_, _, cx| cx.notify());
        let labeled = cx.observe(&workspace, |_, _, cx| cx.notify());
        let _subscriptions = [typed, changed, labeled];
        Self { workspace, field, scroll: ScrollHandle::new(), focus, before, _subscriptions }
    }

    /// What had the focus before the window.
    pub fn focused_before(&self) -> Option<FocusHandle> {
        self.before.clone()
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.field.read(cx).value();
        let settings = self.workspace.read(cx).settings().clone();
        let added = settings.update(cx, |settings, cx| {
            let added = add(settings, &typed);
            if added {
                settings.save();
                cx.notify();
            }
            added
        });
        if added {
            self.field.update(cx, |field, cx| field.set_value("", window, cx));
        }
    }

    fn turn(&mut self, name: &str, rule: FolderRule, on: bool, cx: &mut Context<Self>) {
        let settings = self.workspace.read(cx).settings().clone();
        settings.update(cx, |settings, cx| {
            if set_rule(settings, name, rule, on) {
                settings.save();
                cx.notify();
            }
        });
    }

    fn folder(&self, at: usize, folder: &ChatFolder, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let body = type_scale::size(TextRole::Body);
        let name = folder.name.clone();
        let delete = FormButton::raised(("folder-delete", at), DELETE).letter(lucide::TRASH_2).small();
        let delete = delete.on_click(cx.listener(move |view, _, _, cx| {
            view.workspace.update(cx, |page, cx| page.change_labels(unlabel(&name), cx));
        }));
        let title = div().flex().flex_1().min_w_0().items_center().gap(pt(4.0)).role_text(TextRole::Body);
        let title = title.child(icon(lucide::FOLDER, body));
        let title = title.child(div().min_w_0().truncate().child(folder.name.clone()));
        let rules: Vec<_> = FolderRule::ALL
            .into_iter()
            .map(|rule| {
                let (name, on) = (folder.name.clone(), rule.of(folder));
                let turn: ClickHandler = Rc::new(cx.listener(move |view, _, _, cx| view.turn(&name, rule, !on, cx)));
                check_box(
                    (ElementId::from(("folder-rule", at)), rule.label()),
                    rule.label(),
                    on,
                    None,
                    turn,
                    window,
                    cx,
                )
            })
            .collect();
        let page = self.workspace.read(cx);
        let picked = page.label_ids(LabelTarget::Folder, &folder.name).to_vec();
        let labels: Vec<_> = page
            .label_catalog()
            .to_vec()
            .into_iter()
            .map(|label| {
                let on = picked.contains(&label.id);
                let change = LabelChange::Link {
                    target: LabelTarget::Folder,
                    id: folder.name.clone(),
                    label: label.id,
                    on: !on,
                };
                let flip: ClickHandler = Rc::new(cx.listener(move |view, _, _, cx| {
                    view.workspace.update(cx, |page, cx| page.change_labels(change.clone(), cx));
                }));
                let id = (ElementId::from(("folder-label", at)), label.id.to_string());
                check_box(id, label.name, on, Some(solid(label.color)), flip, window, cx).max_w_full()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_start()
            .gap(pt(GAP))
            .mx(pt(2.0))
            .my(pt(4.0))
            .px(pt(10.0))
            .py(pt(8.0))
            .bg(pal.bg_input)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(8.0))
            .child(div().flex().w_full().items_center().gap(pt(8.0)).child(title).child(delete))
            .child(div().flex().flex_wrap().pt(pt(4.0)).gap_x(pt(8.0)).gap_y(pt(GAP)).children(rules))
            .child(LABELS)
            .children(labels)
            .child(div().role_text(TextRole::Caption).text_color(pal.text_muted).child(by_hand(folder)))
    }
}

impl Render for FolderManager {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let view = view_size(window);
        let size = ((view.0 - 24.0).clamp(260.0, 440.0), (view.1 - 32.0).clamp(240.0, 480.0));
        let folders = self.workspace.read(cx).settings().read(cx).chat_folders.clone();
        let usable = new_name(&folders, &self.field.read(cx).value()).is_some();
        let new = FormButton::raised("folder-add", ADD).enabled(usable);
        let new = new.on_click(cx.listener(|view, _, window, cx| view.add(window, cx)));
        let field = div().w(pt(220.0)).min_w_0().child(TextField::new(&self.field, NEW_NAME).height(27.0).tight());
        let rows: Vec<_> = folders.iter().enumerate().map(|(at, folder)| self.folder(at, folder, window, cx)).collect();
        let list = if rows.is_empty() {
            let none = div().role_text(TextRole::Label).text_color(pal.text_muted).child(NONE_YET);
            div().flex().justify_center().pt(pt(20.0)).child(none)
        } else {
            let overflows = self.scroll.max_offset().y > gpui::px(0.0);
            let list = div().id("folder-list").min_h_0().overflow_y_scroll().track_scroll(&self.scroll);
            let list = list.when(overflows, |el| el.pr(pt(BAR_ROOM)));
            let list = list.child(div().flex().flex_col().gap(pt(GAP)).children(rows));
            let bar = overflows.then(|| scrolling::bar(&self.scroll, window, cx));
            div().relative().flex().flex_col().min_h_0().child(list).children(bar)
        };
        let content = div()
            .flex()
            .flex_col()
            .max_h(pt(size.1 - FRAME))
            .gap(pt(GAP))
            .role_text(TextRole::Body)
            .child(div().role_text(TextRole::Label).text_color(pal.text_secondary).child(ABOUT))
            .child(div().flex().flex_none().items_center().pt(pt(GAP)).gap(pt(8.0)).child(field).child(new))
            .child(div().flex_none().h(pt(1.0)).mt(pt(6.5)).mb(pt(2.5)).bg(pal.border))
            .child(list);
        let close = cx.listener(|_, _, _, cx| cx.emit(FolderManagerClosed));
        FloatingWindow::new("folder-window", TITLE, content, close).in_corner(size.0).track_focus(&self.focus)
    }
}
