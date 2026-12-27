//! F-T10b-5: the Scripts panel (editor, drafts, last run result) belongs to one conversation.
//! Opening another conversation keeps the shown panel under its own id and brings back the
//! other's, so a draft or a result never shows, saves or runs elsewhere. Pure state plus
//! source scans of the GUI wiring; no network, no store.

use zalo_rust::script_panel::{ScriptPanel, ScriptPanels, DEFAULT_TRIGGER};

fn editing(code: &str) -> ScriptPanel {
    ScriptPanel {
        tab: 1,
        editing_id: Some(7),
        name: "chào".into(),
        trigger: "keyword".into(),
        arg: "xin chào".into(),
        code: code.into(),
        ..ScriptPanel::default()
    }
}

#[test]
fn a_fresh_panel_is_the_list_with_the_default_trigger() {
    let fresh = ScriptPanel::default();
    assert_eq!((fresh.tab, fresh.editing_id, fresh.trigger.as_str()), (0, None, DEFAULT_TRIGGER));
    assert!(fresh.is_blank());
    assert!(!editing("x").is_blank());
}

#[test]
fn switching_keeps_each_conversation_its_own_editor() {
    let mut panels = ScriptPanels::default();
    let b = panels.switch("A", editing("mã của A"), "B");
    assert!(b.is_blank(), "B never sees A's editor");
    let mut b = b;
    b.code = "mã của B".into();
    b.tab = 1;
    let a = panels.switch("B", b, "A");
    assert_eq!(a, editing("mã của A"), "A's editor comes back untouched");
    let b = panels.switch("A", a, "B");
    assert_eq!(b.code, "mã của B");
}

#[test]
fn a_blank_panel_is_not_kept_and_the_same_conversation_is_not_swapped_out() {
    let mut panels = ScriptPanels::default();
    let _ = panels.switch("A", ScriptPanel::default(), "B");
    assert!(panels.get("A").is_none());
    let _ = panels.switch("", editing("x"), "B");
    assert!(panels.get("").is_none(), "no panel kept for no conversation");
}

#[test]
fn a_result_for_a_hidden_conversation_waits_for_it() {
    let mut panels = ScriptPanels::default();
    panels.set_output("A", "kết quả A".into());
    let shown_b = ScriptPanel { output: "kết quả B".into(), ..Default::default() };
    let a = panels.switch("B", shown_b, "A");
    assert_eq!(a.output, "kết quả A");
    let b = panels.switch("A", a, "B");
    assert_eq!(b.output, "kết quả B", "each result stays with its conversation");
}

#[test]
fn saving_closes_only_that_conversations_editor() {
    let mut panels = ScriptPanels::default();
    let _ = panels.switch("A", editing("x"), "B");
    let stored = |code: &str| Some(["chào".into(), "keyword".into(), "xin chào".into(), code.into()]);
    panels.close_editor("A", stored("w"));
    let a = panels.get("A").unwrap();
    assert_eq!((a.tab, a.editing_id, a.code.as_str()), (0, Some(7), "x"), "typed after saving: still unsaved");
    panels.close_editor("A", stored("x"));
    assert!(panels.get("A").unwrap().is_blank(), "nothing is left to lose");
    panels.forget("A");
    assert!(panels.get("A").is_none());
    let _ = panels.switch("A", editing("y"), "B");
    panels.clear();
    assert!(panels.get("A").is_none());
}

fn src(rel: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap()
        .replace("\r\n", "\n")
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
    let a = s.find(start).unwrap_or_else(|| panic!("missing {start}"));
    let b = s[a + start.len()..]
        .find(end)
        .map(|b| a + start.len() + b)
        .unwrap_or_else(|| panic!("missing {end}"));
    &s[a..b]
}

#[test]
fn gui_binds_the_panel_to_the_shown_conversation() {
    let ws = src("src/gui/workspace.rs");
    let tab = between(&ws, "    fn render_script_tab(", "ui.horizontal(");
    assert!(tab.contains("self.acct.workspace.scripts.show(thread_id);"), "the panel is bound before anything is drawn");
    let gui = src("src/gui.rs");
    let run = between(&gui, "GuiEvent::ThreadScriptRunResult { origin, tried }", "GuiEvent::SystemWakeDetected");
    assert!(run.contains("scripts.ran(&tried.thread_id, tried.output, tried.logs, threads);"), "{run}");
}
