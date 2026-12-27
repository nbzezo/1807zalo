//! Ctrl+K: type a conversation's name to open it.

use std::time::Instant;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AppContext, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState, MoveDown, MoveUp};

use super::workspace::Workspace;
use crate::app_core::model::inbox::is_hidden;
use crate::chat_motion::{ease_out_quart, progress, SWITCHER_FROM, SWITCHER_SECS};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::motion::motion;
use crate::gpui_ui::text::{written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, view_size, window_shadow};
use crate::text_norm::truncate_chars;
use crate::ui_core::navigation::{quick_switch_matches, QUICK_SWITCH_HINT, QUICK_SWITCH_LIMIT, QUICK_SWITCH_TITLE};
use crate::ui_core::type_scale::TextRole;

const TOP: f32 = 72.0;
const GAP: f32 = 6.0;

/// Id of the conversation to open.
pub struct Picked(pub String);

struct Hit {
    id: String,
    name: String,
    is_group: bool,
}

pub struct QuickSwitch {
    workspace: Entity<Workspace>,
    field: Entity<InputState>,
    typed: String,
    hits: Vec<Hit>,
    selected: usize,
    opened: Instant,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<Picked> for QuickSwitch {}

impl QuickSwitch {
    /// Takes the focus.
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(QUICK_SWITCH_HINT));
        field.update(cx, |field, cx| field.focus(window, cx));
        let typed = cx.observe(&field, |view, field, cx| {
            let typed = field.read(cx).value();
            if typed.as_ref() != view.typed {
                view.typed = typed.to_string();
                view.selected = 0;
                view.search(cx);
            }
        });
        let entered = cx.subscribe_in(&field, window, |view, field, event, window, cx| match event {
            InputEvent::PressEnter { .. } => view.pick(view.selected, cx),
            // The keys are for the switcher while it is open.
            InputEvent::Blur => field.update(cx, |field, cx| field.focus(window, cx)),
            _ => {}
        });
        let changed = cx.observe(&workspace, |view, _, cx| view.search(cx));
        Self {
            workspace,
            field,
            typed: String::new(),
            hits: Vec::new(),
            selected: 0,
            opened: cx.background_executor().now(),
            _subscriptions: [typed, entered, changed],
        }
    }

    /// Names of the conversations found, best first.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.hits.iter().map(|hit| hit.name.as_str())
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let workspace = self.workspace.read(cx);
        let settings = workspace.settings.read(cx);
        let threads = workspace.data.threads.iter();
        let shown: Vec<_> = threads.filter(|t| !is_hidden(settings, &t.id, t.presentation.hidden)).collect();
        let names: Vec<&str> = shown.iter().map(|thread| thread.name.as_str()).collect();
        let found = quick_switch_matches(&self.typed, &names, QUICK_SWITCH_LIMIT);
        let found = found.into_iter().filter_map(|place| shown.get(place));
        self.hits = found.map(|t| Hit { id: t.id.clone(), name: t.name.clone(), is_group: t.is_group }).collect();
        self.selected = self.selected.min(self.hits.len().saturating_sub(1));
        cx.notify();
    }

    fn pick(&self, place: usize, cx: &mut Context<Self>) {
        if let Some(hit) = self.hits.get(place) {
            cx.emit(Picked(hit.id.clone()));
        }
    }

    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let last = self.hits.len().saturating_sub(1);
        self.selected = if down { (self.selected + 1).min(last) } else { self.selected.saturating_sub(1) };
        cx.notify();
    }
}

impl Render for QuickSwitch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let age = cx.background_executor().now().saturating_duration_since(self.opened).as_secs_f64();
        let part = progress(0.0, age, motion(cx).secs(SWITCHER_SECS));
        if part < 1.0 {
            window.request_animation_frame();
        }
        let shown = ease_out_quart(part);
        let grown = SWITCHER_FROM + (1.0 - SWITCHER_FROM) * shown;
        let width = (view_size(window).0 - 32.0).clamp(200.0, 420.0);
        let title = div().role_text(TextRole::Title).child(QUICK_SWITCH_TITLE);
        let field = TextField::new(&self.field, QUICK_SWITCH_TITLE).height(27.0).tight();
        let nothing = self.hits.is_empty() && !self.typed.trim().is_empty();
        let nothing = nothing.then(|| {
            let text = div().role_text(TextRole::Label).text_color(pal.text_muted);
            text.child("Không tìm thấy hội thoại phù hợp")
        });
        let mut rows = Vec::new();
        for (place, hit) in self.hits.iter().enumerate() {
            let open = Workspace::click(cx.listener(move |view, _, _, cx| view.pick(place, cx)));
            let selected = place == self.selected;
            let ink = if selected { pal.on_hovered_row() } else { pal };
            let kind = div().role_text(TextRole::Caption).text_color(ink.text_muted).child("Nhóm");
            let row = Press::new(("quick-hit", place), hit.name.clone())
                .on_click(Some(open))
                .render(window, cx)
                .w_full()
                .h(pt(30.0))
                .px(pt(10.0))
                .role_text(TextRole::Body)
                .text_color(ink.text_primary)
                .when(selected, |el| el.aria_selected(true).bg(pal.bg_hover))
                .hover(|style| style.bg(pal.bg_hover))
                .child(div().flex_1().min_w_0().truncate().child(written(truncate_chars(&hit.name, 40).into_owned())))
                .when(hit.is_group, |el| el.child(kind));
            rows.push(row);
        }
        let keys = div().role_text(TextRole::Caption).text_color(pal.text_muted);
        let card = div()
            .id("quick-switch")
            .role(gpui::accesskit::Role::Dialog)
            .aria_label(QUICK_SWITCH_TITLE)
            .capture_action(cx.listener(|view, _: &MoveUp, _, cx| view.step(false, cx)))
            .capture_action(cx.listener(|view, _: &MoveDown, _, cx| view.step(true, cx)))
            .flex()
            .flex_col()
            .flex_none()
            .w(pt(width * grown))
            .when(shown < 1.0, |el| el.opacity(shown))
            .px(pt(12.0))
            .py(pt(11.0))
            .gap(pt(GAP))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .shadow(window_shadow(&pal, window))
            .text_color(pal.text_primary)
            .occlude()
            .child(title)
            .child(div().py(pt(GAP)).child(field))
            .children(nothing)
            .children(rows)
            .child(keys.pt(pt(4.0)).child("↑/↓ để chọn · Enter để mở · Esc để đóng"));
        div().absolute().inset_0().flex().justify_center().items_start().pt(pt(TOP * grown)).child(card)
    }
}
