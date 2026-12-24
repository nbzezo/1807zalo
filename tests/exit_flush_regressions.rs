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
    let exit = &gui[start..end];
    let settled = exit.find("let threads_settled = crate::persist_queue::wait_settled(").unwrap();
    let flushed = exit.find("let jobs_flushed = crate::store_jobs::shared().flush(").unwrap();
    assert!(settled < flushed, "thread writes settle first: they may submit store jobs");
    assert!(exit.contains("if let Some(line) = crate::store_jobs::exit_report(threads_settled, jobs_flushed) {"));
    assert!(exit.contains("crate::logger::log_error(\"gui::exit\", line);"));
    assert!(exit.contains("warn_unsaved_on_exit(crate::store_jobs::EXIT_UNSAVED_TEXT);"));
    assert!(!exit.contains("crate::store_jobs::shared().flush(std::time::Duration::from_secs(2));"), "the flush result is no longer dropped");
    assert!(gui.contains("warn_on_exit(crate::store_jobs::EXIT_UNSAVED_TITLE, text);"));
    let warn = &gui[gui.find("fn warn_on_exit(").unwrap()..];
    let warn = &warn[..warn.find("\n}\n").unwrap()];
    assert!(warn.contains("MessageBoxW(") && warn.contains("MB_ICONWARNING") && warn.contains("eprintln!(\"{text}\")"));
}
