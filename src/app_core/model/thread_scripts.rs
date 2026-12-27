//! "Tự động hóa & Script": the scripts of each conversation, the panel that lists or edits them, and
//! running them. What belongs to one conversation is never shown, stored or run in another.

use std::collections::HashMap;
use std::sync::atomic::Ordering;

use crate::account_manager::{active_stamp, AccountStamp};
use crate::app_core::worker::{WorkerCmd, SWITCH_IN_PROGRESS};
use crate::chat::{ChatMessage, Thread};
use crate::script_panel::{OpenNext, ScriptPanel, ScriptPanels};
use crate::store::{db_path_for_account, MessageStore};
use crate::store_reads::{StoreReadKind, SCRIPT_LOG_LINES};
use crate::store_writes::StoreWriteKind;
use crate::thread_script::{
    builtin_template_code, parse_trigger, persist_error_log, run_script, trigger_fires_on_message, OutboxMsg,
    ScriptChange, ScriptEvent, ScriptLog, ScriptText, ScriptWrite, ThreadScript,
};

pub const TITLE: &str = "Scripts";
pub const LIST: &str = "Danh sách";
pub const NEW: &str = "+ Mới";
pub const NEW_HINT: &str = "Soạn script mới";
pub const LOADING: &str = "Đang tải script…";
pub const NO_SCRIPTS: &str = "Chưa có script. Bấm + Mới hoặc chọn 1 mẫu ở trên.";
pub const EDIT: &str = "Sửa";
pub const TRY_OUT: &str = "▶ Chạy thử";
pub const TRY_OUT_HINT: &str = "Chạy ngay + hiện output";
pub const DELETE_HINT: &str = "Xóa script";
pub const RESULT: &str = "Kết quả";
pub const LOG: &str = "Log chạy";
pub const CLEAR_LOG: &str = "Xóa log";
pub const NO_LOG: &str = "Chưa có log.";
pub const EDITING: &str = "Sửa script";
pub const WRITING: &str = "Script mới";
pub const NAME: &str = "Tên";
pub const NAME_HINT: &str = "vd. tổng-hợp-ngày";
pub const TRIGGER: &str = "Kích hoạt khi";
pub const TRIGGERS: [&str; 4] = ["manual", "on_message", "on_interval", "on_keyword"];
pub const OLD_TRIGGER: &str = "Gợi ý: dùng Trigger = on_interval + ô phút bên cạnh.";
pub const CODE_HINT: &str = "// rhai: get_messages(thread_id, 50), thread_stats(thread_id), kv_get/kv_set, send_queued(thread_id, text), toast(msg), log(msg)";
pub const SAVE: &str = "Lưu";
pub const DELETE: &str = "Xóa";
pub const BACK: &str = "← Danh sách";
/// Asked before text in the editor that is not stored makes room for another script.
pub const DROP_QUESTION: &str = "Bỏ phần đang viết?";
pub const DROP_ABOUT: &str = "Script trong ô soạn chưa được lưu.";
pub const DROP: &str = "Bỏ";
pub const KEEP_WRITING: &str = "Viết tiếp";

const NO_NAME: &str = "⚠️ Nhập tên script trước khi lưu";
const NO_CODE: &str = "⚠️ Script rỗng — chưa lưu";
const RUNNING: &str = "⏳ Đang chạy thử script…";
/// Name in the log of a script that has none yet.
const UNNAMED: &str = "chạy-thử";
const LOG_LINE_CHARS: usize = 120;

/// Hint of the field beside `trigger`, or `None` when that needs nothing more.
pub fn trigger_arg_hint(trigger: &str) -> Option<&'static str> {
    match trigger {
        "on_interval" => Some("phút (vd. 60)"),
        "on_keyword" => Some("từ khóa (vd. deadline)"),
        _ => None,
    }
}

/// The interval is part of the trigger, as scripts from elsewhere have it.
pub fn is_old_trigger(trigger: &str) -> bool {
    trigger.starts_with("on_interval_")
}

/// Line of the log, and whether it tells of an error.
pub fn log_line(log: &ScriptLog) -> (String, bool) {
    let failed = log.level == "error";
    let line = format!("{} [{}] {}", if failed { "❌" } else { "·" }, log.name, log.msg);
    (line.chars().take(LOG_LINE_CHARS).collect(), failed)
}

/// Scripts of one conversation as they were read last.
#[derive(Default)]
struct Listed {
    scripts: Vec<ThreadScript>,
    logs: Vec<ScriptLog>,
    known: bool,
    /// They changed since.
    outdated: bool,
    /// The newest read on its way. What an earlier one brings is dropped.
    reading: Option<u64>,
}

#[derive(Default)]
pub struct ThreadScripts {
    lists: HashMap<String, Listed>,
    tickets: u64,
    /// Conversation of `panel`.
    shown: String,
    panel: ScriptPanel,
    /// Panels of the other conversations.
    kept: ScriptPanels,
}

impl ThreadScripts {
    /// Show the panel of a conversation. The one shown before is kept for its own, so a draft, an
    /// editor or a result never gets into another one.
    pub fn show(&mut self, id: &str) {
        if self.shown != id {
            let before = std::mem::take(&mut self.panel);
            self.panel = self.kept.switch(&self.shown, before, id);
            self.shown = id.to_owned();
        }
    }

    /// The panel of a conversation, unless it is as new.
    pub fn panel(&self, id: &str) -> Option<&ScriptPanel> {
        if self.shown == id {
            Some(&self.panel)
        } else {
            self.kept.get(id)
        }
    }

    /// The same to be typed into. Only the one [`Self::show`] was called for can be.
    pub fn panel_mut(&mut self, id: &str) -> Option<&mut ScriptPanel> {
        if self.shown == id {
            Some(&mut self.panel)
        } else {
            None
        }
    }

    /// Leave the editor.
    pub fn list(&mut self, id: &str) {
        if let Some(panel) = self.panel_mut(id) {
            panel.close();
        }
    }

    /// Start a new script. Asks first when the editor holds text that is not stored.
    pub fn write_new(&mut self, id: &str) {
        self.open_next(id, OpenNext::New);
    }

    /// Change a script of the conversation. Asks first like [`Self::write_new`].
    pub fn edit(&mut self, id: &str, script_id: i64) {
        self.open_next(id, OpenNext::Edit(script_id));
    }

    fn open_next(&mut self, id: &str, next: OpenNext) {
        match self.panel_mut(id) {
            Some(panel) if panel.is_unsaved() => panel.asking = Some(next),
            _ => self.open_now(id, next),
        }
    }

    fn open_now(&mut self, id: &str, next: OpenNext) {
        let script = match next {
            OpenNext::New => None,
            OpenNext::Edit(script_id) => {
                let Some(script) = self.script(id, script_id).cloned() else { return };
                Some(script)
            }
        };
        let Some(panel) = self.panel_mut(id) else { return };
        *panel = match script {
            None => ScriptPanel { tab: 1, output: std::mem::take(&mut panel.output), ..ScriptPanel::default() },
            Some(script) => ScriptPanel {
                tab: 1,
                editing_id: Some(script.id),
                stored: [&script.name, &script.trigger, &script.trigger_arg, &script.code].map(String::clone),
                name: script.name,
                trigger: script.trigger,
                arg: script.trigger_arg,
                code: script.code,
                ..ScriptPanel::default()
            },
        };
    }

    /// The user answers whether the text in the editor is dropped for what was asked to be opened.
    /// If not, the editor shows it again.
    pub fn answer(&mut self, id: &str, drop_text: bool) {
        let Some(panel) = self.panel_mut(id) else { return };
        let Some(next) = panel.asking.take() else { return };
        if drop_text {
            self.open_now(id, next);
        } else {
            panel.tab = 1;
        }
    }

    /// Whether the user is asked if the text in the editor is dropped.
    pub fn is_asking(&self, id: &str) -> bool {
        self.panel(id).is_some_and(|panel| panel.asking.is_some())
    }

    /// What to read before the list of a conversation can be drawn as it is now, if anything.
    pub fn read_due(&mut self, id: &str) -> Option<StoreReadKind> {
        let list = self.lists.entry(id.to_owned()).or_default();
        if !list.outdated && (list.known || list.reading.is_some()) {
            return None;
        }
        self.tickets += 1;
        list.outdated = false;
        list.reading = Some(self.tickets);
        Some(StoreReadKind::ThreadScripts { thread_id: id.to_owned(), ticket: self.tickets })
    }

    /// The read `ticket` ended. One that failed shows no scripts.
    pub fn came(&mut self, id: &str, ticket: u64, read: Result<(Vec<ThreadScript>, Vec<ScriptLog>), String>) {
        let Some(list) = self.lists.get_mut(id).filter(|list| list.reading == Some(ticket)) else { return };
        list.reading = None;
        list.known = true;
        match read {
            Ok((scripts, logs)) => (list.scripts, list.logs) = (scripts, logs),
            Err(error) => crate::logger::log_error("thread_scripts::read", &error),
        }
    }

    /// The scripts or the log of a conversation changed in the store.
    pub fn may_have_changed(&mut self, id: &str) {
        if let Some(list) = self.lists.get_mut(id) {
            list.outdated = true;
        }
    }

    pub fn scripts(&self, id: &str) -> &[ThreadScript] {
        self.lists.get(id).map_or(&[], |list| &list.scripts)
    }

    fn script(&self, id: &str, script_id: i64) -> Option<&ThreadScript> {
        self.scripts(id).iter().find(|script| script.id == script_id && script.thread_id == id)
    }

    pub fn logs(&self, id: &str) -> &[ScriptLog] {
        self.lists.get(id).map_or(&[], |list| &list.logs)
    }

    /// The first read is on its way.
    pub fn is_loading(&self, id: &str) -> bool {
        self.lists.get(id).is_none_or(|list| !list.known)
    }

    /// Store what is in the editor, or why that cannot be.
    ///
    /// # Errors
    /// Returns what to tell the user.
    pub fn save(&self, id: &str) -> Result<StoreWriteKind, &'static str> {
        let panel = Some(&self.panel).filter(|panel| self.shown == id && !panel.name.trim().is_empty());
        let panel = panel.ok_or(NO_NAME)?;
        if panel.code.trim().is_empty() {
            return Err(NO_CODE);
        }
        let text = ScriptText {
            name: panel.name.clone(),
            code: panel.code.clone(),
            trigger: panel.trigger.clone(),
            trigger_arg: panel.arg.clone(),
        };
        Ok(write(
            id,
            match panel.editing_id {
                Some(id) => ScriptChange::Update { id, text },
                None => ScriptChange::Add { text, template: None },
            },
        ))
    }

    /// Take away the script that is open in the editor.
    pub fn delete_edited(&self, id: &str) -> Option<StoreWriteKind> {
        let edited = self.panel(id)?.editing_id?;
        Some(write(id, ScriptChange::Delete { id: edited, editor: true }))
    }

    /// A change was stored, or not. Returns what to tell the user, and whether it went wrong. The
    /// editor closes, unless another script was opened in it meanwhile.
    pub fn written(&mut self, done: &ScriptWrite, stored: bool) -> Option<(String, bool)> {
        let id = &done.thread_id;
        self.may_have_changed(id);
        let (ok, failed) = match &done.change {
            ScriptChange::Add { template: Some(name), .. } => {
                (format!("Đã tạo script từ mẫu {name}"), "⚠️ Tạo script thất bại (lỗi DB)")
            }
            ScriptChange::Add { .. } | ScriptChange::Update { .. } => {
                ("Đã lưu script".to_owned(), "⚠️ Lưu thất bại (lỗi DB)")
            }
            ScriptChange::Enable { .. } => return None,
            ScriptChange::Delete { .. } => ("Đã xóa script".to_owned(), "⚠️ Xóa script thất bại"),
            ScriptChange::ClearLog => ("Đã xóa log script".to_owned(), "⚠️ Xóa log script thất bại"),
        };
        if !stored {
            return Some((failed.to_owned(), true));
        }
        let edited = match &done.change {
            ScriptChange::Add { template: None, .. } => Some(None),
            ScriptChange::Update { id, .. } | ScriptChange::Delete { id, .. } => Some(Some(*id)),
            _ => None,
        };
        if edited.is_some_and(|edited| self.panel(id).is_some_and(|panel| panel.editing_id == edited)) {
            let text = match &done.change {
                ScriptChange::Add { text, .. } | ScriptChange::Update { text, .. } => {
                    Some([&text.name, &text.trigger, &text.trigger_arg, &text.code].map(String::clone))
                }
                _ => None,
            };
            if self.shown == *id {
                self.panel.close_stored(text);
            } else {
                self.kept.close_editor(id, text);
            }
        }
        Some((ok, false))
    }

    /// Run a script of the list now.
    pub fn try_out(&mut self, id: &str, script_id: i64) -> Option<TryOut> {
        let script = self.script(id, script_id)?.clone();
        self.start(id, script)
    }

    /// Run what is in the editor now, without storing it.
    pub fn try_draft(&mut self, id: &str) -> Option<TryOut> {
        let panel = self.panel_mut(id)?;
        let name = if panel.name.trim().is_empty() { UNNAMED } else { &panel.name };
        let script = ThreadScript {
            id: panel.editing_id.unwrap_or(0),
            thread_id: id.to_owned(),
            name: name.to_owned(),
            code: panel.code.clone(),
            trigger: panel.trigger.clone(),
            trigger_arg: panel.arg.clone(),
            enabled: true,
            ..ThreadScript::default()
        };
        self.start(id, script)
    }

    fn start(&mut self, id: &str, script: ThreadScript) -> Option<TryOut> {
        self.panel_mut(id)?.output = RUNNING.to_owned();
        Some(TryOut { script })
    }

    /// A script ran. Its result waits in the panel of its own conversation, unless that is gone.
    pub fn ran(&mut self, id: &str, output: String, logs: Vec<ScriptLog>, threads: &[Thread]) {
        if self.shown == id {
            self.panel.output = output;
        } else if threads.iter().any(|thread| thread.id == id) {
            self.kept.set_output(id, output);
        }
        if let Some(list) = self.lists.get_mut(id) {
            list.logs = logs;
        }
    }

    /// The person `from` is listed as `to` now: an editor open there stays with them, unless one
    /// was used under the new id.
    pub fn follow(&mut self, from: &str, to: &str) {
        self.lists.remove(from);
        self.lists.remove(to);
        if self.shown == from {
            to.clone_into(&mut self.shown);
            self.kept.forget(to);
        } else {
            self.kept.follow(from, to);
        }
    }

    /// The conversation was deleted: nothing of it stays, and its script can never be stored or run
    /// elsewhere.
    pub fn forget_thread(&mut self, id: &str) {
        self.lists.remove(id);
        self.kept.forget(id);
        if self.shown == id {
            self.shown.clear();
            self.panel = ScriptPanel::default();
        }
    }
}

fn write(id: &str, change: ScriptChange) -> StoreWriteKind {
    StoreWriteKind::Script(ScriptWrite { thread_id: id.to_owned(), change })
}

/// Make a script of the built-in template with the id `template`.
pub fn add_template(id: &str, template: &str, name: &'static str) -> Option<StoreWriteKind> {
    let (code, trigger) = builtin_template_code(template)?;
    let (trigger, trigger_arg) = match trigger.strip_prefix("on_interval_") {
        Some(minutes) => ("on_interval", minutes),
        None => (trigger, ""),
    };
    let text = ScriptText {
        name: name.to_owned(),
        code: code.to_owned(),
        trigger: trigger.to_owned(),
        trigger_arg: trigger_arg.to_owned(),
    };
    Some(write(id, ScriptChange::Add { text, template: Some(name) }))
}

pub fn enable(id: &str, script_id: i64, on: bool) -> StoreWriteKind {
    write(id, ScriptChange::Enable { id: script_id, on })
}

pub fn delete(id: &str, script_id: i64) -> StoreWriteKind {
    write(id, ScriptChange::Delete { id: script_id, editor: false })
}

pub fn clear_log(id: &str) -> StoreWriteKind {
    write(id, ScriptChange::ClearLog)
}

/// A script to run once because the user asked.
#[derive(Debug)]
pub struct TryOut {
    script: ThreadScript,
}

/// What came of that.
#[derive(Debug)]
pub struct Tried {
    pub thread_id: String,
    /// What to show the user as the result.
    pub output: String,
    /// Messages it wants to send.
    pub outbox: Vec<OutboxMsg>,
    pub toasts: Vec<String>,
    pub logs: Vec<ScriptLog>,
}

/// Run it in its own conversation. Takes seconds and opens the store: not for the UI thread.
pub fn run_try_out(script: TryOut, uin: &str, threads: &[Thread]) -> Tried {
    run_try_out_in(&db_path_for_account(uin), script, threads)
}

/// [`run_try_out`] with the store at `db`.
pub fn run_try_out_in(db: &str, script: TryOut, threads: &[Thread]) -> Tried {
    let script = script.script;
    let ThreadScript { thread_id, name, .. } = &script;
    let (output, outbox, toasts) = match run_script(db, threads, thread_id, &script, &ScriptEvent::test()) {
        Ok(done) => {
            let mut output = done.output;
            if !done.outbox.is_empty() {
                output.push_str(&format!("\n📤 {} tin đã xếp hàng gửi", done.outbox.len()));
            }
            if output.trim().is_empty() {
                output = "(chạy xong, không có output)".to_owned();
            }
            (output, done.outbox, done.toasts)
        }
        Err(error) => {
            persist_error_log(db, thread_id, name, &error.to_string());
            (format!("❌ {error}"), Vec::new(), Vec::new())
        }
    };
    let logs = MessageStore::open(db).map(|store| store.list_script_logs(thread_id, SCRIPT_LOG_LINES));
    Tried { thread_id: thread_id.clone(), output, outbox, toasts, logs: logs.unwrap_or_default() }
}

/// The commands that send what a script left in its outbox. Each message goes to its own
/// conversation, which need not be the one the script ran in.
pub fn sends(outbox: Vec<OutboxMsg>, origin: &AccountStamp, threads: &[Thread]) -> Vec<WorkerCmd> {
    let send = |message: OutboxMsg| WorkerCmd::SendMessage {
        origin: origin.clone(),
        client_id: None,
        is_group: threads.iter().any(|thread| thread.id == message.thread_id && thread.is_group),
        to_id: message.thread_id,
        text: message.text,
        mentions: Vec::new(),
    };
    outbox.into_iter().map(send).collect()
}

/// What the scripts that new messages started have to say.
#[derive(Debug, PartialEq, Eq)]
pub enum ScriptNews {
    Toast(String),
    /// Something was added to the log of the conversation.
    Logged,
}

/// Whether a script nobody watches may still send for `origin`.
fn may_send(origin: &AccountStamp) -> bool {
    !SWITCH_IN_PROGRESS.load(Ordering::SeqCst) && active_stamp() == *origin
}

/// Run the scripts of a conversation that its new messages `fresh` start. Takes long: not for the UI
/// thread. `tell` hears of each at once.
pub fn run_on_messages<T: FnMut(ScriptNews)>(
    db: &str,
    origin: &AccountStamp,
    thread_id: &str,
    threads: &[Thread],
    fresh: &[ChatMessage],
    mut tell: T,
) {
    let Ok(store) = MessageStore::open(db) else { return };
    for script in store.list_thread_scripts(thread_id).iter().filter(|script| script.enabled) {
        let trigger = parse_trigger(&script.trigger, &script.trigger_arg);
        for message in fresh.iter().filter(|message| trigger_fires_on_message(&trigger, &message.text)) {
            let event = ScriptEvent::message(&message.text, &message.sender);
            match run_script(db, threads, thread_id, script, &event) {
                Ok(done) => {
                    for send in sends(done.outbox, origin, threads) {
                        if !may_send(origin) {
                            break;
                        }
                        crate::app_core::worker::send_command(send);
                    }
                    done.toasts.into_iter().for_each(|text| tell(ScriptNews::Toast(text)));
                    if !done.output.is_empty() {
                        tell(ScriptNews::Toast(format!("⚙️ {}: {}", script.name, done.output)));
                    }
                }
                Err(error) => persist_error_log(db, thread_id, &script.name, &error.to_string()),
            }
            tell(ScriptNews::Logged);
        }
    }
}
