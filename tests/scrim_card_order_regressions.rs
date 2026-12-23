//! A dialog card stays above its own scrim after the dialog was dismissed by clicking the scrim.

use eframe::egui;
use egui::{pos2, vec2, Event, Id, LayerId, Order, PointerButton, Pos2, Rect, Sense};
use zalo_rust::gui::overlay::keep_card_above_scrim;

const SCREEN: Rect = Rect { min: Pos2::ZERO, max: pos2(800.0, 600.0) };

/// One frame of a scrim + centred card dialog. Returns (scrim clicked, card button clicked).
fn frame(ctx: &egui::Context, open: bool, fixed: bool, events: Vec<Event>) -> (bool, bool) {
    let mut clicked = (false, false);
    let input = egui::RawInput { screen_rect: Some(SCREEN), events, ..Default::default() };
    ctx.run_pass(input, |ctx| {
        if !open {
            return;
        }
        let scrim = egui::Area::new(Id::unique("scrim"))
            .order(Order::Foreground)
            .fixed_pos(SCREEN.min)
            .show(ctx, |ui| {
                clicked.0 = ui.allocate_exact_size(SCREEN.size(), Sense::click()).1.clicked();
            });
        let card = egui::Area::new(Id::unique("card"))
            .order(Order::Foreground)
            .fixed_pos(pos2(300.0, 200.0))
            .show(ctx, |ui| {
                clicked.1 = ui.allocate_exact_size(vec2(200.0, 200.0), Sense::click()).1.clicked();
            });
        if fixed {
            keep_card_above_scrim(ctx, &scrim.response, &card.response);
        }
    })
            .drop_without_applying_deltas();
    clicked
}

fn click(ctx: &egui::Context, fixed: bool, pos: Pos2) -> (bool, bool) {
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(ctx, true, fixed, vec![Event::PointerMoved(pos)]);
    frame(ctx, true, fixed, vec![button(true)]);
    frame(ctx, true, fixed, vec![button(false)])
}

/// Open, dismiss through the scrim, reopen, then click the middle of the card.
fn click_card_after_reopen(fixed: bool) -> ((bool, bool), Option<LayerId>) {
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, true, fixed, vec![]);
    }
    assert_eq!(click(&ctx, fixed, pos2(20.0, 20.0)), (true, false));
    for _ in 0..3 {
        frame(&ctx, false, fixed, vec![]);
    }
    for _ in 0..3 {
        frame(&ctx, true, fixed, vec![]);
    }
    let top = ctx.layer_id_at(pos2(400.0, 300.0));
    (click(&ctx, fixed, pos2(400.0, 300.0)), top)
}

#[test]
fn card_takes_clicks_after_reopening_a_dialog_dismissed_through_its_scrim() {
    let (clicked, top) = click_card_after_reopen(true);
    assert_eq!(top, Some(LayerId::new(Order::Foreground, Id::unique("card"))));
    assert_eq!(clicked, (false, true));
}

/// Documents the egui behaviour the helper works around; if this fails, the helper can go.
#[test]
fn without_the_helper_the_scrim_covers_the_card() {
    let (clicked, _) = click_card_after_reopen(false);
    assert_eq!(clicked, (true, false));
}

/// Dialogs whose scrim and card share `Order::Foreground` must pin the card.
#[test]
fn same_order_dialogs_pin_their_card() {
    for (file, scrim) in [
        ("src/gui/modals.rs", "mention_profile_sheet_backdrop"),
        ("src/gui/modals.rs", "forward_share_modal_scrim"),
        ("src/gui/modals.rs", "hidden_pin_modal_scrim"),
        ("src/gui/release_updates.rs", "update_modal_backdrop"),
    ] {
        let text = std::fs::read_to_string(file).expect("read source").replace("\r\n", "\n");
        let rest = &text[text.find(scrim).unwrap_or_else(|| panic!("missing {scrim}"))..];
        let body = &rest[..rest.find("\n    }\n").expect("end of fn")];
        assert!(body.contains("keep_card_above_scrim("), "{scrim}: card is not pinned");
    }
}
