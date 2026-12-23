//! What `TextEdit` does with the IME events egui-winit forwards when an input method commits,
//! with or without a preedit first.

use eframe::egui;
use egui::{Event, ImeEvent, Key, Modifiers};

/// Types each frame's events into a focused single-line `TextEdit` and returns its text.
fn typed(frames: Vec<Vec<Event>>) -> String {
    let ctx = egui::Context::default();
    let id = egui::Id::unique("field");
    let mut text = String::new();
    // The first frame only gives the field focus, so it sees the events of the next ones.
    for events in std::iter::once(Vec::new()).chain(frames) {
        let input = egui::RawInput {
            events,
            focused: true,
            ..Default::default()
        };
        ctx.run_pass(input, |ctx| {
            ctx.root_ui(|root| egui::CentralPanel::default().show(root, |ui| {
                ui.add(egui::TextEdit::singleline(&mut text).id(id))
                    .request_focus();
            }));
        })
            .drop_without_applying_deltas();
    }
    text
}

fn letters(s: &str) -> Vec<Vec<Event>> {
    s.chars()
        .map(|c| vec![Event::Text(c.to_string())])
        .collect()
}

fn backspace() -> Event {
    Event::Key {
        key: Key::Backspace,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn commit(text: &str) -> Event {
    Event::Ime(ImeEvent::Commit(text.to_string()))
}

fn preedit(text: &str) -> Event {
    Event::Ime(ImeEvent::Preedit {
        text: text.to_string(),
        active_range_chars: None,
    })
}

#[test]
fn commit_without_preedit_is_inserted() {
    // `thwr` in Telex with Ngó Sen: the letters arrive as keys, then Backspace and a commit
    // replace the vowel.
    let mut frames = letters("th");
    frames.push(vec![commit("ư")]);
    frames.push(vec![backspace()]);
    frames.push(vec![commit("ử")]);
    assert_eq!(typed(frames), "thử");
}

#[test]
fn commit_replaces_the_preedit() {
    let mut frames = letters("ch");
    frames.push(vec![preedit("u")]);
    frames.push(vec![preedit("ư")]);
    frames.push(vec![preedit(""), commit("ữ")]);
    assert_eq!(typed(frames), "chữ");
}
