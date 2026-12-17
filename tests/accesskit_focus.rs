//! Focus handed to a widget that is not painted yet must not crash screen-reader users.

use eframe::egui;

fn update(
    ctx: &egui::Context,
    ui: impl FnMut(&egui::Context),
) -> Option<egui::accesskit::TreeUpdate> {
    ctx.run(egui::RawInput::default(), ui)
        .platform_output
        .accesskit_update
}

#[test]
fn focus_on_an_unpainted_widget_falls_back_to_the_root() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let missing = egui::Id::new("opener behind a closing popup");
    let mut tree = update(&ctx, |ctx| {
        ctx.memory_mut(|memory| memory.request_focus(missing));
    })
    .expect("accesskit is enabled");
    assert!(!tree.nodes.iter().any(|(id, _)| *id == tree.focus));

    egui_winit::keep_focus_in_tree(&mut tree);

    assert_eq!(Some(tree.focus), tree.tree.as_ref().map(|tree| tree.root));
    assert!(tree.nodes.iter().any(|(id, _)| *id == tree.focus));
}

#[test]
fn focus_on_a_painted_widget_is_kept() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut painted = None;
    let mut tree = update(&ctx, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let button = ui.button("Xem ảnh lớn");
            button.request_focus();
            painted = Some(egui::accesskit::NodeId(button.id.value()));
        });
    })
    .expect("accesskit is enabled");

    egui_winit::keep_focus_in_tree(&mut tree);

    assert_eq!(Some(tree.focus), painted);
}
