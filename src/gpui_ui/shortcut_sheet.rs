//! List of the keyboard shortcuts.

use gpui::{div, App, IntoElement, ParentElement, SharedString, Styled};

use super::text::TextRoleExt;
use super::theme::{palette, pt};
use crate::ui_core::navigation::CHEAT_SHEET;
use crate::ui_core::type_scale::TextRole;

const ROW: f32 = 20.0;
const ROW_GAP: f32 = 8.0;
const COLUMN_GAP: f32 = 18.0;

pub(super) fn content(cx: &App) -> impl IntoElement {
    let pal = palette(cx);
    let cell = || div().flex().items_center().h(pt(ROW)).whitespace_nowrap();
    let column = || div().flex().flex_col().flex_none().gap(pt(ROW_GAP));
    let keys = CHEAT_SHEET.map(|shortcut| {
        let keys: SharedString = match cfg!(target_os = "macos") {
            true => shortcut.keys.replace("Ctrl", "Cmd").into(),
            false => shortcut.keys.into(),
        };
        cell().role_text(TextRole::Label).text_color(pal.primary_text).child(keys)
    });
    let actions = CHEAT_SHEET
        .map(|shortcut| cell().role_text(TextRole::Body).text_color(pal.text_primary).child(shortcut.action));
    div().flex().gap(pt(COLUMN_GAP)).child(column().children(keys)).child(column().children(actions))
}
