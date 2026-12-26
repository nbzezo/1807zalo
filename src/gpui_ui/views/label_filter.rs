//! Drop-down that narrows a list of conversations to some labels.

use std::rc::Rc;

use gpui::{div, App, IntoElement, ParentElement, Styled, Window};

use crate::app_core::model::labels::TITLE;
use crate::gpui_ui::components::check_box::check_box;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::ClickHandler;
use crate::gpui_ui::components::select::{drop_down, option_row};
use crate::gpui_ui::theme::{pt, solid};
use crate::labels::Label;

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
    let width = if count == 0 { 100.0 } else { 115.0 };
    drop_down(id, NAME, text, width, move |close, window, cx| {
        let (catalog, picked) = shown(cx);
        let clear = pick.clone();
        let clear = move |window: &mut Window, cx: &mut App| clear(LabelPick::Clear, window, cx);
        let mut rows = vec![option_row("label-all", "Tất cả", picked.is_empty(), clear, window, cx).into_any_element()];
        for Label { id, name, color, .. } in catalog {
            let (on, pick) = (picked.contains(&id), pick.clone());
            let flip: ClickHandler = Rc::new(move |_, window, cx| pick(LabelPick::Flip(id), window, cx));
            let row = check_box(("label", id as u64), name, on, Some(solid(color)), flip, window, cx);
            let row = row.w_full().mt(pt(6.0));
            rows.push(row.into_any_element());
        }
        let (pick, close) = (pick.clone(), close.clone());
        let manage = FormButton::plain("labels-manage", TITLE).on_click(move |_, window, cx| {
            pick(LabelPick::Manage, window, cx);
            close(window, cx);
        });
        rows.push(div().flex().mt(pt(6.0)).child(manage).into_any_element());
        rows
    })
}
