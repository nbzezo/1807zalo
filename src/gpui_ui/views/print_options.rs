//! Settings of the print window: printer, copies, paper, and how the photo lies on it.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, Context, Div, InteractiveElement, ParentElement, SharedString, Stateful, StatefulInteractiveElement,
    Styled, Window,
};

use super::print_window::PrintView;
use crate::gpui_ui::components::paint::check_box;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::select::Select;
use crate::gpui_ui::components::slider::Slider;
use crate::gpui_ui::scrolling;
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, soft_stroke, soft_tint, transparent, view_size, Palette};
use crate::image_print::{PaperSize, PrintOptions};
use crate::ui_core::lucide;
use crate::ui_core::print_window::{self as words, Choice};
use crate::ui_core::type_scale::TextRole;

/// Between two settings, and between the name of one and its control.
const SECTION_GAP: f32 = 18.0;
const NAME_GAP: f32 = 12.0;
/// Least height of a line of text.
const ROW: f32 = 20.0;
/// Room of the sidebar beside the settings.
const BESIDE: f32 = 44.0;

/// Text of a link in the pane.
fn link_ink(pal: &Palette) -> gpui::Hsla {
    if pal.is_dark {
        pal.primary_hover
    } else {
        pal.primary
    }
}

/// Name of a setting, and what it comes to at the right edge.
fn header(name: &'static str, hint: Option<String>, cx: &App) -> Div {
    let pal = palette(cx);
    let hint = hint.map(|hint| {
        let hint = div().min_w_0().truncate().child(written(hint));
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .justify_end()
            .role_text(TextRole::Caption)
            .text_color(pal.text_muted)
            .child(hint)
    });
    let name = div().flex_none().role_text(TextRole::Label).text_color(pal.text_primary).child(name);
    div().flex().flex_none().items_center().h(pt(ROW)).pt(pt(1.0)).gap(pt(8.0)).child(name).children(hint)
}

/// A card in the pane, a little narrower than the settings.
fn card(fill: gpui::Hsla, edge: gpui::Hsla) -> Div {
    div().flex_none().mr(pt(2.0)).rounded(pt(8.0)).border(pt(1.0)).border_color(edge).bg(fill)
}

/// A setting whose few choices lie beside each other.
fn segments<T: Copy + PartialEq + 'static>(
    name: &'static str,
    hint: Option<String>,
    (choices, size): (&[Choice<T>], f32),
    chosen: T,
    pick: fn(&mut PrintOptions, T),
    window: &mut Window,
    cx: &mut Context<PrintView>,
) -> Div {
    let pal = palette(cx);
    let track = card(pal.bg_input_track, pal.border).flex().h(pt(34.0)).p(pt(2.0)).gap(pt(4.0));
    let track = track.id(name).role(Role::RadioGroup).aria_label(name);
    let track = choices.iter().fold(track, |track, &(value, label, tip)| {
        let on = value == chosen;
        let segment = Press::new(SharedString::from(format!("{name}/{label}")), label)
            .toggle(Role::RadioButton, on)
            .tooltip(Some(tip.into()))
            .on_click(Some(PrintView::on_work(cx, move |work| pick(&mut work.options, value))))
            .render(window, cx)
            .flex_1()
            .min_w_0()
            .justify_center()
            .border(pt(1.0))
            .sized_text(size)
            .border_color(if on { pal.primary } else { transparent() })
            .text_color(if on { link_ink(&pal) } else { pal.text_secondary })
            .when(on, |el| el.bg(pal.bg_selected))
            .child(div().min_w_0().truncate().child(label));
        track.child(segment)
    });
    div().flex().flex_col().flex_none().gap(pt(NAME_GAP)).child(header(name, hint, cx)).child(track)
}

/// Button with only an icon.
fn sign_button(id: &'static str, hint: &'static str, enabled: bool, act: ClickHandler) -> Press {
    let button = Press::new(id, hint).enabled(enabled).fade_disabled();
    button.tooltip(Some(hint.into())).on_click(Some(act))
}

/// The look of such a button, `height` points high.
fn signed(button: Stateful<Div>, glyph: &'static str, height: f32, pal: &Palette) -> Stateful<Div> {
    let button =
        button.justify_center().w(pt(33.0)).h(pt(height)).border(pt(1.0)).border_color(pal.border).bg(pal.bg_input);
    button.child(icon(glyph, 12.5).mt(pt(2.0)))
}

/// Button that is only text.
fn link(id: &'static str, name: &'static str, act: ClickHandler) -> Press {
    Press::new(id, name).fade_disabled().on_click(Some(act))
}

impl PrintView {
    /// All settings, which scroll when the window is low.
    pub(super) fn settings_pane(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let width = words::sidebar_width(view_size(window).0) - BESIDE;
        let options = &self.work.options;
        let settings = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(pt(width))
            .gap(pt(SECTION_GAP))
            .child(self.heading(window, cx))
            .child(self.printer(width, window, cx))
            .child(self.copies(window, cx))
            .child(self.paper(width, cx))
            .child(segments(
                "Hướng giấy",
                words::orientation_hint(&self.work),
                (&words::ORIENTATIONS, words::CHOICE_TEXT),
                options.orientation,
                |options, value| options.orientation = value,
                window,
                cx,
            ))
            .child(segments(
                "Chế độ màu",
                None,
                (&words::COLOR_MODES, words::CHOICE_TEXT),
                options.color_mode,
                |options, value| options.color_mode = value,
                window,
                cx,
            ))
            .child(segments(
                "Số ảnh trên trang",
                words::grid_hint(&self.work),
                (&words::GRIDS, words::CHOICE_TEXT),
                options.grid_layout,
                |options, value| options.grid_layout = value,
                window,
                cx,
            ))
            .child(self.fit(window, cx))
            .child(segments(
                "Lề giấy",
                Some(options.margin_preset.name_label().to_owned()),
                (&words::MARGINS, words::CHOICE_TEXT),
                options.margin_preset,
                |options, value| options.margin_preset = value,
                window,
                cx,
            ))
            .child(self.scale(width, window, cx))
            .child(self.advanced(window, cx))
            .children(self.failure(window, cx));
        let list =
            div().id("print-settings").size_full().overflow_y_scroll().track_scroll(&self.scroll).child(settings);
        let list = div().relative().size_full().child(list).child(scrolling::bar(&self.scroll, window, cx));
        div().flex_1().min_h_0().p(pt(16.0)).child(list)
    }

    fn heading(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let reset = self.work.options.has_custom_adjustments().then(|| {
            link("print-reset", "Đặt lại", Self::on_work(cx, |work| work.options.reset_layout_defaults()))
                .enabled(self.work.can_edit())
                .render(window, cx)
                .px(pt(10.0))
                .py(pt(6.0))
                .role_text(TextRole::Label)
                .text_color(link_ink(&pal))
                .child("Đặt lại")
        });
        let title = div().flex().flex_1().items_center().h(pt(ROW)).role_text(TextRole::Body);
        let title = title.text_color(pal.text_primary).child("Thiết lập in");
        div().flex().flex_none().min_h(pt(ROW)).child(title).children(reset)
    }

    fn printer(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let work = &self.work;
        let view = cx.entity();
        let names = work.printers.iter().map(words::printer_label);
        let chosen = work.printer().and_then(|chosen| work.printers.iter().position(|printer| printer == chosen));
        let pick = move |at: usize, _: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| {
                if let Some(printer) = view.work.printers.get(at) {
                    view.work.options.printer_name.clone_from(&printer.name);
                    cx.notify();
                }
            });
        };
        let list = Select::new("print-printer", "Máy in", names, chosen.unwrap_or(usize::MAX), width - 38.0, pick)
            .sunken()
            .empty_text(words::chosen_printer_label(work));
        let again: ClickHandler = Rc::new(cx.listener(|view, _, _, cx| view.reload(cx)));
        let again = sign_button("print-again", words::REFRESH_HINT, work.can_edit(), again).radius(8.0);
        let again = signed(again.render(window, cx), lucide::REFRESH, 30.0, &pal).text_color(pal.text_secondary);
        let notice = |text: &'static str| div().role_text(TextRole::Label).child(text);
        let offline = work.printer().is_some_and(|printer| printer.is_offline);
        let offline = offline.then(|| notice(words::PRINTER_OFFLINE).mt(pt(10.0)).text_color(pal.warning));
        let none = (!work.loading && work.printers.is_empty()).then(|| {
            let card = card(pal.bg_elevated, pal.border).mt(pt(12.0)).px(pt(9.0)).py(pt(7.0));
            card.text_color(pal.text_secondary).child(notice(words::NO_PRINTER))
        });
        let row = div().flex().gap(pt(8.0)).mt(pt(NAME_GAP)).child(list).child(again);
        div().flex_none().child(header("Máy in", None, cx)).child(row).children(offline).children(none)
    }

    fn copies(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let copies = self.work.options.clamped_copies();
        let less =
            Self::on_work(cx, |work| work.options.copies = work.options.clamped_copies().saturating_sub(1).max(1));
        let more = Self::on_work(cx, |work| work.options.copies = (work.options.clamped_copies() + 1).min(99));
        let mut step = |id, hint, enabled, glyph, act| {
            let ink = if enabled { pal.text_primary } else { pal.text_muted };
            signed(sign_button(id, hint, enabled, act).render(window, cx), glyph, 28.0, &pal).text_color(ink)
        };
        let less = step("print-less", "Giảm số bản", copies > 1, lucide::MINUS, less);
        let more = step("print-more", "Tăng số bản", copies < 99, lucide::PLUS, more);
        let count = div().flex().w(pt(34.0)).justify_center().role_text(TextRole::Body).child(copies.to_string());
        let steps = div().flex().items_center().gap(pt(6.0)).child(less).child(count).child(more);
        let name = div().flex().flex_1().items_center().h(pt(ROW)).role_text(TextRole::Label).child("Số bản in");
        div().flex().flex_none().text_color(pal.text_primary).child(name).child(steps)
    }

    fn paper(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let view = cx.entity();
        let chosen = PaperSize::ALL.iter().position(|paper| *paper == self.work.options.paper_size);
        let pick = move |at: usize, _: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| {
                if let Some(paper) = PaperSize::ALL.get(at) {
                    view.work.options.paper_size = *paper;
                    cx.notify();
                }
            });
        };
        let names = PaperSize::ALL.map(PaperSize::label);
        let list = Select::new("print-paper", "Cỡ giấy", names, chosen.unwrap_or(0), width, pick).sunken();
        let hint = Some(words::paper_hint(&self.work));
        div().flex().flex_col().flex_none().gap(pt(NAME_GAP)).child(header("Cỡ giấy", hint, cx)).child(list)
    }

    fn fit(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mode = self.work.options.fit_mode;
        let modes = words::fit_modes();
        let modes = segments(
            "Khớp khung",
            None,
            (&modes, words::FIT_TEXT),
            mode,
            |options, value| options.fit_mode = value,
            window,
            cx,
        );
        let about = div().role_text(TextRole::Caption).text_color(palette(cx).text_muted).child(mode.description());
        div().flex_none().child(modes).child(about.mt(pt(10.0)))
    }

    fn scale(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let percent = self.work.options.clamped_scale_percent();
        let whole = (percent != 100).then(|| {
            link("print-whole", "100%", Self::on_work(cx, |work| work.options.scale_percent = 100))
                .tooltip(Some("Đặt lại thu phóng 100%".into()))
                .render(window, cx)
                .px(pt(10.0))
                .py(pt(6.0))
                .role_text(TextRole::Label)
                .text_color(link_ink(&pal))
                .child("100%")
        });
        let name = div().flex_1().role_text(TextRole::Label).text_color(pal.text_primary).child("Thu phóng");
        let now = div().role_text(TextRole::Caption).text_color(pal.text_muted).child(format!("{percent}%"));
        let view = cx.entity();
        let slider = Slider::new("print-scale", "Thu phóng", words::scale_part(percent), move |part, _, cx| {
            view.update(cx, |view, cx| {
                view.work.options.scale_percent = words::scale_at(part);
                cx.notify();
            });
        });
        let head = div().flex().items_center().min_h(pt(ROW)).gap(pt(8.0)).child(name).children(whole).child(now);
        div()
            .flex_none()
            .child(head)
            .child(div().mt(pt(10.0)).child(slider.step(words::scale_step()).plain(width - 8.0)))
    }

    fn advanced(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const NAME: &str = "Tùy chọn nâng cao";
        const CUT: &str = "Kẻ viền cắt quanh ảnh";
        let pal = palette(cx);
        let options = &self.work.options;
        let open = self.work.show_advanced;
        let glyph = if open { lucide::CHEVRON_DOWN } else { lucide::CHEVRON_RIGHT };
        let hint = div().min_w_0().truncate().child(words::advanced_hint(options));
        let hint = div().flex().flex_1().min_w_0().justify_end().role_text(TextRole::Caption).child(hint);
        let toggle = Press::new("print-advanced", NAME)
            .expanded(open)
            .radius(8.0)
            .on_click(Some(Self::on_work(cx, |work| work.show_advanced = !work.show_advanced)))
            .render(window, cx)
            .gap(pt(6.0))
            .px(pt(9.0))
            .h(pt(34.0))
            .mr(pt(2.0))
            .border(pt(1.0))
            .border_color(pal.border)
            .bg(pal.bg_input)
            .child(icon(glyph, 12.5).text_color(pal.text_secondary))
            .child(div().flex_none().role_text(TextRole::Label).text_color(pal.text_primary).child(NAME))
            .child(hint.text_color(pal.text_muted));
        let more = open.then(|| {
            let place = |options: &mut PrintOptions, value| options.alignment = value;
            let quality = |options: &mut PrintOptions, value| options.quality = value;
            let cut = Press::new("print-cut", CUT)
                .toggle(Role::CheckBox, options.draw_tile_border)
                .on_click(Some(Self::on_work(cx, |work| {
                    work.options.draw_tile_border = !work.options.draw_tile_border;
                })))
                .render(window, cx)
                .h(pt(20.0))
                .gap(pt(4.0))
                .child(check_box(options.draw_tile_border, &pal))
                .child(CUT);
            card(pal.bg_elevated, pal.border)
                .flex()
                .flex_col()
                .mt(pt(12.0))
                .p(pt(9.0))
                .gap(pt(16.0))
                .child(segments(
                    "Vị trí trên trang",
                    None,
                    (&words::ALIGNMENTS, words::CHOICE_TEXT),
                    options.alignment,
                    place,
                    window,
                    cx,
                ))
                .child(segments(
                    "Chất lượng in",
                    None,
                    (&words::QUALITIES, words::CHOICE_TEXT),
                    options.quality,
                    quality,
                    window,
                    cx,
                ))
                .child(cut.role_text(TextRole::Label).text_color(pal.text_primary))
        });
        div().flex_none().child(toggle).children(more)
    }

    /// Why it did not work. The button follows the last word.
    fn failure(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        const WORD_GAP: f32 = 3.4;
        let pal = palette(cx);
        let error = self.work.error.clone()?;
        let retry = self.work.photo.is_none().then(|| {
            Press::new("print-retry", "Thử lại")
                .on_click(Some(Rc::new(cx.listener(|view, _, _, cx| view.reload(cx)))))
                .render(window, cx)
                .ml(pt(8.0 - WORD_GAP))
                .px(pt(9.0))
                .py(pt(5.0))
                .border(pt(1.0))
                .border_color(pal.border)
                .bg(pal.bg_elevated)
                .text_color(pal.text_primary)
                .child("Thử lại")
        });
        let card = card(soft_tint(&pal, pal.danger), soft_stroke(&pal, pal.danger)).px(pt(9.0)).py(pt(7.0));
        let card = card.flex().flex_wrap().items_center().gap_x(pt(WORD_GAP)).gap_y(pt(3.0));
        let card = card.role_text(TextRole::Label).text_color(pal.danger_text);
        let words = error.split_whitespace().map(|word| div().max_w_full().child(written(word.to_owned())));
        Some(card.children(words).children(retry))
    }
}
