//! Opens the main window and runs the GPUI app until it closes.

use std::cell::Cell;
use std::rc::Rc;

use anyhow::anyhow;
use gpui::{px, size, App, AppContext, Bounds, SharedString, WindowBounds, WindowOptions};
use gpui_component::Root;

use super::shell::{is_dark, Shell};
use super::{bridge, theme};
use crate::app_core::settings::AppSettings;
use crate::logger;

const APP_NAME: &str = "1807zalo";

pub fn run() -> anyhow::Result<()> {
    run_window().map_err(|e| {
        logger::append_crash_log(&format!("GPUI_EXIT_ERR: {e:#}\n"));
        anyhow!("Không thể khởi chạy GUI: {e:#}")
    })
}

fn run_window() -> anyhow::Result<()> {
    let failure = Rc::new(Cell::new(None));
    let failed = failure.clone();
    super::application()?.run(move |cx| {
        if let Err(e) = start(failed.clone(), cx) {
            failed.set(Some(e));
            super::quit_soon(cx);
        }
    });
    failure.take().map_or(Ok(()), Err)
}

fn start(failed: Rc<Cell<Option<anyhow::Error>>>, cx: &mut App) -> anyhow::Result<()> {
    let settings = AppSettings::load();
    let dark = is_dark(&settings, cx.window_appearance());
    super::init(settings.palette(dark).convert(), &settings.font_family, cx)?;
    theme::set_zoom(settings.normalized_font_scale(), cx);

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1020.0), px(700.0)), cx))),
        window_min_size: Some(size(px(480.0), px(360.0))),
        app_id: Some(APP_NAME.into()),
        ..WindowOptions::default()
    };
    let (_, events) = bridge::event_channel();
    let opened = cx.open_window(options, move |window, cx| {
        window.set_window_title(&SharedString::from(APP_NAME));
        let shell = cx.new(|cx| Shell::new(settings, events, window, cx));
        cx.new(|cx| Root::new(shell, window, cx))
    });
    cx.spawn(async move |cx| {
        if let Err(e) = opened.await {
            failed.set(Some(e));
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
    cx.on_window_closed(|cx, _| cx.quit()).detach();
    Ok(())
}
