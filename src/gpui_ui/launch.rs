//! Opens the main window and runs the GPUI app until it closes.

use std::cell::Cell;
use std::rc::Rc;

use anyhow::anyhow;
use gpui::{px, size, App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions};
use gpui_component::Root;

use super::shell::{is_dark, Shell};
use super::{bridge, main_window, theme};
use crate::app_core::exit;
use crate::app_core::settings::AppSettings;
use crate::logger;
use crate::single_instance::InstanceGuard;

const APP_NAME: &str = "1807zalo";

/// `instance` brings this window to the front when the app is launched a second time.
pub fn run(instance: Option<&mut InstanceGuard>) -> anyhow::Result<()> {
    let result = run_window(instance);
    exit::settle_writes();
    result.map_err(|e| {
        logger::append_crash_log(&format!("GPUI_EXIT_ERR: {e:#}\n"));
        anyhow!("Không thể khởi chạy GUI: {e:#}")
    })
}

fn run_window(instance: Option<&mut InstanceGuard>) -> anyhow::Result<()> {
    let wake = main_window::listen(instance);
    let failure = Rc::new(Cell::new(None));
    let failed = failure.clone();
    super::application()?.run(move |cx| {
        if let Err(e) = start(wake, failed.clone(), cx) {
            failed.set(Some(e));
            super::quit_soon(cx);
        }
    });
    failure.take().map_or(Ok(()), Err)
}

fn start(wake: main_window::Wake, failed: Rc<Cell<Option<anyhow::Error>>>, cx: &mut App) -> anyhow::Result<()> {
    let settings = AppSettings::load();
    let dark = is_dark(&settings, cx.window_appearance());
    super::init(settings.palette(dark).convert(), &settings.font_family, cx)?;
    theme::set_zoom(settings.normalized_font_scale(), cx);

    main_window::init(wake, cx);

    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(APP_NAME.into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1020.0), px(700.0)), cx))),
        window_min_size: Some(size(px(480.0), px(360.0))),
        app_id: Some(APP_NAME.into()),
        ..WindowOptions::default()
    };
    let (_, events) = bridge::event_channel();
    let opened = cx.open_window(options, move |window, cx| {
        let shell = cx.new(|cx| Shell::new(settings, events, window, cx));
        main_window::attach(shell.downgrade(), window, cx);
        cx.new(|cx| Root::new(shell, window, cx))
    });
    cx.spawn(async move |cx| {
        if let Err(e) = opened.await {
            failed.set(Some(e));
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
    cx.on_window_closed(|cx, _| {
        if !main_window::is_quitting(cx) {
            logger::append_crash_log("UNEXPECTED_EXIT: the main window was closed from outside\n");
        }
        cx.quit();
    })
    .detach();
    Ok(())
}
