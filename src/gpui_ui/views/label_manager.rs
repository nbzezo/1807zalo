//! Window that manages the labels shared by conversations, notes and tasks, and the changes of
//! labels made anywhere on the main screen.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, Context, Div, Empty, Entity, EventEmitter, FocusHandle, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Subscription,
    Window,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::FocusTrapElement;

use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_reset::BEING_WIPED;
use crate::app_core::model::folders;
use crate::app_core::model::labels::{
    keep_known, load_failed, moved, picked_for_thread, save_failed, LabelAsk, LabelChange, LabelManager, LabelRow,
    StoredLabels, ABOUT, ADD, NAME, NONE_YET, TITLE,
};
use crate::gpui_ui::components::button::{Button, IconButton, TextButton};
use crate::gpui_ui::components::color_button::ColorButton;
use crate::gpui_ui::components::dialog::{Dialog, DialogChoice};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::tooltip;
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, solid, transparent, view_size};
use crate::labels::{Label, LabelTarget, DEFAULT_LABELS};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

const ROW: f32 = 30.0;
const GAP: f32 = 6.0;
const SWATCH: f32 = 22.0;

/// The manager of labels, which keeps what is typed while its window is closed.
#[derive(Default)]
pub(super) struct LabelWork {
    form: LabelManager,
    /// A change of the manager is on its way to the store. The next one waits for its result.
    saving: bool,
}

impl Workspace {
    pub fn label_manager(&self) -> &LabelManager {
        &self.label_work.form
    }

    /// Every label of the account, in order.
    pub fn label_catalog(&self) -> &[Label] {
        self.labels.as_ref().map_or(&[], |labels| labels.catalog.as_slice())
    }

    /// Ids of the labels of a conversation or a folder of the list.
    pub fn label_ids(&self, target: LabelTarget, id: &str) -> &[i64] {
        let links = self.labels.as_ref().and_then(|labels| match target {
            LabelTarget::Thread => labels.threads.get(id),
            LabelTarget::Folder => labels.folders.get(id),
            LabelTarget::Note | LabelTarget::Task => None,
        });
        links.map_or(&[], Vec::as_slice)
    }

    /// The window that manages labels opens, with the row of a new one if `create`.
    pub fn start_managing_labels(&mut self, create: bool, cx: &mut Context<Self>) {
        match &self.labels {
            Some(labels) => {
                if create {
                    self.label_work.form.add(labels.catalog.len());
                }
                self.ask_labels(LabelAsk::Read, cx);
            }
            None => self.load_labels(cx),
        }
    }

    fn load_labels(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx).clone();
        self.ask_labels(LabelAsk::Load(Box::new(settings)), cx);
    }

    /// Have `change` stored. What is on screen follows once it is.
    pub(super) fn change_labels(&mut self, change: LabelChange, cx: &mut Context<Self>) {
        if self.switching {
            return cx.emit(WorkspaceEvent::Told("Đang chuyển tài khoản…".to_owned()));
        }
        if self.wiping {
            return cx.emit(WorkspaceEvent::Told(BEING_WIPED.to_owned()));
        }
        if self.labels.is_none() {
            if matches!(change, LabelChange::Unlink { target: LabelTarget::Folder, .. }) {
                cx.emit(WorkspaceEvent::Failed(folders::NOT_DELETED.to_owned()));
            }
            return;
        }
        if change.is_managing() && std::mem::replace(&mut self.label_work.saving, true) {
            return;
        }
        self.ask_labels(LabelAsk::Change(change), cx);
    }

    fn ask_labels(&mut self, ask: LabelAsk, cx: &mut Context<Self>) {
        if self.wiping {
            return;
        }
        let (origin, asked) = (self.stamp(), ask.clone());
        let (done, answer) = tokio::sync::oneshot::channel();
        ask.submit(origin.uin.clone(), move |result| drop(done.send(result)));
        cx.spawn(async move |view, cx| {
            let Ok(answer) = answer.await else { return };
            let _ = view.update(cx, |view, cx| {
                if matches!(&asked, LabelAsk::Change(change) if change.is_managing()) {
                    view.label_work.saving = false;
                }
                if view.is_current(&origin) || view.is_shown(&origin) {
                    view.labels_came(asked, answer, cx);
                }
            });
        })
        .detach();
    }

    fn labels_came(&mut self, asked: LabelAsk, answer: Result<StoredLabels, String>, cx: &mut Context<Self>) {
        let form = &mut self.label_work.form;
        match answer {
            Ok(StoredLabels { set, usage }) => {
                form.usage = usage;
                keep_known(&mut self.picked_labels, &set.catalog);
                self.labels = Some(set);
                match asked {
                    LabelAsk::Load(_) => form.error.clear(),
                    LabelAsk::Read => {}
                    LabelAsk::Change(change) => {
                        form.saved(&change);
                        if let LabelChange::Unlink { target: LabelTarget::Folder, id } = change {
                            self.settings.update(cx, |settings, cx| {
                                if folders::remove(settings, &id) {
                                    settings.save();
                                    cx.notify();
                                }
                            });
                        }
                    }
                }
                self.task_labels_changed(cx);
                self.refresh(cx);
            }
            Err(error) => {
                form.error = match asked {
                    LabelAsk::Load(_) => load_failed(&error),
                    LabelAsk::Read => return,
                    LabelAsk::Change(_) => save_failed(&error),
                };
                cx.emit(WorkspaceEvent::Failed(form.error.clone()));
                cx.notify();
            }
        }
    }

    /// Put a label on a conversation or take it off; `None` takes off all of them.
    pub(super) fn set_label(&mut self, thread_id: &str, picked: Option<i64>, cx: &mut Context<Self>) {
        let change = picked_for_thread(thread_id, self.label_ids(LabelTarget::Thread, thread_id), picked);
        self.change_labels(change, cx);
    }
}

pub struct LabelWindowClosed;

/// The label a dragged row stands for.
struct Carried(i64);

impl Render for Carried {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

pub struct LabelWindow {
    workspace: Entity<Workspace>,
    /// The name being typed.
    field: Entity<InputState>,
    /// The row being typed in and whether a deletion is asked about, when last drawn.
    shown: (Option<LabelRow>, bool),
    scroll: ScrollHandle,
    focus: FocusHandle,
    question: FocusHandle,
    before: Option<FocusHandle>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<LabelWindowClosed> for LabelWindow {}

impl LabelWindow {
    /// Takes the focus.
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let before = window.focused(cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(NAME));
        let typed = cx.subscribe(&field, |view, field, event, cx| match event {
            InputEvent::Change => {
                let name = field.read(cx).value().to_string();
                view.form(cx, |form| form.name = name);
            }
            InputEvent::PressEnter { .. } => view.save(cx),
            InputEvent::Focus | InputEvent::Blur => {}
        });
        let followed = cx.observe_in(&workspace, window, |view, _, window, cx| view.follow(window, cx));
        let mut view = Self {
            workspace,
            field,
            shown: (None, false),
            scroll: ScrollHandle::new(),
            focus,
            question: cx.focus_handle(),
            before,
            _subscriptions: [typed, followed],
        };
        view.follow(window, cx);
        view
    }

    /// Keep the label asked about. Returns what had the focus before the window.
    pub fn finish(&mut self, cx: &mut Context<Self>) -> Option<FocusHandle> {
        self.form(cx, |form| form.keep());
        self.before.take()
    }

    fn form<R>(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut LabelManager) -> R) -> R {
        self.workspace.update(cx, |page, cx| {
            cx.notify();
            change(&mut page.label_work.form)
        })
    }

    /// Give the keys to what opened, or back when it closed.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = self.workspace.read(cx).label_manager();
        let (row, asks, name) = (form.row(), form.deleting().is_some(), form.name.clone());
        let (row_before, asked) = std::mem::replace(&mut self.shown, (row, asks));
        if row != row_before && row.is_some() {
            self.field.update(cx, |field, cx| {
                field.set_value(name, window, cx);
                field.focus(window, cx);
            });
            if row == Some(LabelRow::New) {
                self.scroll.scroll_to_bottom();
            }
        } else if asks != asked || row != row_before {
            let next = if asks { &self.question } else { &self.focus };
            next.focus(window, cx);
        }
        cx.notify();
    }

    fn change(&self, change: Option<LabelChange>, cx: &mut Context<Self>) {
        if let Some(change) = change {
            self.workspace.update(cx, |page, cx| page.change_labels(change, cx));
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let typed = self.workspace.read(cx).label_manager().typed();
        self.change(typed, cx);
    }

    fn put_at(&mut self, id: i64, to: usize, cx: &mut Context<Self>) {
        let change = moved(self.workspace.read(cx).label_catalog(), id, to);
        self.change(change, cx);
    }

    fn row(&self, index: usize, count: usize, label: &Label, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let (id, key) = (label.id, label.id as u64);
        let carried = self.workspace.read(cx).label_manager().count(id);
        let button = |name: &'static str, glyph, about: String| IconButton::new((name, key), glyph, about);
        let up = (index > 0).then(|| {
            let up = button("label-up", lucide::CHEVRON_UP, format!("Lên: {}", label.name));
            up.on_click(cx.listener(move |view, _, _, cx| view.put_at(id, index - 1, cx)))
        });
        let down = (index + 1 < count).then(|| {
            let down = button("label-down", lucide::CHEVRON_DOWN, format!("Xuống: {}", label.name));
            down.on_click(cx.listener(move |view, _, _, cx| view.put_at(id, index + 1, cx)))
        });
        let (edited, named) = (label.clone(), label.clone());
        let edit = button("label-edit", lucide::PENCIL, format!("Sửa phân loại {}", label.name));
        let edit = edit.on_click(cx.listener(move |view, _, _, cx| view.form(cx, |form| form.edit(&edited))));
        let delete = button("label-delete", lucide::TRASH_2, format!("Xóa phân loại {}", label.name));
        let delete = delete.on_click(cx.listener(move |view, _, _, cx| view.form(cx, |form| form.ask_to_delete(id))));
        let grip = div()
            .id(("label-grip", key))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(pt(14.0))
            .h(pt(ROW))
            .cursor_grab()
            .text_color(pal.text_muted)
            .child(icon(lucide::GRIP_VERTICAL, 13.0))
            .on_drag(Carried(id), move |carried, _, _, cx| cx.new(|_| Carried(carried.0)));
        let grip = tooltip::attach(grip, ("label-grip-hint", key).into(), "Kéo để sắp xếp".into(), window, cx);
        let name = div()
            .id(("label-name", key))
            .min_w_0()
            .truncate()
            .role_text(TextRole::Body)
            .text_color(pal.text_primary)
            .child(label.name.clone())
            .on_click(cx.listener(move |view, event: &gpui::ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    view.form(cx, |form| form.edit(&named));
                }
            }));
        let dropped = cx.listener(move |view, carried: &Carried, _, cx| view.put_at(carried.0, index, cx));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(GAP))
            .h(pt(ROW))
            .rounded(pt(6.0))
            .drag_over::<Carried>(move |style, _, _, _| style.bg(pal.bg_hover))
            .on_drop(dropped)
            .child(grip)
            .child(div().flex_none().mx(pt(1.0)).size(pt(10.0)).rounded(pt(5.0)).bg(solid(label.color)))
            .child(div().flex().flex_1().min_w_0().child(name))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .child(
                        div()
                            .pr(pt(GAP))
                            .role_text(TextRole::Caption)
                            .text_color(pal.text_muted)
                            .child(format!("{carried} mục")),
                    )
                    .children(up)
                    .children(down)
                    .child(edit)
                    .child(delete),
            )
    }

    /// The row a label is typed in: its name, its color, and whether to keep them.
    fn edit_row(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let form = self.workspace.read(cx).label_manager();
        let (color, ready, save) = (form.color, form.is_ready(), form.save_text());
        let swatches: Vec<_> = DEFAULT_LABELS
            .into_iter()
            .enumerate()
            .map(|(at, (name, swatch))| {
                let on = swatch == color;
                let pick = cx.listener(move |view, _, _, cx| view.form(cx, |form| form.color = swatch));
                let circle = div().size(pt(16.0)).rounded(pt(8.0)).bg(solid(swatch));
                Press::new(("label-color", at), format!("Màu như {name}"))
                    .toggle(Role::RadioButton, on)
                    .radius(SWATCH * 0.5)
                    .on_click(Some(Rc::new(pick)))
                    .render(window, cx)
                    .size(pt(SWATCH))
                    .justify_center()
                    .border(pt(2.0))
                    .border_color(if on { pal.primary } else { transparent() })
                    .child(circle)
            })
            .collect();
        let view = cx.entity();
        let other = ColorButton::new("label-other-color", "Màu khác", solid(color), move |color, _, cx: &mut App| {
            view.update(cx, |view, cx| view.form(cx, |form| form.color = color));
        });
        let colors = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(pt(4.0))
            .child(div().role_text(TextRole::Label).text_color(pal.text_muted).child("Màu"))
            .children(swatches)
            .child(other.small());
        let cancel = Button::secondary("label-cancel", "Hủy");
        let cancel = cancel.on_click(cx.listener(|view, _, _, cx| view.form(cx, LabelManager::cancel)));
        let save = Button::primary("label-save", save).enabled(ready);
        let save = save.on_click(cx.listener(|view, _, _, cx| view.save(cx)));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(pt(GAP))
            .p(pt(8.0))
            .rounded(pt(10.0))
            .bg(pal.bg_input_track)
            .child(TextField::new(&self.field, NAME).height(27.0).tight())
            .child(colors)
            .child(div().flex().justify_end().gap(pt(8.0)).child(cancel).child(save))
    }

    fn list(&self, catalog: &[Label], height: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let row = self.workspace.read(cx).label_manager().row();
        let adding = row == Some(LabelRow::New);
        let none = (catalog.is_empty() && !adding)
            .then(|| div().role_text(TextRole::Label).text_color(pal.text_muted).child(NONE_YET));
        let mut rows: Vec<AnyElement> = Vec::new();
        for (index, label) in catalog.iter().enumerate() {
            rows.push(if row == Some(LabelRow::Of(label.id)) {
                self.edit_row(window, cx).into_any_element()
            } else {
                self.row(index, catalog.len(), label, window, cx).into_any_element()
            });
        }
        if adding {
            rows.push(self.edit_row(window, cx).into_any_element());
        }
        let overflows = self.scroll.max_offset().y > gpui::px(0.0);
        let list = div()
            .id("labels")
            .flex()
            .flex_col()
            .gap(pt(GAP))
            .max_h(pt(height))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .when(overflows, |el| el.pr(pt(BAR_ROOM)))
            .children(none)
            .children(rows);
        div().relative().child(list).children(overflows.then(|| scrolling::bar(&self.scroll, window, cx)))
    }
}

impl Render for LabelWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let view = view_size(window);
        let page = self.workspace.read(cx);
        let catalog = page.labels.as_ref().map(|labels| labels.catalog.clone());
        let form = page.label_manager();
        let (error, can_add) = (form.error.clone(), form.row().is_none());
        let question = form.question(page.label_catalog()).zip(form.deleting());
        let error =
            (!error.is_empty()).then(|| div().role_text(TextRole::Label).text_color(pal.danger_text).child(error));
        let close = IconButton::new("labels-close", lucide::X, "Đóng (Esc)");
        let close = close.on_click(cx.listener(|_, _, _, cx| cx.emit(LabelWindowClosed)));
        let title = div().flex_1().min_w_0().truncate().role_text(TextRole::Title).strong().child(TITLE);
        let card = div()
            .flex()
            .flex_col()
            .w(pt((view.0 - 32.0).clamp(120.0, 480.0)))
            .p(pt(16.0))
            .gap(pt(GAP))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .shadow(popup_shadow(&pal, window))
            .text_color(pal.text_primary)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().flex().flex_none().gap(pt(8.0)).child(title).child(close));
        let card = match catalog {
            None => {
                let again = Button::secondary("labels-retry", "Thử lại");
                let again = again
                    .on_click(cx.listener(|view, _, _, cx| view.workspace.update(cx, |page, cx| page.load_labels(cx))));
                card.children(error).child(div().flex().child(again))
            }
            Some(catalog) => {
                let about = div().role_text(TextRole::Label).text_color(pal.text_secondary).child(ABOUT);
                let count = catalog.len();
                let add = TextButton::new("label-add", Some(lucide::PLUS), ADD).enabled(can_add);
                let add = add.on_click(cx.listener(move |view, _, _, cx| view.form(cx, |form| form.add(count))));
                let done = Button::primary("labels-done", "Xong");
                let done = done.on_click(cx.listener(|_, _, _, cx| cx.emit(LabelWindowClosed)));
                let line = div().flex_none().h(pt(1.0)).my(pt(2.5)).bg(pal.border);
                card.child(about)
                    .child(self.list(&catalog, (view.1 - 260.0).max(80.0), window, cx))
                    .children(error)
                    .child(line)
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_between()
                            .child(div().pb(pt(6.0)).child(add))
                            .child(done),
                    )
            }
        };
        let question = question.map(|((title, about), id)| {
            let view = cx.entity();
            let answer = move |choice, _: &mut Window, cx: &mut App| {
                view.update(cx, |view, cx| match choice {
                    DialogChoice::Confirm => view.change(Some(LabelChange::Delete(id)), cx),
                    DialogChoice::Cancel | DialogChoice::Alternate => {
                        view.form(cx, |form| form.keep());
                    }
                });
            };
            Dialog::new(&self.question, title, about, "Xóa phân loại", "Hủy", answer).danger()
        });
        let window_back = div()
            .id("label-window")
            .role(Role::Dialog)
            .aria_label(TITLE)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(pal.scrim)
            .occlude()
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(LabelWindowClosed)))
            .child(card)
            .focus_trap("label-window-focus", &self.focus);
        div().absolute().inset_0().child(window_back).children(question)
    }
}
