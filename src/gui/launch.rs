//! Opens the main window and runs the egui app until it closes.

use super::*;
use crate::single_instance::InstanceGuard;

/// `instance` is borrowed so its lock outlives the window.
pub fn run(session: Session, dev_mode: bool, instance: Option<&mut InstanceGuard>) -> anyhow::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id("1807zalo")
        .with_decorations(false)
        .with_inner_size([1020.0, 700.0])
        .with_min_inner_size([480.0, 360.0])
        .with_title("1807zalo");
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let res = eframe::run_native(
        "1807zalo",
        native_options,
        Box::new(move |cc| {
            if let Some(guard) = instance {
                let ctx = cc.egui_ctx.clone();
                guard.spawn_show_listener(move || show_main_window(&ctx));
            }
            Ok(Box::new(ZaloGuiApp::new(
                cc,
                session,
                dev_mode,
                Vec::new(),
            )))
        }),
    )
    .map_err(|e| anyhow::anyhow!("Không thể khởi chạy GUI: {e}"));
    if let Err(ref e) = res {
        use std::io::Write;
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("crash.log")
        {
            let _ = writeln!(f, "[{ts}] EFRAME_EXIT_ERR: {e}");
        }
    }
    res
}
