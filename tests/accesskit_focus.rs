//! Focus handed to a widget that is not painted yet must not crash screen-reader users.

use eframe::egui;

fn update(
    ctx: &egui::Context,
    ui: impl FnMut(&egui::Context),
) -> Option<egui::accesskit::TreeUpdate> {
    let mut output = ctx.run_pass(egui::RawInput::default(), ui);
    output.textures_delta.clear();
    output.platform_output.accesskit_update
}

#[test]
fn focus_on_an_unpainted_widget_falls_back_to_the_root() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let missing = egui::Id::unique("opener behind a closing popup");
    let tree = update(&ctx, |ctx| {
        ctx.memory_mut(|memory| memory.request_focus(missing));
    })
    .expect("accesskit is enabled");

    assert_eq!(Some(tree.focus), tree.tree.as_ref().map(|tree| tree.root));
    assert!(tree.nodes.iter().any(|(id, _)| *id == tree.focus));
}

#[test]
fn focus_on_a_painted_widget_is_kept() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut painted = None;
    let tree = update(&ctx, |ctx| {
        ctx.root_ui(|root| {
            egui::CentralPanel::default().show(root, |ui| {
                let button = ui.button("Xem ảnh lớn");
                button.request_focus();
                painted = Some(button.id.accesskit_id());
            })
        });
    })
    .expect("accesskit is enabled");

    assert_eq!(Some(tree.focus), painted);
}
