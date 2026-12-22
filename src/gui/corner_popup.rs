//! Drawing of the corner popup card for a new message. Every element has a fixed place computed
//! by [`layout_card`] before the window opens, so the window height always matches the content.

use super::popup_state::{age_label, badge_label, collapsed_preview, IncomingPopupState};
use super::theme::{role_font_weighted, Weight};
use super::*;
use std::sync::Arc;

pub(super) const CARD_W: f32 = 376.0;
const PAD_X: f32 = 14.0;
const PAD_TOP: f32 = 12.0;
const PAD_BOTTOM: f32 = 14.0;
const AVATAR: f32 = 42.0;
const TEXT_X: f32 = PAD_X + AVATAR + 12.0;
const TEXT_W: f32 = CARD_W - TEXT_X - PAD_X;
const TITLE_H: f32 = 20.0;
const TEXT_TOP: f32 = PAD_TOP + TITLE_H + 2.0;
const TOGGLE_H: f32 = 24.0;
const STRIP_H: f32 = 28.0;
const FOOTER_H: f32 = 32.0;
const BUTTON_W: f32 = 76.0;
const MAX_TEXT_H: f32 = 204.0;

/// What the user asked for in this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CardAction {
    Dismiss,
    Open,
    Send,
    ToggleExpanded,
    ShowWaiting,
}

/// Measured message text and the card height it needs.
pub(super) struct CardLayout {
    text: Arc<egui::Galley>,
    text_h: f32,
    expandable: bool,
    waiting: Option<(String, &'static str)>,
    pub(super) height: f32,
}

/// Everything the card shows besides the popup state itself.
pub(super) struct CardView<'a> {
    pub(super) pal: &'a ThemePalette,
    pub(super) avatar: Option<TextureHandle>,
    pub(super) logo: Option<TextureHandle>,
    pub(super) mask_avatar: bool,
    /// `false` on the lock screen: the card shows no reply box and ignores clicks.
    pub(super) interactive: bool,
    /// Remaining share of the auto-dismiss countdown; `None` hides the bar.
    pub(super) remaining: Option<f32>,
}

/// Measure the card for the current popup state.
pub(super) fn layout_card(
    ctx: &egui::Context,
    pal: &ThemePalette,
    popup: &IncomingPopupState,
    interactive: bool,
) -> CardLayout {
    let expanded = popup.expanded && interactive;
    let (body, cut) = if expanded {
        (popup.text.clone(), false)
    } else {
        collapsed_preview(&popup.text)
    };
    let mut job = egui::text::LayoutJob::default();
    if !popup.sender.is_empty() {
        job.append(
            &format!("{}: ", crate::text_norm::nfc(&popup.sender)),
            0.0,
            egui::TextFormat::simple(
                role_font_weighted(TextRole::Label, Weight::SemiBold),
                pal.text_primary,
            ),
        );
    }
    job.append(
        &body,
        0.0,
        egui::TextFormat::simple(role_font(TextRole::Label), pal.text_secondary),
    );
    job.wrap.max_width = TEXT_W;
    if !expanded {
        job.wrap.max_rows = 2;
    }
    let text = ctx.fonts(|f| f.layout_job(job));
    let text_h = text.size().y.min(MAX_TEXT_H).ceil();
    let expandable = interactive && !popup.private && (expanded || cut || text.elided);
    let waiting = popup.waiting_line().filter(|_| interactive);

    let toggle_h = if expandable { TOGGLE_H } else { 0.0 };
    let mut height = (TEXT_TOP + text_h + toggle_h).max(PAD_TOP + AVATAR);
    if waiting.is_some() {
        height += 8.0 + STRIP_H;
    }
    if interactive {
        height += 10.0 + FOOTER_H;
    }
    CardLayout { text, text_h, expandable, waiting, height: height + PAD_BOTTOM }
}

/// Draw the card into the whole popup window; edits the reply draft and focus flag in place.
pub(super) fn show_card(
    ui: &mut egui::Ui,
    popup: &mut IncomingPopupState,
    layout: &CardLayout,
    view: &CardView<'_>,
) -> Option<CardAction> {
    let pal = view.pal;
    let card = ui.max_rect();
    let origin = card.min;
    let at = |x: f32, y: f32, w: f32, h: f32| {
        Rect::from_min_size(origin + Vec2::new(x, y), Vec2::new(w, h))
    };
    let mut action = None;

    // Registered first so every control drawn later wins the click.
    if view.interactive && !popup.is_held() {
        let open = ui.interact(card, ui.id().with("popup_card_open"), Sense::click());
        if open.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            action = Some(CardAction::Open);
        }
    }

    paint_avatar(ui, popup, view, at(PAD_X, PAD_TOP, AVATAR, AVATAR));

    let close_rect = at(CARD_W - PAD_X - 19.0, PAD_TOP - 2.0, 24.0, 24.0);
    let close = egui::Button::new(
        RichText::new(lucide::X).icon_size(12.5).color(pal.text_muted),
    )
    .frame(false);
    if ui
        .put(close_rect, close)
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text_named("Đóng thông báo (Esc)")
        .clicked()
    {
        action = Some(CardAction::Dismiss);
    }
    let age = ui.painter().layout_no_wrap(
        age_label(popup.arrived_at.elapsed().as_secs()),
        role_font(TextRole::Caption),
        pal.text_muted,
    );
    let age_x = close_rect.left() - 4.0 - age.size().x;
    let age_y = origin.y + PAD_TOP + (TITLE_H - age.size().y) * 0.5;
    ui.painter().galley(Pos2::new(age_x, age_y), age, pal.text_muted);

    let title_rect = Rect::from_min_max(
        origin + Vec2::new(TEXT_X, PAD_TOP),
        Pos2::new(age_x - 8.0, origin.y + PAD_TOP + TITLE_H),
    );
    let title = RichText::new(crate::text_norm::nfc(&popup.title))
        .font(role_font_weighted(TextRole::Body, Weight::SemiBold))
        .color(pal.text_primary);
    left_aligned(ui, title_rect, |ui| {
        ui.add(egui::Label::new(title).truncate().selectable(false));
    });

    let mut y = TEXT_TOP;
    let text_rect = at(TEXT_X, y, TEXT_W, layout.text_h);
    let reading = popup.expanded && view.interactive;
    if reading {
        let mut area = ui.new_child(egui::UiBuilder::new().max_rect(text_rect));
        egui::ScrollArea::vertical()
            .id_salt("popup_full_text")
            .max_height(layout.text_h)
            .auto_shrink([false, false])
            .show(&mut area, |ui| ui.add(egui::Label::new(layout.text.clone()).selectable(true)));
    } else {
        left_aligned(ui, text_rect, |ui| {
            ui.add(egui::Label::new(layout.text.clone()).selectable(false));
        });
    }
    y += layout.text_h;

    if layout.expandable {
        let label = if reading {
            format!("Thu gọn {}", lucide::CHEVRON_UP)
        } else {
            format!("Xem thêm {}", lucide::CHEVRON_DOWN)
        };
        let toggle = egui::Button::new(
            RichText::new(label)
                .font(role_font_weighted(TextRole::Label, Weight::SemiBold))
                .color(pal.primary_text),
        )
        .frame(false);
        left_aligned(ui, at(TEXT_X, y, TEXT_W, TOGGLE_H), |ui| {
            ui.spacing_mut().button_padding.x = 0.0;
            if ui.add(toggle).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                action = Some(CardAction::ToggleExpanded);
            }
        });
        y += TOGGLE_H;
    }
    y = y.max(PAD_TOP + AVATAR);

    if let Some((line, button)) = &layout.waiting {
        y += 8.0;
        let strip = at(PAD_X, y, CARD_W - 2.0 * PAD_X, STRIP_H);
        if waiting_strip(ui, pal, strip, line, button) {
            action = Some(CardAction::ShowWaiting);
        }
        y += STRIP_H;
    }

    if view.interactive {
        y += 10.0;
        let footer = at(PAD_X, y, CARD_W - 2.0 * PAD_X, FOOTER_H);
        if let Some(asked) = footer_row(ui, pal, popup, footer) {
            action = Some(asked);
        }
    }

    if let Some(share) = view.remaining {
        let bar = Rect::from_min_size(
            Pos2::new(card.left() + PAD_X, card.bottom() - 6.0),
            Vec2::new((CARD_W - 2.0 * PAD_X) * share, 2.0),
        );
        ui.painter().rect_filled(bar, Rounding::same(1.0), pal.text_muted.gamma_multiply(0.55));
    }
    action
}

fn left_aligned(ui: &mut egui::Ui, rect: Rect, add: impl FnOnce(&mut egui::Ui)) {
    let builder = egui::UiBuilder::new()
        .max_rect(rect)
        .layout(Layout::left_to_right(Align::Center));
    add(&mut ui.new_child(builder));
}

/// Line announcing the waiting notification; returns whether it was clicked.
fn waiting_strip(ui: &mut egui::Ui, pal: &ThemePalette, rect: Rect, line: &str, button: &str) -> bool {
    let resp = ui
        .interact(rect, ui.id().with("popup_waiting"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .named(&format!("{line}. {button}"));
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(8.0), pal.soft_tint(pal.primary));
    if resp.has_focus() {
        painter.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0_f32, pal.primary_hover));
    }
    let button = painter.layout_no_wrap(
        button.to_string(),
        role_font_weighted(TextRole::Label, Weight::SemiBold),
        pal.primary_text,
    );
    let button_x = rect.right() - 10.0 - button.size().x;
    let mut job = egui::text::LayoutJob::simple_singleline(
        crate::text_norm::nfc(line).to_string(),
        role_font(TextRole::Label),
        pal.primary_text,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(button_x - rect.left() - 18.0);
    let line = painter.layout_job(job);
    let line_y = rect.center().y - line.size().y * 0.5;
    painter.galley(Pos2::new(rect.left() + 10.0, line_y), line, pal.primary_text);
    painter.galley(Pos2::new(button_x, line_y), button, pal.primary_text);
    resp.clicked()
}

/// Reply box plus the single button: "Mở chat" while the box is empty, "Gửi" once it has text.
fn footer_row(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    popup: &mut IncomingPopupState,
    rect: Rect,
) -> Option<CardAction> {
    let mut action = None;
    let mut button_rect = rect;
    if popup.can_reply() {
        button_rect.set_left(rect.right() - BUTTON_W);
        let input = Rect::from_min_max(rect.min, Pos2::new(button_rect.left() - 8.0, rect.bottom()));
        let hint = if popup.private {
            "Trả lời nhanh…".to_string()
        } else if popup.is_group {
            "Trả lời nhóm…".to_string()
        } else {
            format!("Trả lời {}…", crate::text_norm::nfc(&popup.title))
        };
        let active = popup.reply_focused || popup.has_draft();
        let border = if active { pal.primary } else { pal.border };
        ui.painter().rect(input, Rounding::same(8.0), pal.bg_input, Stroke::new(1.0_f32, border));
        let edit = ui
            .put(
                input.shrink2(Vec2::new(10.0, 4.0)),
                egui::TextEdit::singleline(&mut popup.reply_draft)
                    .id_salt(("popup_reply", &popup.thread_id))
                    .hint_text(RichText::new(hint).color(pal.text_muted))
                    .frame(false)
                    .margin(Margin::ZERO)
                    .vertical_align(Align::Center)
                    .font(role_font(TextRole::Label)),
            )
            .named("Trả lời nhanh");
        popup.reply_focused = edit.has_focus();
        if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && popup.has_draft() {
            action = Some(CardAction::Send);
        }
    }

    let sending = popup.has_draft();
    let (label, fill, fg) = if sending {
        ("Gửi", pal.primary, pal.primary_fg)
    } else if popup.can_reply() {
        ("Mở chat", pal.soft_tint(pal.primary), pal.primary_text)
    } else {
        ("Mở 1807zalo", pal.soft_tint(pal.primary), pal.primary_text)
    };
    let button = egui::Button::new(
        RichText::new(label)
            .font(role_font_weighted(TextRole::Label, Weight::SemiBold))
            .color(fg),
    )
    .fill(fill)
    .stroke(Stroke::NONE)
    .rounding(Rounding::same(8.0));
    let mut resp = ui.put(button_rect, button).on_hover_cursor(CursorIcon::PointingHand);
    if sending {
        resp = resp.on_hover_text("Gửi (Enter)");
    }
    if resp.clicked() {
        action = Some(if sending { CardAction::Send } else { CardAction::Open });
    }
    action
}

/// Conversation avatar with the unread badge (top right) and the app logo (bottom right).
fn paint_avatar(ui: &egui::Ui, popup: &IncomingPopupState, view: &CardView<'_>, rect: Rect) {
    let pal = view.pal;
    let painter = ui.painter();
    let (center, r) = (rect.center(), rect.width() * 0.5);
    let full_uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    if view.mask_avatar || popup.private {
        painter.circle_filled(center, r, pal.bg_hover);
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            lucide::LOCK,
            icon_font(16.0),
            pal.text_secondary,
        );
    } else if let Some(tex) = &view.avatar {
        painter.add(egui::epaint::RectShape {
            rect,
            rounding: Rounding::same(r),
            fill: Color32::WHITE,
            stroke: Stroke::NONE,
            blur_width: 0.0,
            fill_texture_id: tex.id(),
            uv: full_uv,
        });
    } else {
        painter.circle_filled(center, r, avatar_color_for(&popup.title, popup.is_group));
        let initial = popup.title.chars().find(|c| c.is_alphanumeric()).unwrap_or('Z');
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            initial.to_uppercase().to_string(),
            icon_font(16.0),
            Color32::WHITE,
        );
    }

    if let Some(logo) = &view.logo {
        let badge = Rect::from_center_size(rect.max - Vec2::splat(5.0), Vec2::splat(18.0));
        painter.rect_filled(badge, Rounding::same(6.0), pal.bg_elevated);
        painter.image(logo.id(), badge.shrink(2.0), full_uv, Color32::WHITE);
    }
    if view.mask_avatar || popup.private {
        return;
    }
    if let Some(count) = badge_label(popup.unread_total) {
        let text = painter.layout_no_wrap(
            count,
            role_font_weighted(TextRole::Caption, Weight::SemiBold),
            pal.primary_fg,
        );
        let w = (text.size().x + 8.0).max(16.0);
        let pill = Rect::from_min_size(Pos2::new(rect.right() + 5.0 - w, rect.top() - 4.0), Vec2::new(w, 15.0));
        painter.rect_filled(pill.expand(2.0), Rounding::same(9.5), pal.bg_elevated);
        painter.rect_filled(pill, Rounding::same(7.5), pal.primary);
        painter.galley(pill.center() - text.size() * 0.5, text, pal.primary_fg);
    }
}
