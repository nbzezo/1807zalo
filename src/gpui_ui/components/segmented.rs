//! Mutually exclusive choices on one track (Danh sách | Lịch, Ngày | Tuần | Tháng).

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    div, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::press::Press;
use crate::gpui_ui::text::{spoken, written, TextRoleExt};
use crate::gpui_ui::theme::{elevation, palette, pt, transparent};
use crate::ui_core::control_metrics::{COMPACT_HEIGHT, SEGMENT_PAD_X, SEGMENT_TRACK_PAD};
use crate::ui_core::type_scale::TextRole;

type ChangeHandler<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Segmented<T: Copy + PartialEq + 'static> {
    id: ElementId,
    value: T,
    options: Vec<(T, SharedString)>,
    on_change: ChangeHandler<T>,
}

impl<T: Copy + PartialEq + 'static> Segmented<T> {
    /// `on_change` runs only when another option is picked.
    pub fn new(
        id: impl Into<ElementId>,
        value: T,
        options: impl IntoIterator<Item = (T, impl Into<SharedString>)>,
        on_change: impl Fn(T, &mut Window, &mut App) + 'static,
    ) -> Self {
        let options = options.into_iter().map(|(option, label)| (option, label.into())).collect();
        Self { id: id.into(), value, options, on_change: Rc::new(on_change) }
    }
}

impl<T: Copy + PartialEq + 'static> RenderOnce for Segmented<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let mut track = div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .p(pt(SEGMENT_TRACK_PAD))
            .gap(pt(SEGMENT_TRACK_PAD))
            .rounded(pt(8.0))
            .bg(pal.bg_input_track)
            .role_text(TextRole::Label);
        for (index, (option, label)) in self.options.into_iter().enumerate() {
            let selected = option == self.value;
            let on_change = self.on_change.clone();
            let segment = Press::new((self.id.clone(), index.to_string()), spoken(&label).to_owned())
                .toggle(Role::Button, selected)
                .on_click(Some(Rc::new(move |_, window, cx| {
                    if !selected {
                        on_change(option, window, cx);
                    }
                })))
                .render(window, cx)
                .h(pt(COMPACT_HEIGHT))
                .px(pt(SEGMENT_PAD_X - 1.0))
                .border(pt(1.0))
                .whitespace_nowrap()
                .child(written(label));
            track = track.child(if selected {
                let fill = if pal.is_dark { pal.bg_hover } else { pal.bg_elevated };
                let segment = if pal.is_deep { segment.shadow(elevation(1, &pal, window)) } else { segment };
                segment.bg(fill).border_color(pal.border).text_color(pal.text_primary).strong()
            } else {
                segment
                    .border_color(transparent())
                    .text_color(pal.text_secondary)
                    .hover(|style| style.bg(pal.text_primary.opacity(0.06)))
            });
        }
        track
    }
}
