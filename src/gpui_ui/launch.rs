//! Opens the main window and runs the GPUI app until it closes.

use std::cell::Cell;
use std::rc::Rc;

use anyhow::anyhow;
use gpui::{
    px, size, App, AppContext, Bounds, Decorations, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions,
};
use gpui_component::Root;

use super::shell::{declared, is_dark, Shell, Start};
use super::{bridge, main_window, theme};
use crate::account_manager::{has_any_saved_credentials, set_active_uin};
use crate::app_core::events::GuiEvent;
use crate::app_core::exit;
use crate::app_core::model::lock::LockModel;
use crate::app_core::model::login::{is_signed_in, send_request_qr};
use crate::app_core::model::stored_list::Account;
use crate::app_core::settings::AppSettings;
use crate::app_core::worker::spawn_list_worker;
use crate::logger;
use crate::login::unix_now;
use crate::session::{Session, PROXY_BLOCKED_NOTICE};
use crate::single_instance::InstanceGuard;

const APP_NAME: &str = "1807zalo";
/// Size the main window opens with, and the smallest one it takes.
const SIZE: (f32, f32) = (1020.0, 700.0);
const LEAST_SIZE: (f32, f32) = (480.0, 360.0);
/// Room for the shadow that a Linux window draws itself, on both sides together.
const SHADOWS: f32 = if cfg!(target_os = "linux") { 40.0 } else { 0.0 };

/// `instance` brings this window to the front when the app is launched a second time.
pub fn run(session: Session, instance: Option<&mut InstanceGuard>) -> anyhow::Result<()> {
    let again = main_window::Again::default();
    let result = run_window(session, instance, again.clone());
    finish(&again, result)
}

/// Last steps once the windows are gone.
fn finish(again: &main_window::Again, result: anyhow::Result<()>) -> anyhow::Result<()> {
    #[cfg(windows)]
    crate::app_core::worker::settle_app_settings();
    exit::settle_writes();
    if let Some(program) = again.take() {
        exit::relaunch(program.as_deref());
    }
    result.map_err(|e| {
        logger::append_crash_log(&format!("GPUI_EXIT_ERR: {e:#}\n"));
        if cfg!(feature = "ui-egui") && super::has_screen() {
            open_former_window();
        }
        anyhow!("Không thể khởi chạy GUI: {e:#}")
    })
}

/// The new window cannot open here, for example without a graphics driver for it: tell the user and
/// open the former one.
fn open_former_window() {
    exit::warn(
        "Chưa mở được giao diện mới",
        "1807zalo sẽ mở bằng giao diện cũ. Muốn luôn dùng giao diện cũ, thêm --egui khi mở.",
    );
    if let Err(e) = crate::single_instance::relaunch_in_former_window() {
        logger::log_error("gui::former_window", &e.to_string());
    }
}

fn run_window(session: Session, instance: Option<&mut InstanceGuard>, again: main_window::Again) -> anyhow::Result<()> {
    let wake = main_window::listen(instance);
    let failure = Rc::new(Cell::new(None));
    let failed = failure.clone();
    super::application()?.run(move |cx| {
        #[cfg(target_os = "macos")]
        finish_on_quit(again.clone(), failed.clone(), cx);
        if let Err(e) = start(session, wake, again, failed.clone(), cx) {
            failed.set(Some(e));
            super::quit_soon(cx);
        }
    });
    failure.take().map_or(Ok(()), Err)
}

/// macOS ends the process when the app quits, so that nothing after [`run_window`] is reached.
#[cfg(target_os = "macos")]
fn finish_on_quit(again: main_window::Again, failed: Rc<Cell<Option<anyhow::Error>>>, cx: &App) {
    cx.on_app_quit(move |_| {
        let (again, failed) = (again.clone(), failed.clone());
        async move {
            if let Err(e) = finish(&again, failed.take().map_or(Ok(()), Err)) {
                eprintln!("{e:#}");
            }
        }
    })
    .detach();
}

fn start(
    mut session: Session,
    wake: main_window::Wake,
    again: main_window::Again,
    failed: Rc<Cell<Option<anyhow::Error>>>,
    cx: &mut App,
) -> anyhow::Result<()> {
    let mut settings = AppSettings::load();
    let dark = is_dark(&settings, declared(cx.window_appearance()));
    super::init(settings.palette(dark).convert(), &settings.font_family, cx)?;
    theme::set_zoom(settings.normalized_font_scale(), cx);

    main_window::init(wake, again, cx);
    #[cfg(target_os = "macos")]
    super::appkit::set_menu(cx);
    crate::updater::remove_previous();
    crate::storage_manager::prune_cache_in_background();

    let with_shadow = size(px(SIZE.0 + SHADOWS), px(SIZE.1 + SHADOWS));
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(APP_NAME.into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, with_shadow, cx))),
        window_min_size: Some(size(px(LEAST_SIZE.0 + SHADOWS), px(LEAST_SIZE.1 + SHADOWS))),
        app_id: Some(APP_NAME.into()),
        app_owns_titlebar_drag: true,
        ..WindowOptions::default()
    };
    settings.share_proxy_with(&mut session);
    settings.apply_to_process();
    let account = session.login.as_ref().filter(|_| is_signed_in(&session)).map(Account::from);
    let expired = session.login.as_ref().filter(|_| account.is_none()).map(|login| login.uin.clone());
    let known_account = session.login.as_ref().map_or("", |login| login.uin.as_str());
    settings.switch_account_preferences(None, known_account, unix_now());
    set_active_uin(known_account);
    let has_accounts = has_any_saved_credentials();
    let lock = LockModel::load(has_accounts, unix_now());
    let (events, source) = bridge::event_channel();
    let signed_in = account.is_some();
    let start = Start { settings, account, expired, lock, has_accounts };
    if session.proxy_blocked() {
        let _ = events.send(GuiEvent::ProxyUpdated(Err(PROXY_BLOCKED_NOTICE.to_owned())));
    }
    spawn_list_worker(session, events);
    if !signed_in {
        send_request_qr();
    }
    let opened = cx.open_window(options, move |window, cx| {
        #[cfg(target_os = "macos")]
        window.set_native_titlebar_visibility(false);
        if SHADOWS > 0.0 && matches!(window.window_decorations(), Decorations::Server) {
            window.resize(size(px(SIZE.0), px(SIZE.1)));
        }
        let shell = cx.new(|cx| Shell::new(start, source, window, cx));
        main_window::attach(shell.downgrade(), window, cx);
        shell.update(cx, |shell, cx| shell.opened(cx));
        #[cfg(target_os = "linux")]
        ask_desktop(&shell, window, cx);
        cx.new(|cx| Root::new(shell, window, cx))
    });
    let main = Rc::new(Cell::new(None));
    let known = main.clone();
    cx.spawn(async move |cx| match opened.await {
        Ok(window) => known.set(Some(window.window_id())),
        Err(e) => {
            failed.set(Some(e));
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
    cx.on_window_closed(move |cx, id| {
        if main.get().is_some_and(|main| main != id) {
            return;
        }
        if !main_window::is_quitting(cx) {
            logger::append_crash_log("UNEXPECTED_EXIT: the main window was closed from outside\n");
        }
        cx.quit();
    })
    .detach();
    Ok(())
}

/// Find out whether the desktop declares light or dark, which GPUI does not tell.
#[cfg(target_os = "linux")]
fn ask_desktop(shell: &gpui::Entity<Shell>, window: &gpui::Window, cx: &App) {
    let shell = shell.downgrade();
    let asked = cx.background_spawn(async { declares_color_scheme() });
    let told = window.spawn(cx, async move |cx| {
        if asked.await {
            let _ = shell.update_in(cx, |shell, window, cx| shell.system_answers(window, cx));
        }
    });
    told.detach();
}

/// Whether the desktop answers which colors it prefers. Waits for the answer.
#[cfg(target_os = "linux")]
fn declares_color_scheme() -> bool {
    let mut ask = std::process::Command::new("gdbus");
    ask.args(["call", "--session", "--timeout", "5", "--dest", "org.freedesktop.portal.Desktop"]);
    ask.args(["--object-path", "/org/freedesktop/portal/desktop"]);
    ask.args(["--method", "org.freedesktop.portal.Settings.Read", "org.freedesktop.appearance", "color-scheme"]);
    ask.output().is_ok_and(|answer| answer.status.success())
}
