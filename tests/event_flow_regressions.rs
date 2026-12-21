//! P8: `handle_events` hands each event to `handle_gui_event`, which reports how the drain loop
//! goes on. These pin the Windows-only exits the split first got wrong (`cfg(windows)` code is not
//! compiled on Linux, so only the Windows CI build would have caught them).

fn read_src(rel: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap_or_else(|e| panic!("read {rel}: {e}"))
        .replace("\r\n", "\n")
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
    let a = s.find(start).unwrap_or_else(|| panic!("missing {start}"));
    let b = s[a + start.len()..].find(end).map(|b| a + start.len() + b).unwrap_or_else(|| panic!("missing {end}"));
    &s[a..b]
}

#[test]
fn windows_quit_flush_stops_the_drain_but_still_records_the_frame() {
    let gui = read_src("src/gui.rs");
    let flushed = between(&gui, "GuiEvent::SettingsFlushed => {", "\n            }");
    assert!(flushed.contains("self.finish_windows_quit(ctx);\n                return EventFlow::Stop;"), "{flushed}");
    let drain = between(&gui, "    fn handle_events(&mut self", "\n    }\n");
    let dispatch = between(drain, "match self.handle_gui_event(ctx, event, delivery) {", "\n            }");
    assert!(dispatch.contains("EventFlow::Stop => break,"), "Stop leaves the loop like the old `break`");
    assert!(dispatch.contains("EventFlow::Exit => return,"), "Exit skips the counters like the old `return`");
    let after_loop = &drain[drain.rfind("        }\n        if let Some(started) = merge_started {").expect("loop end")..];
    assert!(after_loop.contains("self.frame_log.counter(\"events\", handled);"), "a stopped drain still records its counters");
}

#[test]
fn tray_parked_reaction_alert_skips_the_banners() {
    let gui = read_src("src/gui.rs");
    let reactions = between(&gui, "    fn apply_reaction_events(", "\n    }\n");
    let parked = between(reactions, "if self.is_parked_in_windows_tray() {", "\n            }");
    assert!(parked.contains("self.notify_windows_tray_with_body(\"Bạn có lượt bày tỏ cảm xúc mới\");\n                return;"), "{parked}");
    let arm = between(&gui, "GuiEvent::ReactionEventsReceived(events) => {", "\n            }");
    assert!(arm.trim_end().ends_with("self.apply_reaction_events(ctx, events);"), "the call is the whole arm, so `return` ends only this event");
}

