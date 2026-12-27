//! GPUI frontend, built next to the egui one until it replaces it (docs/adr/0005-gpui-frontend.md).
//! It must look and behave like `src/gui`: sizes, colors and wording come from `ui_core`.

#[cfg(target_os = "macos")]
mod appkit;
pub mod bridge;
pub mod components;
pub mod files;
pub mod fonts;
pub mod launch;
mod main_window;
mod pictures;
mod scrolling;
pub mod shell;
mod shortcut_sheet;
pub mod shortcuts;
pub mod text;
pub mod theme;
mod title_bar;
pub mod toasts;
pub mod views;
#[cfg(windows)]
mod win32;
#[cfg(target_os = "linux")]
mod x11;

use std::rc::Rc;

use gpui::{App, Application, Platform};

/// Application on the platform backend of this operating system.
pub fn application() -> anyhow::Result<Application> {
    Ok(Application::with_platform(platform()?))
}

/// Whether there is a screen to open any window on.
fn has_screen() -> bool {
    let has = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    !cfg!(target_os = "linux") || has("WAYLAND_DISPLAY") || has("DISPLAY")
}

#[cfg(target_os = "linux")]
fn platform() -> anyhow::Result<Rc<dyn Platform>> {
    if !has_screen() {
        anyhow::bail!("không tìm thấy màn hình (thiếu WAYLAND_DISPLAY và DISPLAY)");
    }
    Ok(gpui_platform_linux::current_platform(false))
}

#[cfg(windows)]
fn platform() -> anyhow::Result<Rc<dyn Platform>> {
    Ok(Rc::new(gpui_platform_windows::WindowsPlatform::new(false)?))
}

#[cfg(target_os = "macos")]
fn platform() -> anyhow::Result<Rc<dyn Platform>> {
    Ok(Rc::new(gpui_platform_macos::MacPlatform::new(false)))
}

/// End the event loop. Safe while the application is still starting, when Linux ignores a plain quit.
pub fn quit_soon(cx: &App) {
    cx.spawn(async |cx| cx.update(|cx| cx.quit())).detach();
}

/// Set up the component library, the fonts, the shortcuts and `palette`. Call once, before opening a window.
pub fn init(palette: theme::Palette, font_choice: &str, cx: &mut App) -> anyhow::Result<()> {
    fonts::load(cx)?;
    gpui_component::init(cx);
    shortcuts::bind(cx);
    fonts::choose(font_choice, cx);
    theme::apply(palette, cx);
    Ok(())
}
