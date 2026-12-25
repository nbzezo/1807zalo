//! Behavior of the GPUI main window, on GPUI's test platform: no display, no network.
#![cfg(feature = "gpui-tests")]

use std::time::Duration;

use gpui::{point, px, AppContext, Entity, Modifiers, TestAppContext, VisualTestContext};
use gpui_component::Root;
use zalo_rust::app_core::model::lock::LockModel;
use zalo_rust::app_core::model::stored_list::Account;
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_lock::AppLockConfig;
use zalo_rust::gpui_ui::bridge::event_channel;
use zalo_rust::gpui_ui::shell::{Shell, Start};
use zalo_rust::gpui_ui::shortcuts::{LOCK_KEYS, QUICK_SWITCH_KEYS, QUIT_KEYS, SHORTCUT_SHEET_KEYS};
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::gpui_ui::toasts::Toasts;
use zalo_rust::ui_core::navigation::CHEAT_SHEET;
use zalo_rust::ui_core::overlay::Overlay;
use zalo_rust::ui_core::toast::ToastKind;

fn open_shell(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| zalo_rust::gpui_ui::init(Palette::built_in(true), "", cx).unwrap());
    let mut shell = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let (_, source) = event_channel();
        let start = Start {
            settings: AppSettings::default(),
            account: Some(Account { uin: "1000000000001".into(), ..Account::default() }),
            lock: LockModel::new(AppLockConfig::default(), false, false, 0),
            expired: None,
            has_accounts: true,
        };
        let view = cx.new(|cx| Shell::new(start, source, window, cx));
        shell = Some(view.clone());
        Root::new(view, window, cx)
    });
    (shell.unwrap(), cx)
}

fn top(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<Overlay> {
    cx.read(|cx| shell.read(cx).top_overlay())
}

#[gpui::test]
fn the_shortcut_sheet_toggles_and_escape_closes_it(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    assert_eq!(top(&shell, cx), None);
    cx.simulate_keystrokes(SHORTCUT_SHEET_KEYS);
    assert_eq!(top(&shell, cx), Some(Overlay::ShortcutSheet));
    cx.simulate_keystrokes("escape");
    assert_eq!(top(&shell, cx), None);
    cx.simulate_keystrokes("escape");
    assert_eq!(top(&shell, cx), None, "with nothing open Escape does nothing");
    cx.simulate_keystrokes(SHORTCUT_SHEET_KEYS);
    cx.simulate_keystrokes(SHORTCUT_SHEET_KEYS);
    assert_eq!(top(&shell, cx), None);
}

#[gpui::test]
fn toasts_leave_after_their_time_and_errors_stay(cx: &mut TestAppContext) {
    let toasts = cx.new(|cx| Toasts::new(None, cx));
    let texts = |cx: &mut TestAppContext| cx.read(|cx| toasts.read(cx).texts().map(str::to_owned).collect::<Vec<_>>());
    toasts.update(cx, |toasts, cx| {
        toasts.push("Đã lưu ảnh", ToastKind::Info, cx);
        toasts.push("Không thể lưu", ToastKind::Error, cx);
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(texts(cx), ["Đã lưu ảnh", "Không thể lưu"]);
    for _ in 0..200 {
        cx.executor().advance_clock(Duration::from_millis(60));
        cx.run_until_parked();
    }
    assert_eq!(texts(cx), ["Không thể lưu"]);
}

#[gpui::test]
fn a_toast_stays_while_the_pointer_rests_on_it(cx: &mut TestAppContext) {
    cx.update(|cx| zalo_rust::gpui_ui::init(Palette::built_in(true), "", cx).unwrap());
    let (toasts, cx) = cx.add_window_view(|_, cx| Toasts::new(None, cx));
    let count = |cx: &mut VisualTestContext| cx.read(|cx| toasts.read(cx).texts().count());
    toasts.update(cx, |toasts, cx| toasts.push("Đã lưu ảnh", ToastKind::Info, cx));
    cx.run_until_parked();
    let width = cx.update(|window, _| window.viewport_size().width);
    cx.simulate_mouse_move(point(width - px(60.0), px(52.0)), None, Modifiers::none());
    let wait = |cx: &mut VisualTestContext| {
        for _ in 0..200 {
            cx.executor().advance_clock(Duration::from_millis(60));
            cx.run_until_parked();
        }
    };
    wait(cx);
    assert_eq!(count(cx), 1);
    cx.simulate_mouse_move(point(px(5.0), px(300.0)), None, Modifiers::none());
    wait(cx);
    assert_eq!(count(cx), 0);
}

#[test]
fn window_shortcuts_match_the_cheat_sheet() {
    for (keys, action) in [
        (QUIT_KEYS, "Thoát"),
        (LOCK_KEYS, "Khoá ứng dụng"),
        (SHORTCUT_SHEET_KEYS, "Bảng phím tắt"),
        (QUICK_SWITCH_KEYS, "Chuyển nhanh tới hội thoại"),
    ] {
        let shown = keys.replace("cmd", "ctrl").replace('-', "+");
        let listed = CHEAT_SHEET.iter().find(|shortcut| shortcut.action == action).unwrap();
        assert_eq!(listed.keys.to_lowercase(), shown);
    }
}
