//! Custom toggle switches expose label, role and state to screen readers (P9b, U12).

use eframe::egui;
use egui::accesskit::{Role, Toggled};
use zalo_rust::gui::a11y_widgets::describe_switch;

fn switch_node(on: bool, label: &str) -> (Role, Option<String>, Option<Toggled>) {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut id = None;
    let mut out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        ctx.root_ui(|root| egui::CentralPanel::default().show(root, |ui| {
            let (_, resp) = ui.allocate_exact_size(egui::vec2(36.0, 20.0), egui::Sense::click());
            describe_switch(&resp, label, on);
            id = Some(egui::accesskit::NodeId(resp.id.value()));
        }));
    });
    out.textures_delta.clear();
    let tree = out
        .platform_output
        .accesskit_update
        .expect("accesskit is enabled");
    let node = tree
        .nodes
        .iter()
        .find(|(nid, _)| Some(*nid) == id)
        .map(|(_, n)| n.clone())
        .expect("switch node present");
    (node.role(), node.label().map(str::to_string), node.toggled())
}

#[test]
fn switch_is_a_named_checkbox_with_state() {
    let (role, name, toggled) = switch_node(true, "Phát âm thanh khi có tin nhắn mới");
    assert_eq!(role, Role::CheckBox);
    assert_eq!(name.as_deref(), Some("Phát âm thanh khi có tin nhắn mới"));
    assert_eq!(toggled, Some(Toggled::True));
    let (_, _, toggled) = switch_node(false, "Qua nhóm chung");
    assert_eq!(toggled, Some(Toggled::False));
}

/// Source pins: the shared switch announces itself and every caller passes a label.
#[test]
fn every_switch_call_passes_a_label() {
    let theme = std::fs::read_to_string("src/gui/theme.rs")
        .expect("read theme.rs")
        .replace("\r\n", "\n");
    let start = theme.find("fn render_toggle_switch(").expect("fn");
    let body: String = theme[start..].chars().take(900).collect();
    assert!(body.contains("label: &str"));
    assert!(body.contains("describe_switch("));
    for file in ["src/gui/modals.rs", "src/gui/app_lock_ui.rs"] {
        let src = std::fs::read_to_string(file)
            .expect("read source")
            .replace("\r\n", "\n");
        assert!(
            src.contains("render_toggle_switch("),
            "{file}: no switch found"
        );
        for (pos, _) in src.match_indices("render_toggle_switch(") {
            let call: String = src[pos..].chars().take(260).collect();
            let args = call.split(')').next().unwrap_or("");
            assert!(
                args.matches(',').count() >= 3,
                "{file}: switch without label: {args}"
            );
        }
    }
}
