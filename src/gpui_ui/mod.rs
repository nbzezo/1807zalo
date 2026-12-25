//! GPUI frontend, built next to the egui one until it replaces it (docs/adr/0005-gpui-frontend.md).
//! It must look and behave like `src/gui`: sizes, colors and wording come from `ui_core`.

pub mod components;
pub mod fonts;
pub mod text;
pub mod theme;

use std::rc::Rc;

use gpui::{App, Application, Platform};

/// Application on the platform backend of this operating system.
pub fn application() -> Application {
    Application::with_platform(platform())
}

#[cfg(target_os = "linux")]
fn platform() -> Rc<dyn Platform> {
    gpui_platform_linux::current_platform(false)
}

#[cfg(windows)]
fn platform() -> Rc<dyn Platform> {
    match gpui_platform_windows::WindowsPlatform::new(false) {
        Ok(platform) => Rc::new(platform),
        Err(e) => {
            eprintln!("[gpui] cannot start the Windows platform: {e:#}");
            std::process::exit(1);
        }
    }
}

/// Set up the component library, the bundled fonts and the built-in palette. Call once, before
/// opening a window.
pub fn init(dark: bool, cx: &mut App) -> anyhow::Result<()> {
    gpui_component::init(cx);
    fonts::load(cx)?;
    theme::apply(theme::Palette::built_in(dark), cx);
    Ok(())
}
