//! Row of tabs that fold their labels into tooltips as space runs out.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::press::Press;
use crate::gpui_ui::text::{icon, line_width, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, white};
use crate::ui_core::tab_bar::{tab_label_mode, TabLabelMode, TAB_GAP, TAB_HEIGHT, TAB_ICON_W, TAB_PAD_X, TAB_TEXT};

/// Space between the icon and the label, as wide as the two spaces egui draws there.
const LABEL_GAP: f32 = 7.0;

type PickHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct TabBar {
    id: ElementId,
    tabs: Vec<(&'static str, &'static str)>,
    active: usize,
    room: f32,
    on_pick: PickHandler,
}

impl TabBar {
    /// `tabs` are icons and labels, and `room` is the width the bar may take.
    pub fn new(
        id: impl Into<ElementId>,
        tabs: impl IntoIterator<Item = (&'static str, &'static str)>,
        active: usize,
        room: f32,
        on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), tabs: tabs.into_iter().collect(), active, room, on_pick: Rc::new(on_pick) }
    }
}

impl RenderOnce for TabBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let weight = window.text_style().font_weight;
        let widths: Vec<f32> = self
            .tabs
            .iter()
            .map(|(_, label)| line_width(label, TAB_TEXT, weight, window) + TAB_TEXT + LABEL_GAP + 2.0 * TAB_PAD_X)
            .collect();
        let mode = tab_label_mode(self.room, &widths, self.active);
        let mut bar = div().flex().gap(pt(TAB_GAP));
        for (index, ((glyph, label), width)) in self.tabs.into_iter().zip(widths).enumerate() {
            let active = index == self.active;
            let labeled = mode == TabLabelMode::Full || (mode == TabLabelMode::ActiveOnly && active);
            let on_pick = self.on_pick.clone();
            let tab = Press::new((self.id.clone(), index.to_string()), label)
                .toggle(Role::Button, active)
                .tooltip((!labeled).then(|| SharedString::from(label)))
                .radius(8.0)
                .on_click(Some(Rc::new(move |_, window, cx| on_pick(index, window, cx))))
                .render(window, cx)
                .justify_center()
                .gap(pt(LABEL_GAP))
                .w(pt(if labeled { width } else { TAB_ICON_W }))
                .h(pt(TAB_HEIGHT))
                .whitespace_nowrap()
                .sized_text(TAB_TEXT)
                .map(|el| {
                    if active {
                        el.bg(pal.primary).text_color(white())
                    } else {
                        let el = el.bg(pal.bg_elevated).text_color(pal.text_secondary);
                        el.border(pt(1.0)).border_color(pal.border).hover(|style| style.bg(pal.bg_hover))
                    }
                })
                .child(icon(glyph, TAB_TEXT));
            bar = bar.child(tab.when(labeled, |el| el.child(label)));
        }
        bar
    }
}
