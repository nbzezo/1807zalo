//! The page to print as it will look, with the buttons that turn the photo.

use gpui::{
    canvas, div, fill, point, px, quad, size, App, BorderStyle, Bounds, Context, Corners, Div, Entity, Hsla,
    InteractiveElement, IntoElement, ParentElement, Pixels, Styled, Window,
};

use super::print_window::PrintView;
use crate::app_core::model::print_work::PrintWork;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::tooltip;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, transparent, white};
use crate::image_print::{PrintGridLayout, PrintOptions};
use crate::ui_core::lucide;
use crate::ui_core::print_window::{self as words, Area};
use crate::ui_core::type_scale::TextRole;

/// Buttons over the page, the page, and what it is in words.
pub(super) fn stage(view: &PrintView, window: &mut Window, cx: &mut Context<PrintView>) -> Div {
    let pal = palette(cx);
    let words = div().flex_none().max_w_full().truncate().role_text(TextRole::Caption).text_color(pal.text_muted);
    let words = words.child(words::summary(&view.work));
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .h_full()
        .p(pt(16.0))
        .child(toolbar(&view.work, window, cx))
        .child(div().flex_1().min_h_0().mt(pt(16.0)).child(page(cx.entity())))
        .child(div().flex().flex_none().justify_center().h(pt(14.0)).mt(pt(14.0)).child(words))
}

fn toolbar(work: &PrintWork, window: &mut Window, cx: &mut Context<PrintView>) -> Div {
    let pal = palette(cx);
    let mut tool = |id: &'static str, glyph, hint: &'static str, on, enabled, change: fn(&mut PrintWork)| {
        let ink = match (enabled, on) {
            (false, _) => pal.text_muted,
            (true, true) if pal.is_dark => pal.primary_hover,
            (true, true) => pal.primary,
            (true, false) => pal.text_secondary,
        };
        Press::new(id, hint)
            .enabled(enabled)
            .fade_disabled()
            .tooltip(Some(hint.into()))
            .on_click(Some(PrintView::on_work(cx, change)))
            .render(window, cx)
            .justify_center()
            .w(pt(33.0))
            .h(pt(28.0))
            .border(pt(1.0))
            .border_color(if on { pal.primary } else { pal.border })
            .bg(if on { pal.bg_selected } else { pal.bg_elevated })
            .text_color(ink)
            .child(icon(glyph, 12.5).mt(pt(2.0)))
    };
    let (options, can_edit) = (&work.options, work.can_edit());
    let tools = [
        tool("print-left", lucide::ROTATE_CCW, words::TURN_LEFT, false, can_edit, |work| work.options.rotate_ccw()),
        tool("print-right", lucide::ROTATE_CW, words::TURN_RIGHT, false, can_edit, |work| work.options.rotate_cw()),
        tool("print-across", lucide::FLIP_HORIZONTAL, words::FLIP_ACROSS, options.flip_horizontal, can_edit, |work| {
            work.options.flip_horizontal = !work.options.flip_horizontal;
        }),
        tool("print-down", lucide::FLIP_VERTICAL, words::FLIP_DOWN, options.flip_vertical, can_edit, |work| {
            work.options.flip_vertical = !work.options.flip_vertical;
        }),
        tool("print-guide", lucide::FRAME, words::MARGIN_GUIDE, work.show_margin_guide, true, |work| {
            work.show_margin_guide = !work.show_margin_guide;
        }),
        tool("print-undo", lucide::UNDO_2, words::RESET, false, can_edit && options.has_custom_adjustments(), |work| {
            work.options.reset_layout_defaults();
        }),
    ];
    let fineness = words::resolution(work).map(|(text, coarse)| {
        let line = div().id("print-fineness").relative().min_w_0().role_text(TextRole::Label);
        let line = line.text_color(if coarse { pal.warning } else { pal.text_muted });
        let line = line.child(div().truncate().child(text));
        if coarse {
            tooltip::attach(line, "print-fineness".into(), words::FEW_PIXELS.into(), window, cx)
        } else {
            line
        }
    });
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(pt(30.0))
        .gap(pt(6.0))
        .children(tools)
        .child(div().flex().flex_1().min_w_0().justify_end().children(fineness))
}

/// The options of the page. It stays as it is until the turned photo is ready to be drawn.
fn drawn_options(view: &PrintView) -> PrintOptions {
    let mut options = view.work.options.clone();
    if let Some((drawn, _)) = &view.picture {
        options.rotation_quarter_turns = drawn.quarter_turns;
    }
    options
}

/// The sheet of paper with the photo on it.
fn page(view: Entity<PrintView>) -> impl IntoElement {
    let paint = move |stage: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
        let pal = palette(cx);
        let unit = pt_px(1.0, window);
        let place = |area: &Area| Bounds {
            origin: stage.origin + point(unit * area.x, unit * area.y),
            size: size(unit * area.width, unit * area.height),
        };
        let outline = |area: Bounds<Pixels>, color: Hsla| {
            quad(area, px(0.0), transparent(), unit, color, BorderStyle::Solid)
        };
        let view = view.read(cx);
        let (PrintView { work, picture, .. }, options) = (view, drawn_options(view));
        let page = words::page(work, &options, (stage.size.width / unit, stage.size.height / unit));
        let paper = place(&page.paper);
        if work.loading {
            window.paint_quad(fill(paper, if pal.is_dark { pal.bg_elevated } else { white() }));
            window.paint_quad(outline(paper, pal.border));
            let pad = (page.paper.width.min(page.paper.height) * 0.14).max(10.0);
            let photo = page.paper.shrunk(pad, pad);
            if photo.width > 0.0 && photo.height > 0.0 {
                window.paint_quad(fill(place(&photo), pal.bg_hover).corner_radii(unit * 6.0));
            }
            return;
        }
        window.paint_quad(fill(paper, white()));
        let cut = pal.border.opacity(if pal.is_dark { 0.45 } else { 0.9 });
        let has_guides = work.show_margin_guide && options.grid_layout != PrintGridLayout::One;
        let (picture, draws_cut) = (picture.as_ref().map(|(_, picture)| picture.clone()), options.draw_tile_border);
        for tile in page.tiles.iter().map(place) {
            if let Some(picture) = &picture {
                let part = page.part;
                let whole = size(tile.size.width / part.width, tile.size.height / part.height);
                let origin = tile.origin - point(whole.width * part.x, whole.height * part.y);
                let whole = Bounds { origin, size: whole };
                let _ = window.paint_image(tile, whole, Corners::default(), picture.clone(), 0, false);
            }
            if draws_cut {
                window.paint_quad(outline(tile, cut));
            }
            if has_guides {
                window.paint_quad(outline(tile, pal.primary.opacity(0.35)));
            }
        }
        if let Some(guide) = &page.guide {
            window.paint_quad(outline(place(guide), pal.primary.opacity(0.55)));
        }
        window.paint_quad(outline(paper, pal.border));
    };
    canvas(|_, _, _| (), paint).size_full()
}
