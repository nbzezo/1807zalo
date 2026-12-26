//! New messages of accounts that are not on screen: the count and the notices both frontends share,
//! and which background jobs of the worker the GPUI frontend has.

use zalo_rust::app_core::model::other_accounts::OtherAccounts;
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::background_accounts::{BackgroundActivity, BackgroundBanner};

const SHOWN: &str = "1000000000001";
const OTHER: &str = "1000000000002";

fn activity(uin: &str, incoming: usize, titles: &[&str]) -> BackgroundActivity {
    let banner = |title: &&str| BackgroundBanner {
        thread_id: "202".into(),
        title: (*title).into(),
        body: "Mai họp nhé".into(),
        hidden: false,
    };
    BackgroundActivity {
        uin: uin.into(),
        account_name: "Tài khoản hai".into(),
        banners: titles.iter().map(banner).collect(),
        incoming,
    }
}

#[test]
fn messages_count_until_their_account_is_opened() {
    let mut others = OtherAccounts::default();
    let told =
        others.receive(&activity(OTHER, 2, &["Bình", "Nhóm lớp"]), SHOWN, false, &AppSettings::default()).unwrap();
    let body = "Mai họp nhé".to_owned();
    let titles = ["Bình → Tài khoản hai".to_owned(), "Nhóm lớp → Tài khoản hai".to_owned()];
    assert_eq!(told, titles.map(|title| (title, body.clone())));
    assert!(others.receive(&activity(OTHER, 0, &["Bình"]), SHOWN, false, &AppSettings::default()).is_some());
    assert_eq!((others.unread(OTHER), others.unread(SHOWN), others.total()), (3, 0, 3), "one at least");
    others.receive(&activity("1000000000003", 4, &["Chi"]), SHOWN, false, &AppSettings::default());
    others.opened(OTHER);
    assert_eq!((others.unread(OTHER), others.total()), (0, 4));
    others.signed_out();
    assert_eq!(others.total(), 0);
}

#[test]
fn the_account_on_screen_and_muted_conversations_say_nothing() {
    let mut others = OtherAccounts::default();
    assert!(others.receive(&activity(SHOWN, 2, &["Bình"]), SHOWN, false, &AppSettings::default()).is_none());
    assert!(others.receive(&activity(OTHER, 2, &[]), SHOWN, false, &AppSettings::default()).is_none());
    assert_eq!(others.total(), 0);
}

#[test]
fn a_locked_app_names_nobody() {
    let mut others = OtherAccounts::default();
    let told = others.receive(&activity(OTHER, 2, &["Bình"]), SHOWN, true, &AppSettings::default()).unwrap();
    assert_eq!(told.len(), 1);
    assert!(!told[0].0.contains("Bình") && !told[0].1.contains("họp"), "{told:?}");
    assert_eq!(others.unread(OTHER), 2);
}

/// Hidden by the user on this computer, or by the server.
#[test]
fn a_conversation_behind_the_pin_is_not_named() {
    let (salt, hash) = zalo_rust::app_lock::create_hidden_pin_digest("1234").unwrap();
    let settings = |pin: bool, hidden: &str| -> AppSettings {
        serde_json::from_value(serde_json::json!({
            "hidden_threads_by_uin": { OTHER: [hidden] }, "hidden_chat_pin_enabled": pin,
            "hidden_chat_pin_salt": salt, "hidden_chat_pin_hash": hash,
        }))
        .unwrap()
    };
    let named = |settings: &AppSettings, by_server: bool| {
        let mut came = activity(OTHER, 1, &["Bình"]);
        came.banners[0].hidden = by_server;
        let told = OtherAccounts::default().receive(&came, SHOWN, false, settings).unwrap();
        told[0].0.contains("Bình") || told[0].1.contains("họp")
    };
    assert!(!named(&settings(true, "202"), false));
    assert!(!named(&settings(true, "303"), true));
    assert!(named(&settings(true, "303"), false), "another conversation is hidden");
    assert!(named(&settings(false, "202"), false), "no PIN is set");
}

/// The block at the top level of `start_background_work` that starts the job with `marker`.
fn gate_of(marker: &str) -> &'static str {
    let worker = include_str!("../src/app_core/worker.rs");
    let at = worker.find(marker).unwrap_or_else(|| panic!("missing {marker}"));
    let opens = |line: &&str| {
        line.strip_prefix("                ").is_some_and(|rest| !rest.starts_with(' ') && rest.ends_with('{'))
    };
    worker[..at].lines().rev().find(opens).unwrap().trim()
}

#[test]
fn the_gpui_worker_runs_the_jobs_it_can_show() {
    let shown = [
        "TriggerKind::OnInterval(",
        "background_accounts::supervise(",
        "GuiEvent::AutoBackupDue(",
        "gui_tx_upd.send(GuiEvent::UpdateCheckFinished",
    ];
    for job in shown {
        assert_eq!(gate_of(job), "{", "{job}");
    }
    let worker = include_str!("../src/app_core/worker.rs");
    assert!(worker.contains("\n                tokio::spawn(super::drive_files::run("), "files go to Drive");
    // That frontend follows the clock for its lock by itself.
    assert_eq!(gate_of("GuiEvent::LockWatchdogTick"), "if !messages_only {");
}
