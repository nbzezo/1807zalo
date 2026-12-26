//! Drop-down that narrows a list of conversations to some labels.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{div, App, IntoElement, ParentElement, Styled, Window};

use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::select::{drop_down, option_row};
use crate::gpui_ui::text::icon;
use crate::gpui_ui::theme::{palette, pt, solid};
use crate::labels::Label;
use crate::ui_core::lucide;

const NAME: &str = "Phân loại";

/// What was clicked in the list of labels.
#[derive(Clone, Copy)]
pub(super) enum LabelPick {
    Clear,
    Flip(i64),
    Manage,
}

impl LabelPick {
    /// Change the labels picked so far.
    pub fn apply(self, picked: &mut Vec<i64>) {
        match self {
            Self::Clear => picked.clear(),
            Self::Flip(id) => match picked.iter().position(|label| *label == id) {
                Some(at) => drop(picked.remove(at)),
                None => picked.push(id),
            },
            Self::Manage => {}
        }
    }
}

/// `shown`: every label and the picked ones, of which there are `count`.
pub(super) fn label_filter(
    id: &'static str,
    count: usize,
    shown: impl Fn(&App) -> (Vec<Label>, Vec<i64>) + 'static,
    pick: impl Fn(LabelPick, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let text = if count == 0 { NAME.to_owned() } else { format!("{NAME} ({count})") };
    let pick = Rc::new(pick);
    drop_down(id, NAME, text, 100.0, move |close, window, cx| {
        let pal = palette(cx);
        let (catalog, picked) = shown(cx);
        let clear = pick.clone();
        let clear = move |window: &mut Window, cx: &mut App| clear(LabelPick::Clear, window, cx);
        let mut rows = vec![option_row("label-all", "Tất cả", picked.is_empty(), clear, window, cx).into_any_element()];
        for Label { id, name, color, .. } in catalog {
            let (on, pick) = (picked.contains(&id), pick.clone());
            let flip: ClickHandler = Rc::new(move |_, window, cx| pick(LabelPick::Flip(id), window, cx));
            let check = div().flex().flex_none().items_center().justify_center().size(pt(14.0)).rounded(pt(4.0));
            let check = check.border(pt(1.0)).map(|el| {
                if on {
                    let el = el.bg(pal.primary).border_color(pal.primary).text_color(pal.primary_fg);
                    el.child(icon(lucide::CHECK, 11.0))
                } else {
                    el.border_color(pal.text_secondary)
                }
            });
            let row = Press::new(("label", id as u64), name.clone())
                .toggle(Role::CheckBox, on)
                .on_click(Some(flip))
                .render(window, cx)
                .w_full()
                .h(pt(20.0))
                .mt(pt(6.0))
                .gap(pt(4.0))
                .whitespace_nowrap()
                .child(div().w(pt(16.0)).pl(pt(2.0)).child(div().size(pt(8.0)).rounded(pt(4.0)).bg(solid(color))))
                .child(check)
                .child(name);
            rows.push(row.into_any_element());
        }
        let (pick, close) = (pick.clone(), close.clone());
        let manage = FormButton::plain("labels-manage", "Quản lý phân loại").on_click(move |_, window, cx| {
            pick(LabelPick::Manage, window, cx);
            close(window, cx);
        });
        rows.push(div().flex().mt(pt(6.0)).child(manage).into_any_element());
        rows
    })
}
