//! Asks for the name of a folder of "Kho", or whether one is deleted.

use gpui::accesskit::Role;
use gpui::{
    div, AppContext, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::FocusTrapElement;

use super::cloud_library::folder_name;
use super::workspace::Workspace;
use crate::gpui_ui::components::button::Button;
use crate::gpui_ui::components::dialog::{Dialog, DialogChoice};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, popup_shadow, pt, view_size};
use crate::ui_core::type_scale::TextRole;

const NAME: &str = "Tên thư mục";

pub struct FolderDialogClosed;

pub struct FolderDialog {
    /// The main screen, which knows what is asked.
    workspace: Entity<Workspace>,
    field: Entity<InputState>,
    /// The name is on its way to the store.
    saving: bool,
    focus: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<FolderDialogClosed> for FolderDialog {}

impl FolderDialog {
    /// Takes the focus.
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = workspace.read(cx).library().name_dialog.as_ref().map(|dialog| dialog.text.clone());
        let focus = cx.focus_handle();
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(NAME));
        match name {
            Some(name) => field.update(cx, |field, cx| {
                field.set_value(name, window, cx);
                field.focus(window, cx);
            }),
            None => focus.focus(window, cx),
        }
        let typed = cx.subscribe_in(&field, window, |view, field, event, window, cx| match event {
            InputEvent::Change => {
                let text = field.read(cx).value();
                let cut = folder_name(&text).to_owned();
                if cut != text.as_ref() {
                    field.update(cx, |field, cx| field.set_value(cut.clone(), window, cx));
                }
                view.workspace.update(cx, |page, cx| page.type_folder_name(cut, cx));
            }
            InputEvent::PressEnter { .. } => view.save(cx),
            InputEvent::Focus | InputEvent::Blur => {}
        });
        let followed = cx.observe_in(&workspace, window, |view, page, window, cx| view.follow(&page, window, cx));
        Self { workspace, field, saving: false, focus, _subscriptions: [typed, followed] }
    }

    /// The store answered, or the question is no longer asked.
    fn follow(&mut self, page: &Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) {
        let library = page.read(cx).library();
        if !library.is_asking() {
            return cx.emit(FolderDialogClosed);
        }
        let saving = library.name_dialog.as_ref().is_some_and(|dialog| dialog.saving);
        if std::mem::replace(&mut self.saving, saving) && !saving {
            self.field.update(cx, |field, cx| field.focus(window, cx));
        }
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.workspace.update(cx, |page, cx| page.save_folder_name(cx));
    }

    pub fn field(&self) -> &Entity<InputState> {
        &self.field
    }
}

impl Render for FolderDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let library = self.workspace.read(cx).library();
        if let Some((title, about)) = library.delete_question() {
            let page = self.workspace.clone();
            let answer = move |choice, _: &mut Window, cx: &mut gpui::App| {
                page.update(cx, |page, cx| match choice {
                    DialogChoice::Confirm => page.delete_folder_confirmed(cx),
                    DialogChoice::Cancel | DialogChoice::Alternate => page.close_folder_dialog(cx),
                });
            };
            let ask = Dialog::new(&self.focus, title, about, "Xóa thư mục", "Hủy", answer).danger();
            return ask.into_any_element();
        }
        let Some(dialog) = &library.name_dialog else { return div().into_any_element() };
        let ((title, button), ready) = (dialog.texts(), dialog.is_ready());
        let error = (!dialog.error.is_empty()).then(|| dialog.error.clone());
        let save = Button::primary("folder-save", button).enabled(ready);
        let save = save.on_click(cx.listener(|view, _, _, cx| view.save(cx)));
        let cancel = Button::secondary("folder-cancel", "Hủy");
        let cancel = cancel.on_click(cx.listener(|_, _, _, cx| cx.emit(FolderDialogClosed)));
        let width = 320.0_f32.min(view_size(window).0 - 72.0) + 40.0;
        let card = div()
            .flex()
            .flex_col()
            .w(pt(width))
            .p(pt(19.0))
            .gap(pt(10.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .shadow(popup_shadow(&pal, window))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().role_text(TextRole::Title).strong().text_color(pal.text_primary).child(title))
            .child(TextField::new(&self.field, NAME).height(27.0).tight())
            .children(error.map(|why| div().role_text(TextRole::Label).text_color(pal.danger_text).child(why)))
            .child(div().flex().justify_end().gap(pt(8.0)).child(cancel).child(save));
        div()
            .id("folder-dialog")
            .role(Role::Dialog)
            .aria_label(title)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(pal.scrim)
            .occlude()
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(FolderDialogClosed)))
            .child(card)
            .focus_trap("folder-dialog-focus", &self.focus)
            .into_any_element()
    }
}
