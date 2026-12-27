//! News of releases in the GPUI frontend: the page of the settings, the button in the title bar, the
//! strip and the windows. Nothing is downloaded: the worker is the receiving end of a channel.
#![cfg(feature = "gpui-tests")]

#[path = "support/gpui_app.rs"]
mod gpui_app;

use gpui::TestAppContext;
use gpui_app::{incoming, open, worker, App, UIN};
use zalo_rust::account_manager::{account_epoch, AccountStamp};
use zalo_rust::app_core::events::{GuiEvent, UpdateCheckResult};
use zalo_rust::app_core::model::updates::{Updates, CALL_FIRST, VERSION};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::ui_core::settings_search::SettingsTab;

const BUTTON: &str = "Cập nhật mới v99.0.0";
const STRIP: &str = "⬇ Cập nhật v99.0.0";

fn release(has_update: bool) -> UpdateCheckResult {
    UpdateCheckResult {
        current_version: VERSION.into(),
        latest_version: if has_update { "99.0.0".into() } else { VERSION.into() },
        has_update,
        release_title: String::new(),
        release_notes: "### Mới\n- **Hội thoại**: nhanh hơn".into(),
        html_url: "https://example.com/ban-moi".into(),
        download_url: Some("https://example.com/ban-moi.zip".into()),
        asset_name: Some("ban-moi.zip".into()),
        asset_size: 10 * 1024 * 1024,
        expected_sha256: Some("0".repeat(64)),
        published_at: "01/01/2027".into(),
    }
}

fn found(silent: bool) -> GuiEvent {
    GuiEvent::UpdateCheckFinished { result: Ok(release(true)), silent }
}

fn start(cx: &mut TestAppContext) -> App<'_> {
    open(worker(), AppSettings::default(), vec![incoming("1001")], cx)
}

fn updates<R>(app: &App, look: impl FnOnce(&Updates) -> R) -> R {
    app.cx.read(|cx| look(app.shell.read(cx).updates().read(cx)))
}

fn installs(command: WorkerCmd) -> Option<(String, Option<String>)> {
    match command {
        WorkerCmd::DownloadAndApplyUpdate { target_version, expected_sha256, .. } => {
            Some((target_version, expected_sha256))
        }
        _ => None,
    }
}

fn checks(command: WorkerCmd) -> Option<bool> {
    match command {
        WorkerCmd::CheckForUpdates { silent } => Some(silent),
        _ => None,
    }
}

#[gpui::test]
fn a_new_release_opens_its_window_and_is_installed_once(cx: &mut TestAppContext) {
    let mut app = start(cx);
    assert!(!app.shows(BUTTON) && !app.shows(STRIP));
    app.tell(found(true));
    assert!(app.shows("Cập nhật ngay") && app.shows(BUTTON) && app.shows(STRIP));
    app.press("Cập nhật ngay");
    app.press("Cập nhật ngay");
    assert_eq!(app.sent(installs), [("99.0.0".to_owned(), Some("0".repeat(64)))]);

    app.tell(GuiEvent::UpdateDownloadProgress { downloaded: 25, total: 100 });
    assert!(app.shows("Đang cập nhật 25%"), "the title bar follows");
    app.key("escape");
    app.press("Để sau");
    assert!(updates(&app, |updates| updates.open), "the window stays while the file comes");
    app.tell(GuiEvent::UpdateDownloadStatus { downloading: false, message: "Lỗi: tệp không khớp".into() });
    assert!(updates(&app, |updates| updates.failure() == Some("Lỗi: tệp không khớp")));
    app.press("Để sau");
    assert!(!app.shows("Cập nhật ngay") && app.shows(BUTTON));
}

#[gpui::test]
fn a_release_without_a_checksum_is_not_installed_from_its_window(cx: &mut TestAppContext) {
    let mut app = start(cx);
    let result = Ok(UpdateCheckResult { expected_sha256: None, ..release(true) });
    app.tell(GuiEvent::UpdateCheckFinished { result, silent: false });
    app.press("Cập nhật ngay");
    assert!(app.sent(installs).is_empty());
}

#[gpui::test]
fn the_window_waits_until_nobody_types(cx: &mut TestAppContext) {
    let mut app = start(cx);
    app.cx.simulate_click(gpui::point(gpui::px(800.0), gpui::px(790.0)), gpui::Modifiers::none());
    app.type_text("Đang viết");
    app.tell(found(true));
    assert!(app.shows(BUTTON) && !app.shows("Cập nhật ngay"));
    app.type_text(" tiếp");
    assert!(!app.shows("Cập nhật ngay"), "nothing takes the keys away");
    app.press(BUTTON);
    assert!(app.shows("Cập nhật ngay"), "asked for");
}

#[gpui::test]
fn a_skipped_release_is_not_offered_again(cx: &mut TestAppContext) {
    let mut app = start(cx);
    app.tell(found(true));
    app.press("Bỏ qua bản này");
    assert!(!app.shows(STRIP) && !app.shows("Cập nhật ngay"));
    app.tell(found(true));
    assert!(!app.shows(STRIP) && !app.shows("Cập nhật ngay"));
    app.press(BUTTON);
    assert!(app.shows("Cập nhật ngay"), "still there for who asks");
}

#[gpui::test]
fn the_strip_is_hidden_until_asked_for(cx: &mut TestAppContext) {
    let mut app = start(cx);
    app.tell(found(true));
    app.key("escape");
    assert!(!app.shows("Cập nhật ngay") && app.shows(STRIP));
    app.press("Đóng thông báo");
    app.press("Ẩn thanh thông báo cập nhật");
    assert!(!app.shows(STRIP));
    app.press(BUTTON);
    app.key("escape");
    app.press(STRIP);
    assert_eq!(app.sent(installs).len(), 1);
    assert!(app.shows("Để sau"), "the window tells how far it is");
}

#[gpui::test]
fn the_page_looks_for_a_release_and_installs_it(cx: &mut TestAppContext) {
    let mut app = start(cx);
    app.settings(SettingsTab::Update);
    app.sent(checks);
    app.press("Kiểm tra cập nhật");
    assert_eq!(app.sent(checks), [false]);
    assert!(app.shows("Đang kiểm tra…"));
    app.press("Đang kiểm tra…");
    assert!(app.sent(checks).is_empty(), "once at a time");
    app.tell(GuiEvent::UpdateCheckFinished { result: Err("mất mạng".into()), silent: false });
    assert_eq!(app.toasts(), ["Không kiểm tra được cập nhật: mất mạng"]);
    app.tell(GuiEvent::UpdateCheckFinished { result: Ok(release(false)), silent: false });
    assert!(app.shows("Kiểm tra cập nhật") && !app.shows(BUTTON));
    app.press("Đóng");

    app.press("Nhận bản cập nhật thử nghiệm");
    assert_eq!(app.sent(checks), [true], "the other channel is searched at once");
    app.tell(found(true));
    assert!(app.shows("Cập nhật ngay"), "a button that has the focus is no typing");
    app.key("escape");
    app.press("Cập nhật v99.0.0");
    assert_eq!(app.sent(installs).len(), 1);
    assert!(app.shows("Đang cập nhật…") && !app.shows("Để sau"), "the page itself tells how far it is");
}

#[gpui::test]
fn the_notes_of_the_running_release_open_by_themselves_once(cx: &mut TestAppContext) {
    let mut app = start(cx);
    assert!(updates(&app, |updates| !updates.notes_open), "nothing is kept yet");
    app.tell(GuiEvent::UpdateCheckFinished { result: Ok(release(false)), silent: true });
    assert!(updates(&app, |updates| updates.notes_open));
    app.press("Đóng");
    app.tell(GuiEvent::UpdateCheckFinished { result: Ok(release(false)), silent: true });
    assert!(updates(&app, |updates| !updates.notes_open));
    app.settings(SettingsTab::Update);
    app.press(Box::leak(format!("Có gì mới ở v{VERSION}").into_boxed_str()));
    assert!(updates(&app, |updates| updates.notes_open));
    app.key("escape");
    assert!(updates(&app, |updates| !updates.notes_open));
    assert!(app.cx.read(|cx| app.shell.read(cx).settings_window().is_some()), "Esc closes one thing");
}

#[gpui::test]
fn the_button_of_the_settings_leads_to_a_new_release(cx: &mut TestAppContext) {
    let mut app = start(cx);
    app.tell(found(true));
    app.key("escape");
    app.cx.simulate_click(gpui::point(gpui::px(24.0), gpui::px(840.0)), gpui::Modifiers::none());
    app.settle();
    let tab = app.cx.read(|cx| app.shell.read(cx).settings_window().map(|view| view.read(cx).tab()));
    assert_eq!(tab, Some(SettingsTab::Update));
}

#[gpui::test]
fn a_call_is_not_ended_by_an_update(cx: &mut TestAppContext) {
    let mut app = start(cx);
    app.tell(found(true));
    app.press("Cập nhật ngay");
    assert_eq!(app.sent(installs).len(), 1);
    app.tell(GuiEvent::IncomingCall {
        origin: AccountStamp::new(UIN.to_owned(), account_epoch()),
        call_id: 42,
        caller_id: "101".into(),
        caller_name: "An".into(),
        is_video: false,
        is_group: false,
    });
    app.tell(GuiEvent::CallStateChanged("incall".into()));
    app.tell(GuiEvent::UpdateAppliedAndRestarting { version: "99.0.0".into(), program: "moi".into() });
    let told = app.toasts().pop().unwrap();
    assert!(told.contains("Kết thúc cuộc gọi rồi bấm Cập nhật"), "{told}");
    app.press("Cập nhật ngay");
    assert_eq!(app.toasts().last().map(String::as_str), Some(CALL_FIRST));

    app.tell(GuiEvent::CallStateChanged("free".into()));
    let count = app.toasts().len();
    app.press("Cập nhật ngay");
    assert!(app.toasts().len() <= count && app.sent(installs).is_empty(), "it only starts: it is in place already");
}

#[gpui::test]
fn an_update_is_not_downloaded_during_a_call(cx: &mut TestAppContext) {
    let mut app = start(cx);
    app.tell(found(true));
    app.tell(GuiEvent::IncomingCall {
        origin: AccountStamp::new(UIN.to_owned(), account_epoch()),
        call_id: 42,
        caller_id: "101".into(),
        caller_name: "An".into(),
        is_video: false,
        is_group: false,
    });
    app.press("Cập nhật ngay");
    assert!(app.sent(installs).is_empty());
    assert_eq!(app.toasts().last().map(String::as_str), Some(CALL_FIRST));
}
