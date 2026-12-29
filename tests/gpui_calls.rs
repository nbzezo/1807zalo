//! Calls on the GPUI frontend: the window that comes and goes with a call, its buttons and keys,
//! the lock screen, other accounts, and what goes to the worker. Nothing is connected: the worker
//! is only the receiving end of a channel.
#![cfg(feature = "gpui-tests")]

use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use gpui::{
    point, px, AnyWindowHandle, AppContext, Entity, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext,
};
use gpui_component::Root;
use tokio::sync::mpsc::UnboundedReceiver;
use zalo_rust::account_manager::{account_epoch, AccountStamp};
use zalo_rust::app_core::events::{GuiEvent, GuiTx};
use zalo_rust::app_core::model::calls::{ActiveCall, BUSY, IN_CALL, SECOND_REMOTE_VIDEO};
use zalo_rust::app_core::model::lock::LockModel;
use zalo_rust::app_core::model::stored_list::{Account, StoredList};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::{WorkerCmd, WORKER_TX};
use zalo_rust::app_lock::{AppLockConfig, PasscodeMode};
use zalo_rust::call_library::CallLine;
use zalo_rust::call_playback::Feed;
use zalo_rust::call_recording::{set_auto_record, tap_mic, tap_peer, ActiveCallRecording};
use zalo_rust::chat::{SidebarMember, Thread};
use zalo_rust::gpui_ui::bridge::event_channel;
use zalo_rust::gpui_ui::recordings::{CallAudio, Heard};
use zalo_rust::gpui_ui::shell::{Shell, Start};
use zalo_rust::gpui_ui::shortcuts::LOCK_KEYS;
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::gpui_ui::views::settings::SettingsEvent;
use zalo_rust::login::unix_now;
use zalo_rust::media::FRAME_SAMPLES;

const UIN: &str = "940000000000000101";
const REPLY: &str = "Tôi gọi lại sau";

fn worker() -> MutexGuard<'static, UnboundedReceiver<WorkerCmd>> {
    static COMMANDS: OnceLock<Mutex<UnboundedReceiver<WorkerCmd>>> = OnceLock::new();
    let commands = COMMANDS.get_or_init(|| {
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        std::env::set_current_dir(dir.path()).unwrap();
        // The app locks only when an account is stored.
        std::fs::create_dir_all("accounts").unwrap();
        std::fs::write(format!("accounts/{UIN}.json"), b"{}").unwrap();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        assert!(WORKER_TX.set(tx).is_ok());
        Mutex::new(rx)
    });
    let mut commands = commands.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    while commands.try_recv().is_ok() {}
    commands
}

struct App<'a> {
    shell: Entity<Shell>,
    events: GuiTx,
    cx: &'a mut VisualTestContext,
    commands: MutexGuard<'static, UnboundedReceiver<WorkerCmd>>,
}

fn open<'a>(lock: AppLockConfig, cx: &'a mut TestAppContext) -> App<'a> {
    let commands = worker();
    cx.update(|cx| zalo_rust::gpui_ui::init(Palette::built_in(true), "", cx).unwrap());
    let (events, source) = event_channel();
    let account = Account { uin: UIN.into(), name: "Người dùng thử".into(), ..Account::default() };
    let settings = serde_json::from_value::<AppSettings>(serde_json::json!({
        "quick_reply_enabled": true,
        "quick_reply_items": [REPLY],
    }));
    let start = Start {
        settings: settings.unwrap(),
        account: Some(account.clone()),
        expired: None,
        lock: LockModel::new(lock, false, false, unix_now()),
        has_accounts: true,
    };
    let mut shell = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(start, source, window, cx));
        shell = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(gpui::size(px(1020.0), px(700.0)));
    let mut an = Thread { id: "101".into(), name: "An".into(), ..Thread::default() };
    an.presentation.is_friend = Some(true);
    let team = Thread { id: "g7".into(), name: "Nhóm Lan".into(), is_group: true, ..Thread::default() };
    let threads = vec![an, team];
    let list =
        StoredList { account, epoch: account_epoch(), threads, labels: Some(Default::default()), ..Default::default() };
    let mut app = App { shell: shell.unwrap(), events, cx, commands };
    app.event(GuiEvent::StoredListLoaded(Box::new(list)));
    app.sent();
    app
}

impl App<'_> {
    fn settle(&mut self) {
        self.cx.run_until_parked();
        for _ in 0..3 {
            self.cx.executor().advance_clock(Duration::from_millis(1));
            self.cx.run_until_parked();
        }
    }

    fn event(&mut self, event: GuiEvent) {
        assert!(self.events.send(event).is_ok());
        self.settle();
    }

    fn origin(&self) -> AccountStamp {
        AccountStamp::new(UIN.to_owned(), account_epoch())
    }

    fn rings(&mut self, is_video: bool, is_group: bool) {
        let (caller_id, caller_name) = if is_group { ("g7", "Nhóm") } else { ("101", "Số lạ") };
        self.event(GuiEvent::IncomingCall {
            origin: self.origin(),
            call_id: 42,
            caller_id: caller_id.into(),
            caller_name: caller_name.into(),
            is_video,
            is_group,
        });
    }

    fn state(&mut self, state: &str) {
        self.event(GuiEvent::CallStateChanged(state.into()));
    }

    fn call(&self) -> Option<ActiveCall> {
        self.cx.read(|cx| self.shell.read(cx).calls().read(cx).active().cloned())
    }

    fn call_window(&self) -> Option<AnyWindowHandle> {
        self.cx.read(|cx| self.shell.read(cx).calls().read(cx).window())
    }

    /// The window of the call, drawn at this size.
    fn in_call<R>(&mut self, size: (f32, f32), act: impl FnOnce(&mut VisualTestContext) -> R) -> R {
        let window = self.call_window().expect("a call has a window");
        let mut cx = VisualTestContext::from_window(window, self.cx);
        cx.simulate_resize(gpui::size(px(size.0), px(size.1)));
        cx.executor().advance_clock(Duration::from_millis(70));
        cx.run_until_parked();
        let done = act(&mut cx);
        self.settle();
        done
    }

    fn press(&mut self, name: &'static str) {
        self.in_call((860.0, 620.0), |cx| click(cx, name));
    }

    fn key(&mut self, key: &'static str) {
        self.in_call((860.0, 620.0), |cx| cx.simulate_keystrokes(key));
        if self.call_window().is_some() {
            let up = KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() };
            self.in_call((860.0, 620.0), |cx| cx.simulate_event(up));
        }
    }

    fn press_main(&mut self, name: &'static str) {
        click(self.cx, name);
        self.settle();
    }

    /// The commands about calls and messages since the last look, in short.
    fn sent(&mut self) -> Vec<String> {
        let mut sent = Vec::new();
        while let Ok(command) = self.commands.try_recv() {
            sent.push(match command {
                WorkerCmd::StartCall { partner_id, is_video, is_group, .. } => {
                    format!("start {partner_id} {is_video} {is_group}")
                }
                WorkerCmd::AnswerCall { call_id, accept, cam_start_off, .. } => {
                    format!("answer {call_id:?} {accept} {cam_start_off}")
                }
                WorkerCmd::SetCallMediaState { is_on_mic, is_on_cam, .. } => format!("media {is_on_mic} {is_on_cam}"),
                WorkerCmd::InviteGroupCallMembers { user_ids, .. } => format!("invite {}", user_ids.join(",")),
                WorkerCmd::EndCall => "end".to_owned(),
                WorkerCmd::SendMessage { to_id, text, .. } => format!("text {to_id} {text}"),
                WorkerCmd::FetchGroupMembers { group_id } => format!("members {group_id}"),
                _ => continue,
            });
        }
        sent
    }

    fn told(&self) -> Vec<String> {
        self.cx.read(|cx| self.shell.read(cx).toasts().read(cx).texts().map(str::to_owned).collect())
    }

    fn open_chat(&mut self, id: &str) {
        let page = self.cx.read(|cx| self.shell.read(cx).workspace().cloned()).unwrap();
        self.cx.update(|_, cx| page.update(cx, |page, cx| page.open_by_id(id, cx)));
        self.settle();
        self.sent();
    }
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let place = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not drawn")).center();
    cx.simulate_click(place, Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn a_call_that_comes_in_opens_a_window_and_is_answered_there(cx: &mut TestAppContext) {
    let mut app = open(AppLockConfig::default(), cx);
    assert!(app.call_window().is_none());
    app.rings(false, false);
    assert_eq!(app.call().unwrap().partner_name, "An", "the name the user knows");
    app.press("Nghe máy (Enter)");
    assert_eq!(app.sent(), ["answer Some(42) true false"]);
    app.state("incall");
    assert_eq!(app.call().unwrap().state_label, IN_CALL);
    app.press("Tắt Micro (M)");
    app.key("m");
    assert_eq!(app.sent(), ["media false false", "media true false"]);
    app.press("Kết thúc cuộc gọi");
    assert_eq!(app.sent(), ["end"]);
    assert!(app.call().is_none() && app.call_window().is_none());
}

#[gpui::test]
fn keys_answer_or_refuse_but_never_two_things_at_once(cx: &mut TestAppContext) {
    let mut app = open(AppLockConfig::default(), cx);
    app.rings(true, false);
    app.key("m");
    assert!(!app.call().unwrap().mic_muted, "nothing to mute yet");
    app.key("escape");
    assert_eq!(app.sent(), ["answer Some(42) false false"]);
    app.rings(false, false);
    app.key("enter");
    assert_eq!(app.sent(), ["answer Some(42) true false"]);
    app.state("free");
    assert!(app.call_window().is_none());
    // Enter on "Từ chối" refuses, and does not answer as well.
    app.rings(false, false);
    let refuses = (0..10).any(|_| {
        app.key("tab");
        app.key("enter");
        let sent = app.sent();
        assert!(sent.len() <= 1, "{sent:?}");
        if app.call().is_none_or(|call| !call.is_incoming_ringing) {
            app.state("free");
            app.rings(false, false);
        }
        sent == ["answer Some(42) false false"]
    });
    assert!(refuses);
}

#[gpui::test]
fn a_quick_reply_refuses_the_call_and_writes_to_the_caller(cx: &mut TestAppContext) {
    let mut app = open(AppLockConfig::default(), cx);
    app.rings(false, false);
    app.press("Từ chối & gửi tin nhắn phản hồi nhanh");
    assert!(app.call().unwrap().quick_reply_popover_open);
    app.press("Từ chối & gửi tin nhắn phản hồi nhanh");
    assert!(!app.call().unwrap().quick_reply_popover_open, "the button closes the list again");
    app.press("Từ chối & gửi tin nhắn phản hồi nhanh");
    app.press(REPLY);
    assert_eq!(app.sent(), ["answer Some(42) false false", "text 101 Tôi gọi lại sau"]);
    assert!(app.call().is_none());
    assert_eq!(app.told(), ["Đã từ chối và gửi phản hồi nhanh"]);
}

#[gpui::test]
fn a_call_started_from_the_header_can_fail_and_be_tried_again(cx: &mut TestAppContext) {
    let mut app = open(AppLockConfig::default(), cx);
    app.open_chat("101");
    app.press_main("Gọi thoại");
    assert_eq!(app.sent(), ["start 101 false false"]);
    app.event(GuiEvent::CallRejected { code: -3, reason: "Người nhận bận".into() });
    app.state("free");
    assert!(app.call_window().is_some(), "the reason can still be read");
    app.press("Gọi lại");
    assert_eq!(app.sent(), ["start 101 false false"]);
    assert!(app.call().unwrap().is_live());
    app.in_call((860.0, 620.0), |cx| assert!(!cx.simulate_close(), "the app closes it by itself"));
    assert_eq!(app.sent(), ["end"]);
    assert!(app.call_window().is_none());
}

#[gpui::test]
fn members_of_a_group_are_known_and_can_be_asked(cx: &mut TestAppContext) {
    let mut app = open(AppLockConfig::default(), cx);
    app.rings(true, true);
    assert_eq!(app.sent(), ["members g7"]);
    app.press("Trả lời không mở camera");
    assert_eq!(app.sent(), ["answer Some(42) true true"]);
    let member = |id: &str, name: &str| SidebarMember { id: id.into(), name: name.into(), ..Default::default() };
    let members = (1..=9).map(|n| member(&n.to_string(), &format!("Người {n}"))).collect();
    app.event(GuiEvent::GroupMembersLoaded { group_id: "g7".into(), members });
    app.state("incall");
    app.sent();
    app.press("Trang sau");
    assert_eq!(app.call().unwrap().call_page, 1);
    app.press("Thành viên cuộc gọi (11) & Mời thêm");
    assert!(app.call().unwrap().members_popover_open);
}

#[gpui::test]
fn the_lock_hides_the_window_and_offers_to_refuse(cx: &mut TestAppContext) {
    let lock =
        AppLockConfig { idle_timeout_secs: 0, ..AppLockConfig::create_enabled(PasscodeMode::Pin4, "1234").unwrap() };
    let mut app = open(lock, cx);
    app.rings(false, false);
    app.cx.simulate_keystrokes(LOCK_KEYS);
    app.settle();
    assert!(app.call().is_some());
    assert!(app.call_window().is_none());
    app.press_main("Từ chối");
    assert_eq!(app.sent(), ["answer Some(42) false false"]);
    // One that comes while the app is locked waits behind the lock.
    app.rings(false, false);
    assert!(app.call_window().is_none());
    app.cx.simulate_input("1234");
    app.settle();
    assert!(app.call_window().is_some(), "shown once the app is open");
}

#[gpui::test]
fn calls_belong_to_the_account_on_screen(cx: &mut TestAppContext) {
    let mut app = open(AppLockConfig::default(), cx);
    app.event(GuiEvent::IncomingCall {
        origin: AccountStamp::new("940000000000000999".to_owned(), 1),
        call_id: 1,
        caller_id: "101".into(),
        caller_name: "An".into(),
        is_video: false,
        is_group: false,
    });
    assert!(app.call().is_none());
    app.rings(false, false);
    app.cx.simulate_click(point(px(24.0), px(680.0)), Modifiers::none());
    app.settle();
    let settings = app.cx.read(|cx| app.shell.read(cx).settings_window().cloned()).expect("open");
    app.cx
        .update(|_, cx| settings.update(cx, |_, cx| cx.emit(SettingsEvent::OpenAccount("940000000000000999".into()))));
    app.settle();
    assert_eq!(app.told(), [BUSY]);
    assert!(app.call().is_some());
}

/// The main window takes the shell with it, and the other side still has to be told.
#[gpui::test]
fn closing_the_main_window_ends_the_call(cx: &mut TestAppContext) {
    let App { shell, events, cx: main, mut commands } = {
        let mut app = open(AppLockConfig::default(), cx);
        app.rings(false, false);
        app.press("Nghe máy (Enter)");
        app.sent();
        app
    };
    drop((shell, events));
    main.update(|window, _| window.remove_window());
    main.background_executor.run_until_parked();
    let ends = std::iter::from_fn(|| commands.try_recv().ok()).filter(|command| matches!(command, WorkerCmd::EndCall));
    assert_eq!(ends.count(), 1);
}

/// Hanging up is known at once. Were it also announced later, that would end the next call.
#[test]
fn the_end_of_a_call_the_user_ended_is_not_announced() {
    let source = |path: &str| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
        std::fs::read_to_string(path).unwrap().replace("\r\n", "\n")
    };
    let arm = |text: &str, start: &str, end: &str| {
        text.split_once(start).expect("start").1.split_once(end).expect("end").0.to_owned()
    };
    let worker = arm(&source("src/app_core/worker.rs"), "WorkerCmd::EndCall => {", "WorkerCmd::CheckFriendStatus");
    let engine = arm(&source("src/call.rs"), "CallEngineCmd::EndCall => {", "tokio::spawn(");
    assert!(!worker.contains("CallStateChanged") && !engine.contains("CallStateChanged"));
    let logout = arm(&source("src/app_core/worker.rs"), "        WorkerCmd::Logout => {", "reset_worker_session_state");
    assert!(logout.contains("call_bridge.end_call();"), "the other side is told while there is a login");
}

/// A second picture makes a call one of several people, which must not carry over to the next.
#[gpui::test]
fn pictures_of_a_call_are_kept_only_while_it_lasts(cx: &mut TestAppContext) {
    const LAYOUT: &str = "Chế độ Lưới Gallery (Bấm để chuyển sang Người nói)";
    let mut app = open(AppLockConfig::default(), cx);
    let picture =
        || GuiEvent::StickerImageReady { key: SECOND_REMOTE_VIDEO.into(), image: image::RgbaImage::new(4, 3) };
    let has_layouts = |app: &mut App<'_>| app.in_call((860.0, 620.0), |cx| cx.debug_bounds(LAYOUT).is_some());
    let answered = |app: &mut App<'_>| {
        app.rings(true, false);
        app.press("Trả lời không mở camera");
        app.state("incall");
    };
    app.event(picture());
    answered(&mut app);
    assert!(!has_layouts(&mut app));
    app.event(picture());
    assert!(has_layouts(&mut app));
    app.press(LAYOUT);
    assert!(app.call().unwrap().speaker_view);
    app.state("free");
    app.event(picture());
    answered(&mut app);
    assert!(!has_layouts(&mut app));
}

/// The lowest row stays inside the window at its smallest size, also with the recording note.
#[gpui::test]
fn the_controls_fit_the_smallest_window(cx: &mut TestAppContext) {
    let mut app = open(AppLockConfig::default(), cx);
    app.rings(false, false);
    app.press("Nghe máy (Enter)");
    app.state("incall");
    let slider = app.in_call((520.0, 480.0), |cx| cx.debug_bounds("Độ nhạy Micro (0% – 200%)"));
    let slider = slider.expect("the volume of the microphone is drawn");
    assert!(slider.bottom() < px(480.0) && slider.top() > px(400.0), "{slider:?}");
}

/// A loudspeaker nobody hears.
fn silent_output(mut feed: Feed) -> anyhow::Result<Box<dyn std::any::Any>> {
    let (alive, over) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let mut out = [0.0; 480];
        while over.recv_timeout(Duration::from_millis(10)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            feed.fill(&mut out, 1, 48_000);
        }
    });
    Ok(Box::new(alive))
}

impl App<'_> {
    fn hears(&self) -> Option<CallAudio> {
        self.cx.read(|cx| {
            let page = self.shell.read(cx).workspace()?.read(cx);
            let msg = page.thread("101")?.messages.last()?;
            let card = zalo_rust::ui_core::message_text::call_card(msg)?;
            let line = CallLine { thread_id: "101", thread_name: "An", ts_ms: msg.ts, card: &card };
            page.recordings().read(cx).of(&line)
        })
    }

    fn heard(&self) -> Heard {
        match self.hears() {
            Some(CallAudio::Here(heard)) => heard,
            other => panic!("nothing to hear: {other:?}"),
        }
    }

    fn wait(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        for _ in 0..1000 {
            if done(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
            self.cx.executor().advance_clock(Duration::from_millis(100));
            self.settle();
        }
        panic!("never {what}");
    }
}

#[gpui::test]
fn a_recorded_call_can_be_heard_on_its_card(cx: &mut TestAppContext) {
    const PLAY: &str = "Nghe lại cuộc gọi";
    let mut app = open(AppLockConfig::default(), cx);
    app.cx.executor().allow_parking();
    let page = app.cx.read(|cx| app.shell.read(cx).workspace().cloned()).unwrap();
    app.cx.update(|_, cx| {
        let recordings = page.read(cx).recordings().clone();
        recordings.update(cx, |recordings, _| recordings.play_on(silent_output));
    });
    app.open_chat("101");
    set_auto_record(true);
    let call = ActiveCallRecording::begin_for_account(UIN, "An", "101").unwrap();
    for _ in 0..500 {
        tap_peer(0, &[0.2; FRAME_SAMPLES]);
        tap_mic(0, &[0.1; FRAME_SAMPLES]);
        std::thread::sleep(Duration::from_millis(1));
    }
    let path = call.path().to_path_buf();
    let notice = |app: &App, text: &str| GuiEvent::CallNotice {
        origin: app.origin(),
        thread_id: "101".into(),
        text: text.into(),
        msg_id: format!("call_{text}"),
    };
    app.event(notice(&app, "📞 Cuộc gọi đi (10s)"));
    app.wait("saves", |app| app.hears() == Some(CallAudio::Saving));
    assert!(app.cx.debug_bounds(PLAY).is_none());
    drop(call);
    set_auto_record(false);
    app.wait("saved", |app| matches!(app.hears(), Some(CallAudio::Here(_))));
    assert_eq!((app.heard().playing, app.heard().at_ms, app.heard().length_ms), (false, 0, 10_000));

    app.press_main(PLAY);
    app.wait("plays", |app| app.heard().at_ms > 300);
    assert!(app.heard().playing);
    app.press_main("Tạm dừng");
    let heard = app.heard();
    assert!(!heard.playing && heard.at_ms > 300, "{heard:?}");
    app.press_main("Vị trí nghe");
    assert!((4500..5500).contains(&app.heard().at_ms), "{:?}", app.heard());
    app.press_main("Tốc độ nghe 1×");
    app.press_main("Tốc độ nghe 1,5×");
    assert!(app.cx.debug_bounds("Tốc độ nghe 2×").is_some());
    app.press_main(PLAY);
    app.wait("goes on", |app| app.heard().at_ms > 5600);
    // Somebody calls.
    app.rings(false, false);
    assert!(!app.heard().playing);
    app.state("free");
    app.press_main(PLAY);
    assert!(app.heard().playing);
    app.open_chat("7");
    assert!(!app.heard().playing, "its player is no longer in view");
    app.open_chat("101");
    app.press_main(PLAY);
    app.wait("ends", |app| !app.heard().playing);
    assert_eq!(app.heard().at_ms, 0);

    // The file was deleted meanwhile.
    std::fs::remove_file(path).unwrap();
    app.press_main(PLAY);
    app.wait("notices", |app| app.hears() == Some(CallAudio::Gone));
    assert!(app.cx.debug_bounds(PLAY).is_none());
    app.event(notice(&app, "📞 Cuộc gọi nhỡ"));
    assert_eq!(app.hears(), None);
}
