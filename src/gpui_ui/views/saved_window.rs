//! Window with the saved messages of the account, their notes and deadlines.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, list, px, AnyElement, App, AppContext, Context, Entity, EventEmitter, FocusHandle, InteractiveElement,
    IntoElement, ListAlignment, ListSizingBehavior, ListState, ParentElement, Render, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::message_ops::MessageAsk;
use super::message_windows::WindowClosed;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::model::saved::{self, SavedBox};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, solid, view_size};
use crate::login::unix_now;
use crate::store::SavedItem;
use crate::ui_core::lucide;
use crate::ui_core::tokens::fixed;
use crate::ui_core::type_scale::{self, TextRole};

/// What the frame of the window takes of its width.
const SIDES: f32 = 12.0;

impl Workspace {
    /// The saved messages, as read last.
    pub fn saved(&self) -> &SavedBox {
        &self.saved
    }

    /// The saved messages to show now.
    pub fn shown_saved(&self, cx: &App) -> Vec<SavedItem> {
        self.may_show(&self.saved.items, cx)
    }

    fn may_show(&self, items: &[SavedItem], cx: &App) -> Vec<SavedItem> {
        saved::shown(items, self.settings.read(cx), &self.unlocked, &self.data.threads)
    }

    /// Show the saved messages, and tell which deadlines have passed.
    pub fn open_saved(&mut self, cx: &mut Context<Self>) {
        self.read_saved(cx);
        if !self.wiping {
            let now = unix_now();
            let read = move |store: &mut crate::store::MessageStore| Ok(store.due_saved_items(now));
            self.on_store("gpui::due_saved", read, cx, |view, due, cx| {
                for item in view.may_show(&due.unwrap_or_default(), cx) {
                    cx.emit(WorkspaceEvent::Told(saved::due_told(&item)));
                }
            });
        }
        cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Saved));
    }

    pub(super) fn read_saved(&self, cx: &Context<Self>) {
        if self.wiping {
            return;
        }
        self.on_store(
            "gpui::saved",
            |store| Ok(store.list_saved_items()),
            cx,
            |view, items, cx| {
                view.saved.items = items.unwrap_or_default();
                cx.notify();
            },
        );
    }

    fn save_note(&mut self, item: &SavedItem, cx: &mut Context<Self>) -> bool {
        if self.wiping {
            return false;
        }
        match self.saved.typed(item, unix_now()) {
            Ok(note) => {
                self.saved.noted(&note);
                cx.notify();
                saved::store_note(&self.account.uin, note);
                self.read_saved(cx);
                cx.emit(WorkspaceEvent::Told(saved::NOTED.to_owned()));
                true
            }
            Err(why) => {
                cx.emit(WorkspaceEvent::Warned(format!("⚠️ {why}")));
                false
            }
        }
    }

    fn drop_due(&mut self, item: &SavedItem, cx: &mut Context<Self>) {
        if self.wiping {
            return;
        }
        saved::store_note(&self.account.uin, self.saved.without_due(item));
        cx.notify();
        self.read_saved(cx);
        cx.emit(WorkspaceEvent::Told(saved::DUE_DROPPED.to_owned()));
    }

    /// Go to a saved message. Returns whether its conversation is open now.
    pub fn open_saved_message(&mut self, item: &SavedItem, cx: &mut Context<Self>) -> bool {
        if !self.data.threads.iter().any(|thread| thread.id == item.thread_id) {
            cx.emit(WorkspaceEvent::Told(saved::THREAD_GONE.to_owned()));
            return false;
        }
        self.open_at_message(&item.thread_id, &item.msg_id, cx)
    }
}

/// Fields of one saved message.
struct Fields {
    note: Entity<InputState>,
    due: Entity<InputState>,
    _typed: [Subscription; 2],
}

pub struct SavedWindow {
    workspace: Entity<Workspace>,
    items: Vec<SavedItem>,
    list: ListState,
    /// One for each message, so that a field that is scrolled away keeps the caret.
    rows: Vec<FocusHandle>,
    /// Whether the scroll bar stands beside the messages. The list cannot be asked while it draws them.
    beside_bar: bool,
    fields: HashMap<String, Fields>,
    focus: FocusHandle,
    _followed: Subscription,
}

impl EventEmitter<WindowClosed> for SavedWindow {}

impl SavedWindow {
    /// Takes the focus.
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let followed = cx.observe(&workspace, |view, _, cx| view.follow(cx));
        let list = ListState::new(0, ListAlignment::Top, px(200.0));
        let mut view = Self {
            workspace,
            items: Vec::new(),
            list,
            rows: Vec::new(),
            beside_bar: false,
            fields: HashMap::new(),
            focus,
            _followed: followed,
        };
        view.follow(cx);
        view
    }

    pub fn items(&self) -> &[SavedItem] {
        &self.items
    }

    /// Take the messages the main screen holds now.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let items = self.workspace.read(cx).shown_saved(cx);
        if items == self.items {
            return;
        }
        let same = items.len() == self.items.len()
            && items.iter().zip(&self.items).all(|(new, known)| new.msg_id == known.msg_id);
        self.items = items;
        if same {
            self.list.remeasure();
        } else {
            self.fields.retain(|id, _| self.items.iter().any(|item| item.msg_id == *id));
            let old = 0..self.list.item_count();
            self.rows = self.items.iter().map(|_| cx.focus_handle()).collect();
            self.list.splice_focusable(old, self.rows.iter().cloned().map(Some));
        }
        cx.notify();
    }

    /// Fields of the note and of the deadline of a message.
    pub fn fields(
        &mut self,
        item: &SavedItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Entity<InputState>) {
        if let Some(fields) = self.fields.get(&item.msg_id) {
            return (fields.note.clone(), fields.due.clone());
        }
        let texts = self.workspace.read(cx).saved();
        let texts = [(saved::NOTE_HINT, texts.note_text(item)), (saved::DUE_HINT, texts.due_text(item))];
        let [note, due] =
            texts.map(|(hint, text)| cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(text)));
        let follow = |field: &Entity<InputState>, is_due: bool, cx: &mut Context<Self>| {
            let id = item.msg_id.clone();
            cx.subscribe(field, move |view, field, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = field.read(cx).value().to_string();
                    view.workspace.update(cx, |page, _| {
                        if is_due {
                            page.saved.type_due(&id, text);
                        } else {
                            page.saved.type_note(&id, text);
                        }
                    });
                }
            })
        };
        let typed = [follow(&note, false, cx), follow(&due, true, cx)];
        self.fields.insert(item.msg_id.clone(), Fields { note: note.clone(), due: due.clone(), _typed: typed });
        (note, due)
    }

    pub fn save(&mut self, item: &SavedItem, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.update(cx, |page, cx| page.save_note(item, cx)) {
            self.focus.focus(window, cx);
            self.fields.remove(&item.msg_id);
            cx.notify();
        }
    }

    fn row(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.items.get(at).cloned() else { return div().into_any_element() };
        let pal = palette(cx);
        let shown = saved::card(&item, unix_now());
        let label = type_scale::size(TextRole::Label);
        let small = |id: &'static str, text| FormButton::raised((id, at), text).small();
        let (unsaved, wanted, noted, freed) = (item.clone(), item.clone(), item.clone(), item.clone());
        let unsave = small("saved-drop", saved::UNSAVE).on_click(cx.listener(move |view, _, _, cx| {
            view.workspace.update(cx, |page, cx| page.unsave(&unsaved, cx));
        }));
        let jump = shown.can_jump.then(|| {
            small("saved-jump", saved::JUMP).on_click(cx.listener(move |view, _, _, cx| {
                if view.workspace.update(cx, |page, cx| page.open_saved_message(&wanted, cx)) {
                    cx.emit(WindowClosed);
                }
            }))
        });
        let line = |glyph: &'static str, text: String| {
            let line = div().flex().items_start().gap(pt(4.0)).role_text(TextRole::Label);
            line.child(icon(glyph, label)).child(div().flex_1().min_w_0().child(written(text)))
        };
        let title = div().flex().flex_1().min_w_0().items_center().gap(pt(4.0)).role_text(TextRole::Label);
        let title = title.text_color(pal.text_primary).child(icon(lucide::STAR, label));
        let title = title.child(div().min_w_0().truncate().child(written(shown.title)));
        let (role, ink) =
            if shown.body_muted { (TextRole::Caption, pal.text_muted) } else { (TextRole::Label, pal.text_primary) };
        let sender = shown
            .sender
            .map(|sender| div().role_text(TextRole::Caption).text_color(pal.text_muted).child(written(sender)));
        let note = shown.note.map(|note| line(lucide::STICKY_NOTE, note).text_color(pal.text_secondary));
        let due = shown.due.map(|(due, late)| {
            let ink = if late { solid(fixed::OVERDUE) } else { pal.primary_hover };
            let told = div().flex().items_center().gap(pt(4.0)).min_w_0().role_text(TextRole::Label).text_color(ink);
            let told = told.child(icon(lucide::CLOCK, label)).child(div().min_w_0().child(written(due)));
            let free = small("saved-no-due", saved::DROP_DUE).on_click(cx.listener(move |view, _, _, cx| {
                view.workspace.update(cx, |page, cx| page.drop_due(&freed, cx));
            }));
            div().flex().items_center().gap(pt(8.0)).child(told).child(free)
        });
        let (note_field, due_field) = self.fields(&item, window, cx);
        let field = |state: &Entity<InputState>, name: &'static str, width: f32| {
            div().flex_initial().min_w_0().w(pt(width)).child(TextField::new(state, name).height(27.0).tight())
        };
        let save = small("saved-save", saved::SAVE)
            .on_click(cx.listener(move |view, _, window, cx| view.save(&noted, window, cx)));
        let fields = div()
            .flex()
            .items_center()
            .gap(pt(8.0))
            .child(field(&note_field, saved::NOTE_HINT, 200.0))
            .child(field(&due_field, saved::DUE_HINT, 150.0))
            .child(save);
        let head = div().flex().items_center().h(pt(21.0)).gap(pt(8.0)).child(title).children(jump).child(unsave);
        let card = div()
            .flex()
            .flex_col()
            .gap(pt(6.0))
            .px(pt(10.0))
            .py(pt(8.0))
            .bg(pal.bg_input)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(8.0))
            .child(head)
            .child(div().role_text(role).text_color(ink).child(written(shown.body)))
            .children(sender)
            .children(note)
            .children(due)
            .child(fields);
        let row = div().w_full().when_some(self.rows.get(at), |el, focus| el.track_focus(focus));
        let below = if at + 1 < self.items.len() { 10.0 } else { 4.0 };
        let beside = if self.beside_bar { BAR_ROOM + 2.0 } else { 2.0 };
        row.pl(pt(2.0)).pr(pt(beside)).pt(pt(4.0)).pb(pt(below)).child(card).into_any_element()
    }
}

impl Render for SavedWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        self.beside_bar = self.list.max_offset_for_scrollbar().y > px(0.0);
        let view = view_size(window);
        let size = ((view.0 - 24.0).clamp(260.0, 460.0), (view.1 - 32.0).clamp(240.0, 520.0));
        let about = div().flex_none().pb(pt(6.0)).role_text(TextRole::Label).text_color(pal.text_secondary);
        let content = div().flex().flex_col().flex_1().min_h_0().gap(pt(6.0)).child(about.child(saved::ABOUT));
        let content = if self.items.is_empty() {
            let none = div().pt(pt(30.0)).role_text(TextRole::Body).text_color(pal.text_muted).child(saved::NONE_YET);
            content.child(none.text_center())
        } else {
            let bar = self.beside_bar.then(|| scrolling::bar(&self.list, window, cx));
            let rows = list(self.list.clone(), cx.processor(Self::row));
            let rows = rows.with_sizing_behavior(ListSizingBehavior::Infer).flex_1().min_h_0();
            content.child(div().relative().flex().flex_col().flex_1().min_h_0().child(rows).children(bar))
        };
        let close = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        let card = FloatingWindow::new("saved-window", saved::TITLE, content, close);
        card.as_wide_as(size.0 - SIDES).movable(size.1).track_focus(&self.focus)
    }
}
