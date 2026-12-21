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
        output: String::new(),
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
    panels.close_editor("A");
    let a = panels.get("A").unwrap();
    assert_eq!((a.tab, a.editing_id), (0, None));
    assert_eq!(a.code, "x", "the draft text itself is kept");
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
    assert!(tab.contains("self.bind_script_panel(&tid);"), "the panel is bound before anything is drawn");
    let gui = src("src/gui.rs");
    let bind = between(&gui, "    pub(super) fn bind_script_panel(", "\n    }\n");
    for field in ["script_tab", "script_editing_id", "script_name_draft", "script_trigger_draft", "script_arg_draft", "script_code_draft", "script_output"] {
        assert!(bind.contains(&format!("self.acct.workspace.{field} = next.")), "{field} restored from the conversation's panel");
    }
    let run = between(&gui, "GuiEvent::ThreadScriptRunResult {\n                origin: _,", "GuiEvent::SystemWakeDetected");
    assert!(run.contains("if thread_id == self.acct.workspace.script_editor_thread {\n                    self.acct.workspace.script_output = output;"));
    assert!(run.contains("self.acct.workspace.script_panels.set_output(&thread_id, output);"), "a hidden conversation's result waits for it");
    let saved = between(&gui, "GuiEvent::ThreadScriptSaved {\n                thread_id,", "GuiEvent::InChatDbSearchDone");
    assert!(saved.contains("self.acct.workspace.script_panels.close_editor(&thread_id);"), "saving elsewhere never closes the shown editor");
}
