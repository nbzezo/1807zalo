//! Exit no longer ignores writes that did not land: when the thread writes do not settle or the
//! store jobs do not flush in time, an English line is logged and a Vietnamese warning is shown.
//! Pure report plus a source scan of `on_exit`; no store, no network.

use zalo_rust::store_jobs::{exit_report, EXIT_UNSAVED_TEXT, EXIT_UNSAVED_TITLE};

#[test]
fn every_unfinished_write_is_reported() {
    assert_eq!(exit_report(true, true), None, "nothing to report when everything landed");
    assert_eq!(exit_report(false, true), Some("thread writes not settled before exit"));
    assert_eq!(exit_report(true, false), Some("store jobs not flushed before exit"));
    assert_eq!(exit_report(false, false), Some("thread writes not settled and store jobs not flushed before exit"));
    for (a, b) in [(false, true), (true, false), (false, false)] {
        assert!(exit_report(a, b).is_some_and(str::is_ascii), "log lines are English");
    }
}

#[test]
fn the_warning_is_vietnamese() {
    assert_eq!(EXIT_UNSAVED_TITLE, "Chưa lưu xong");
    assert!(EXIT_UNSAVED_TEXT.starts_with("Một số thay đổi vừa làm chưa kịp lưu trước khi ứng dụng đóng"));
    assert!(EXIT_UNSAVED_TEXT.contains("Lần mở sau, hãy kiểm tra lại các thay đổi đó."));
}

#[test]
fn on_exit_checks_both_queues_and_warns() {
    let gui = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/gui.rs"))
        .unwrap()
        .replace("\r\n", "\n");
    let start = gui.find("    fn on_exit(").unwrap();
    let end = start + gui[start..].find("std::process::exit(0);").unwrap();
    assert!(gui[start..end].contains("exit::settle_writes();"));
    let exit = include_str!("../src/app_core/exit.rs").replace("\r\n", "\n");
    let settled = exit.find("let threads_settled = persist_queue::wait_settled(").unwrap();
    let flushed = exit.find("let jobs_flushed = store_jobs::shared().flush(").unwrap();
    assert!(settled < flushed, "thread writes settle first: they may submit store jobs");
    assert!(exit.contains("if let Some(line) = store_jobs::exit_report(threads_settled, jobs_flushed) {"));
    assert!(exit.contains("crate::logger::log_error(\"gui::exit\", line);"));
    assert!(exit.contains("warn(store_jobs::EXIT_UNSAVED_TITLE, store_jobs::EXIT_UNSAVED_TEXT);"));
    let warn = &exit[exit.find("pub fn warn(").unwrap()..];
    let warn = &warn[..warn.find("\n}\n").unwrap()];
    assert!(warn.contains("MessageBoxW(") && warn.contains("MB_ICONWARNING") && warn.contains("eprintln!(\"{text}\")"));
}
