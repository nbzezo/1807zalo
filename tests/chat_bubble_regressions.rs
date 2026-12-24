//! Chat bubble drawing, reaction picker and clipboard paste gate.

use std::collections::HashMap;

use eframe::egui::{self, Color32, Key, Pos2, Rect, Vec2};
use zalo_rust::chat::ChatMessage;
use zalo_rust::gui::test_api::*;
use zalo_rust::gui::{lucide, MORE_REACTIONS};

#[test]
fn doc_preview_card_shows_limit_error_and_opens_next_document() {
    let ctx = egui::Context::default();
    let palette = ThemePalette::dark();
    let msg = ChatMessage {
        id: "preview-message".to_string(),
        ..Default::default()
    };

    let render = |events, preview, error| {
        let mut action = None;
        let mut output = ctx.run_pass(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                ctx.root_ui(|root| egui::CentralPanel::default().show(root, |ui| {
                    action = render_doc_card(
                        ui,
                        &msg,
                        AttachmentKind::Word,
                        "example.docx",
                        Color32::WHITE,
                        &palette,
                        DocumentPreview {
                            preview,
                            preview_page: None,
                            preview_loading: false,
                            preview_error: error,
                            saved_path: None,
                            time_note: None,
                        },
                    );
                }));
            },
        );
        output.textures_delta.clear();
        (output, action)
    };
    let find_text = |output: &egui::FullOutput, text: &str| {
        output.shapes.iter().find_map(|clip| match &clip.shape {
            egui::Shape::Text(shape) if shape.galley.text() == text => {
                Some(shape.pos + shape.galley.rect.center().to_vec2())
            }
            _ => None,
        })
    };

    let (failed, _) = render(vec![], None, Some("File quá lớn để xem trước"));
    assert!(find_text(&failed, "Lỗi: File quá lớn để xem trước").is_some());

    let (ready, _) = render(vec![], Some("Hello"), None);
    assert!(find_text(&ready, "Hello").is_some());
    let button = find_text(&ready, "Xem đầy đủ").unwrap();
    let click = |pressed| egui::Event::PointerButton {
        pos: button,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let (_, action) = render(
        vec![egui::Event::PointerMoved(button), click(true), click(false)],
        Some("Hello"),
        None,
    );
    assert!(matches!(
        action,
        Some(BubbleAction::OpenDocViewer { msg_id, file_name })
            if msg_id == "preview-message" && file_name == "example.docx"
    ));
}

/// Draw a whole bubble for `msg`, returning its texts with their centres and the action.
fn draw_bubble(
    ctx: &egui::Context,
    msg: &ChatMessage,
    width: f32,
    saved_path: Option<&std::path::Path>,
    events: Vec<egui::Event>,
) -> (egui::FullOutput, Vec<(String, Pos2)>, Option<BubbleAction>) {
    let pal = ThemePalette::light();
    let (textures, failed) = (HashMap::new(), HashMap::new());
    let (mut loading, mut loading_maps, mut failed_maps) = Default::default();
    let mut action = None;
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 200.0))),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_pass(input, |ctx| {
        ctx.root_ui(|root| egui::CentralPanel::default().show(root, |ui| {
            action = render_chat_bubble(
                ui,
                ChatBubble {
                    msg,
                    prev_same_sender: false,
                    next_same_sender: false,
                    is_latest_outgoing: msg.is_outgoing,
                    is_group: false,
                    thread_name: "Lan",
                    sender_avatar: None,
                    pal: &pal,
                    sticker_textures: &textures,
                    loading_stickers: &mut loading,
                    failed_stickers: &failed,
                    map_cache: &mut MapCacheState {
                        textures: &textures,
                        loading: &mut loading_maps,
                        failed: &mut failed_maps,
                    },
                    emoji_textures: &textures,
                    idx: 0,
                    album: &[],
                    quoted_target: None,
                    vanish_remain: None,
                    pending_translate: false,
                    preview: None,
                    preview_page: None,
                    preview_loading: false,
                    preview_error: None,
                    saved_path,
                    md: MdOptions { enabled: true, zalo_bold: true },
                },
            );
        }));
    });
    output.textures_delta.clear();
    let texts = output
        .shapes
        .iter()
        .filter_map(|clip| match &clip.shape {
            egui::Shape::Text(t) => {
                Some((t.galley.text().to_string(), t.pos + t.galley.rect.center().to_vec2()))
            }
            _ => None,
        })
        .collect();
    (output, texts, action)
}

fn word_message(is_outgoing: bool) -> ChatMessage {
    ChatMessage {
        id: "word-1".to_string(),
        text: "[Tập tin] PLHĐ 02_1800_VCLASS.docx".to_string(),
        kind: zalo_rust::message_model::MessageKind::File,
        link_url: Some("https://cdn.example.com/plhd.docx".to_string()),
        link_title: Some("PLHĐ 02_1800_VCLASS.docx".to_string()),
        link_src: Some("Tập tin Zalo".to_string()),
        time: "14:03".to_string(),
        is_outgoing,
        ..Default::default()
    }
}

fn centre_of(texts: &[(String, Pos2)], suffix: &str) -> Pos2 {
    let found: Vec<Pos2> =
        texts.iter().filter(|(t, _)| t.ends_with(suffix)).map(|(_, p)| *p).collect();
    assert_eq!(found.len(), 1, "{suffix:?} drawn once, got {texts:?}");
    found[0]
}

fn text_message(text: &str, is_outgoing: bool, reactions: &[&str]) -> ChatMessage {
    ChatMessage {
        id: "text-1".to_string(),
        text: text.to_string(),
        time: "16:30".to_string(),
        is_outgoing,
        reactions: reactions.iter().map(|r| r.to_string()).collect(),
        ..Default::default()
    }
}

fn text_rect(output: &egui::FullOutput, wanted: &str) -> Rect {
    let found: Vec<Rect> = output
        .shapes
        .iter()
        .filter_map(|clip| match &clip.shape {
            egui::Shape::Text(t) if t.galley.text() == wanted => {
                Some(t.galley.rect.translate(t.pos.to_vec2()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 1, "{wanted:?} drawn once");
    found[0]
}

#[test]
fn time_shares_the_last_text_row_when_it_fits() {
    let ctx = egui::Context::default();
    build_fonts(&ctx, "", false);
    for outgoing in [false, true] {
        let time = if outgoing { "16:30 · Đã nhận" } else { "16:30" };
        for text in ["ok", "chạy reactive nhé", "Dòng một\nDòng hai"] {
            let msg = text_message(text, outgoing, &[]);
            let _ = draw_bubble(&ctx, &msg, 700.0, None, vec![]);
            let (output, _, _) = draw_bubble(&ctx, &msg, 700.0, None, vec![]);
            let last = text_rect(&output, text.lines().last().unwrap());
            let note = text_rect(&output, time);
            assert!((last.center().y - note.center().y).abs() < 4.0, "{text:?}: {last:?} {note:?}");
            assert!(note.left() >= last.right(), "{text:?}: {last:?} {note:?}");
        }
    }
}

#[test]
fn time_moves_below_a_full_last_row() {
    let ctx = egui::Context::default();
    build_fonts(&ctx, "", false);
    let mut below = 0;
    for words in 8..40 {
        let text = vec!["chạy"; words].join(" ");
        let msg = text_message(&text, false, &[]);
        let _ = draw_bubble(&ctx, &msg, 420.0, None, vec![]);
        let (output, _, _) = draw_bubble(&ctx, &msg, 420.0, None, vec![]);
        let note = text_rect(&output, "16:30");
        let body = output.shapes.iter().find_map(|clip| match &clip.shape {
            egui::Shape::Text(t) if t.galley.text() == text => Some(t),
            _ => None,
        });
        let body = body.expect("body drawn");
        let row = body.galley.rows.last().unwrap().rect().translate(body.pos.to_vec2());
        assert!(!row.shrink(1.0).intersects(note), "{words} words: {row:?} {note:?}");
        below += usize::from(note.top() >= row.bottom() - 1.0);
    }
    assert!(below > 0, "some last rows leave no room for the time");
}

#[test]
fn reactions_sit_on_the_bubble_edge_clear_of_the_time() {
    let ctx = egui::Context::default();
    build_fonts(&ctx, "", false);
    for outgoing in [false, true] {
        let time = if outgoing { "16:30 · Đã nhận" } else { "16:30" };
        let msg = text_message("chạy reactive nhé", outgoing, &["❤️", "👌"]);
        let _ = draw_bubble(&ctx, &msg, 700.0, None, vec![]);
        let (output, _, _) = draw_bubble(&ctx, &msg, 700.0, None, vec![]);
        let (note, total) = (text_rect(&output, time), text_rect(&output, "2"));
        assert!(total.top() >= note.bottom(), "{note:?} {total:?}");
        assert!(total.center().y - note.center().y < 28.0, "{note:?} {total:?}");
        let click = |pressed| egui::Event::PointerButton {
            pos: total.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let events = vec![egui::Event::PointerMoved(total.center()), click(true), click(false)];
        let (_, _, action) = draw_bubble(&ctx, &msg, 700.0, None, events);
        assert!(matches!(action, Some(BubbleAction::ShowReactions)));
    }
}

#[test]
fn hovering_the_heart_opens_a_picker_that_sends_the_chosen_reaction() {
    let ctx = egui::Context::default();
    build_fonts(&ctx, "", false);
    let msg = text_message("chạy reactive nhé", false, &[]);
    let frame = |events| draw_bubble(&ctx, &msg, 700.0, None, events);
    let move_to = |pos| {
        for _ in 0..3 {
            frame(vec![egui::Event::PointerMoved(pos)]);
        }
        frame(vec![])
    };
    let click = |pos| {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(pos), button(true), button(false)]).2
    };
    frame(vec![]);
    let (output, _, _) = frame(vec![]);
    let (output, texts, _) = move_to(text_rect(&output, "chạy reactive nhé").center());
    assert!(!texts.iter().any(|(t, _)| t == "👍"), "closed until the heart is hovered");

    let (output, texts, _) = move_to(text_rect(&output, "❤").center());
    assert!(texts.iter().any(|(t, _)| t == "👍"), "{texts:?}");
    assert!(!texts.iter().any(|(t, _)| t == "👌"), "{texts:?}");
    let plus = text_rect(&output, lucide::PLUS).center();
    let (_, texts, _) = move_to(plus);
    assert!(texts.iter().any(|(t, _)| t == "👍"), "stays open under the pointer");
    assert!(click(plus).is_none());
    let (output, texts, _) = move_to(plus);
    for (emoji, _) in MORE_REACTIONS {
        assert!(texts.iter().any(|(t, _)| t == emoji), "{emoji} missing");
    }
    let ok = text_rect(&output, "👌").center();
    move_to(ok);
    assert!(matches!(click(ok), Some(BubbleAction::React("👌"))));

    let (_, texts, _) = move_to(Pos2::new(690.0, 195.0));
    assert!(!texts.iter().any(|(t, _)| t == "👍"), "closed after choosing");
}

#[test]
fn picker_stays_on_screen_and_keeps_its_plus_button_in_place() {
    let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(420.0, 400.0));
    for y in [10.0, 100.0, 190.0, 300.0, 360.0] {
        for x in [8.0, 150.0, 290.0] {
            let bar = Rect::from_min_size(Pos2::new(x, y), Vec2::new(119.0, 28.0));
            let [closed, open] = [false, true].map(|e| ReactionPicker::place(bar, bounds, e));
            assert!(bounds.contains_rect(open.rect), "{bar:?} {:?}", open.rect);
            assert!(!open.rect.intersects(bar));
            assert_eq!(closed.quick_cell(6), open.quick_cell(6));
            assert!(open.rect.contains_rect(open.more_cell(MORE_REACTIONS.len() - 1)));
        }
    }
}

#[test]
fn file_card_keeps_four_buttons_and_time_on_their_rows() {
    let ctx = egui::Context::default();
    ThemePalette::light().apply_to_ctx_with_anim(&ctx, false, 1.0);
    build_fonts(&ctx, "", false);
    for outgoing in [false, true] {
        let msg = word_message(outgoing);
        let _ = draw_bubble(&ctx, &msg, 700.0, None, vec![]);
        let (_, texts, _) = draw_bubble(&ctx, &msg, 700.0, None, vec![]);
        let row = [" Mở", "Lưu về máy", "Xem trước", "Mở thư mục"].map(|b| centre_of(&texts, b));
        for pair in row.windows(2) {
            assert!((pair[0].y - pair[1].y).abs() < 1.0, "one button row: {texts:?}");
            assert!(pair[0].x < pair[1].x, "button order: {texts:?}");
        }
        let time = if outgoing { "14:03 · Đã nhận" } else { "14:03" };
        let kind = centre_of(&texts, "Tài liệu Word · DOCX");
        assert!((centre_of(&texts, time).y - kind.y).abs() < 2.0, "time beside the type: {texts:?}");
    }
}

#[test]
fn file_card_buttons_ask_where_to_save_and_reveal() {
    let ctx = egui::Context::default();
    build_fonts(&ctx, "", false);
    let msg = word_message(false);
    let saved = std::path::Path::new("D:/Hợp đồng/PLHĐ.docx");
    let _ = draw_bubble(&ctx, &msg, 700.0, Some(saved), vec![]);
    let (_, texts, _) = draw_bubble(&ctx, &msg, 700.0, Some(saved), vec![]);
    centre_of(&texts, "Đã lưu · D:/Hợp đồng");
    let click = |label: &str| {
        let pos = centre_of(&texts, label);
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let events = vec![egui::Event::PointerMoved(pos), button(true), button(false)];
        draw_bubble(&ctx, &msg, 700.0, Some(saved), events).2
    };
    assert!(matches!(
        click("Lưu về máy"),
        Some(BubbleAction::SaveFileAs { url, file_name })
            if url.ends_with("plhd.docx") && file_name == "PLHĐ 02_1800_VCLASS.docx"
    ));
    assert!(matches!(
        click("Mở thư mục"),
        Some(BubbleAction::RevealFile { is_media: false, .. })
    ));
}

#[test]
fn clipboard_paste_gate_deduplicates_win32_edge_then_egui_paste() {
    let mut gate = ClipboardPasteGate::default();
    assert!(gate.poll(true, 10.000, false, Some(true)));
    assert!(!gate.poll(true, 10.016, true, Some(true)));
    assert!(!gate.poll(true, 10.032, true, Some(false)));
}

#[test]
fn clipboard_paste_gate_deduplicates_egui_paste_then_win32_edge() {
    let mut gate = ClipboardPasteGate::default();
    assert!(gate.poll(true, 20.000, true, Some(false)));
    assert!(!gate.poll(true, 20.016, false, Some(true)));
    assert!(!gate.poll(true, 20.050, false, Some(true)));
}

#[test]
fn clipboard_paste_gate_allows_second_deliberate_paste_after_window() {
    let mut gate = ClipboardPasteGate::default();
    assert!(gate.poll(true, 30.000, false, Some(true)));
    assert!(!gate.poll(true, 30.016, true, Some(true)));
    assert!(!gate.poll(true, 30.100, false, Some(false)));
    assert!(gate.poll(true, 30.300, false, Some(true)));
}

#[test]
fn clipboard_paste_gate_resets_win32_edge_when_unfocused() {
    let mut gate = ClipboardPasteGate::default();
    assert!(gate.poll(true, 40.000, false, Some(true)));
    assert!(!gate.poll(false, 40.100, false, None));
    assert!(gate.poll(true, 40.400, false, Some(true)));
}

#[test]
fn clipboard_paste_ignores_key_repeat_events() {
    let ctx = egui::Context::default();
    let ctrl_v = |repeat| egui::Event::Key {
        key: Key::V,
        physical_key: Some(Key::V),
        pressed: true,
        repeat,
        modifiers: egui::Modifiers {
            ctrl: true,
            ..Default::default()
        },
    };
    let mut first = false;
    ctx.run_pass(
        egui::RawInput {
            focused: true,
            time: Some(50.0),
            events: vec![ctrl_v(false)],
            ..Default::default()
        },
        |ctx| {
            first = ctx.input(egui_paste_event_triggered);
        },
    )
        .drop_without_applying_deltas();
    assert!(first, "initial Ctrl+V press must trigger");

    let mut repeated = true;
    ctx.run_pass(
        egui::RawInput {
            focused: true,
            time: Some(50.4),
            events: vec![ctrl_v(true)],
            ..Default::default()
        },
        |ctx| {
            repeated = ctx.input(egui_paste_event_triggered);
        },
    )
        .drop_without_applying_deltas();
    assert!(!repeated, "OS key-repeat Ctrl+V must not re-trigger paste");
}

#[test]
fn clipboard_paste_triggers_on_macos_cmd_v() {
    let ctx = egui::Context::default();
    let cmd_v = egui::Event::Key {
        key: Key::V,
        physical_key: Some(Key::V),
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers {
            command: true,
            mac_cmd: true,
            ctrl: false,
            ..Default::default()
        },
    };
    let mut triggered = false;
    ctx.run_pass(
        egui::RawInput {
            focused: true,
            time: Some(60.0),
            events: vec![cmd_v],
            ..Default::default()
        },
        |ctx| {
            triggered = ctx.input(egui_paste_event_triggered);
        },
    )
        .drop_without_applying_deltas();
    assert!(triggered, "macOS Cmd+V press must trigger clipboard paste");
}

#[test]
fn classify_and_preview_doc_handles_size_suffixed_outgoing_titles() {
    let pdf_msg = ChatMessage {
        id: "pdf-1".to_string(),
        text: "[Tập tin] Flight Booking CTA Preference Test Report.pdf".to_string(),
        kind: zalo_rust::message_model::MessageKind::File,
        link_url: Some("https://cdn.example.com/flight.pdf".to_string()),
        link_title: Some("Flight Booking CTA Preference Test Report.pdf (183.1 KB)".to_string()),
        link_src: Some("Tập tin Zalo".to_string()),
        ..Default::default()
    };
    assert!(matches!(classify_attachment(&pdf_msg), Some(AttachmentKind::Pdf)));

    let ppt_msg = ChatMessage {
        id: "ppt-1".to_string(),
        text: "[Tập tin] 4B-Trees2.ppt".to_string(),
        kind: zalo_rust::message_model::MessageKind::File,
        link_url: Some("https://cdn.example.com/trees.ppt".to_string()),
        link_title: Some("4B-Trees2.ppt (1.4 MB)".to_string()),
        link_src: Some("Tập tin Zalo".to_string()),
        ..Default::default()
    };
    assert!(matches!(classify_attachment(&ppt_msg), Some(AttachmentKind::PowerPoint)));

    assert!(previewable_ext("Flight Booking CTA Preference Test Report.pdf"));
    assert!(previewable_ext("Flight Booking CTA Preference Test Report.pdf (183.1 KB)"));
    assert!(previewable_ext("4B-Trees2.ppt"));
    assert!(previewable_ext("4B-Trees2.ppt (1.4 MB)"));
    assert!(!previewable_ext("pdf"));

    let resolved_ppt = zalo_rust::chat::resolve_attachment_file_name(
        ppt_msg.link_title.as_deref(),
        &ppt_msg.text,
        ppt_msg.link_url.as_deref().unwrap_or_default(),
    );
    assert_eq!(resolved_ppt, "4B-Trees2.ppt");

    let ctx = egui::Context::default();
    let palette = ThemePalette::dark();
    let mut output = ctx.run_pass(egui::RawInput::default(), |ctx| {
        ctx.root_ui(|root| egui::CentralPanel::default().show(root, |ui| {
            let _ = render_doc_card(
                ui,
                &ppt_msg,
                classify_attachment(&ppt_msg).expect("classified ppt"),
                &resolved_ppt,
                Color32::WHITE,
                &palette,
                DocumentPreview {
                    preview: None,
                    preview_page: None,
                    preview_loading: false,
                    preview_error: None,
                    saved_path: None,
                    time_note: None,
                },
            );
        }));
    });
    output.textures_delta.clear();
    let texts: Vec<String> = output
        .shapes
        .iter()
        .filter_map(|clip| match &clip.shape {
            egui::Shape::Text(shape) => Some(shape.galley.text().to_string()),
            _ => None,
        })
        .collect();
    assert!(
        texts.iter().any(|t| t == "Bài thuyết trình PPT"),
        "expected PowerPoint subtitle, got {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.ends_with("Xem trước")),
        "expected Xem trước button, got {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("4 MB)")),
        "must not leak truncated size as extension, got {texts:?}"
    );
}
