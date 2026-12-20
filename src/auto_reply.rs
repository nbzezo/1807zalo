//! Auto-reply gate and per-account rules (E6, A7).
//!
//! Before: the HTTP poll replied to every matching incoming message it returned, on every poll,
//! outside the "anything new?" check, so one keyword message drew a reply every few seconds and
//! two auto-replying accounts answered each other without end; socket messages drew none.
//! Now one hook serves both paths and asks [`ReplyGate::decide_message`], which answers a
//! message at most once per account (by its server message id, so the socket and HTTP copies of
//! one message are one), ignores history from before the account was seen, waits
//! [`THREAD_COOLDOWN_MS`] between replies in one conversation and caps an account at
//! [`MAX_REPLIES_PER_MINUTE`]. Rules belong to one account (`accounts/<uin>/autoreply_rules.json`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use crate::api_mcp::AutoReplyRule;
use crate::chat::{ChatMessage, Thread};

/// Least time between two auto-replies in one conversation.
pub const THREAD_COOLDOWN_MS: i64 = 60_000;
/// Most auto-replies one account sends in any minute.
pub const MAX_REPLIES_PER_MINUTE: usize = 6;
/// A message older than this before the account was first seen is history, not new.
pub const HISTORY_GRACE_MS: i64 = 30_000;
const SEEN_CAP: usize = 4096;

/// What the gate needs to know about one message. No `Debug`: it holds message content.
#[derive(Clone, Copy)]
pub struct Incoming<'a> {
    /// Server message id (the dedupe key).
    pub msg_id: &'a str,
    /// Send time in milliseconds.
    pub ts_ms: i64,
    pub text: &'a str,
    pub is_outgoing: bool,
}

/// Decides which incoming messages get an auto-reply.
#[derive(Default)]
pub struct ReplyGate {
    seen: HashSet<(String, String)>,
    seen_order: VecDeque<(String, String)>,
    armed_at: HashMap<String, i64>,
    last_reply: HashMap<(String, String), i64>,
    recent: HashMap<String, VecDeque<i64>>,
}

/// The dedupe key of `m`: its server message id, the same for the socket copy (which may carry
/// `cliMsgId` as its id and `globalMsgId` beside it) and the HTTP copy (`msgId`). `None` when the
/// message has no server id; such a message gets no auto-reply.
pub fn server_key(m: &ChatMessage) -> Option<String> {
    crate::chat::server_message_id(m)
}

impl ReplyGate {
    /// The reply to send for `m`, a message of `thread` seen by `account`, or `None`. Uses the
    /// server message id as the key and the send time normalized to milliseconds.
    pub fn decide_message(
        &mut self,
        account: &str,
        thread: &Thread,
        m: &ChatMessage,
        rules: &[AutoReplyRule],
        now_ms: i64,
    ) -> Option<String> {
        let key = server_key(m)?;
        let incoming = Incoming {
            msg_id: &key,
            ts_ms: crate::clock::normalize_ts_ms(m.ts),
            text: &m.text,
            is_outgoing: m.is_outgoing,
        };
        self.decide(account, &thread.id, thread.is_group, incoming, rules, now_ms)
    }

    /// The reply to send for `msg` in `thread_id` of `account`, or `None`. A new message is
    /// considered once: a later call for the same id answers `None` whatever happened. History
    /// is rejected before its id is remembered, so it never fills the dedupe set.
    pub fn decide(
        &mut self,
        account: &str,
        thread_id: &str,
        is_group: bool,
        msg: Incoming<'_>,
        rules: &[AutoReplyRule],
        now_ms: i64,
    ) -> Option<String> {
        if msg.is_outgoing || msg.msg_id.is_empty() || account.is_empty() {
            return None;
        }
        let armed = *self.armed_at.entry(account.to_owned()).or_insert(now_ms);
        if msg.ts_ms < armed - HISTORY_GRACE_MS {
            return None;
        }
        let id = (account.to_owned(), msg.msg_id.to_owned());
        if !self.seen.insert(id.clone()) {
            return None;
        }
        self.seen_order.push_back(id);
        while self.seen_order.len() > SEEN_CAP {
            if let Some(old) = self.seen_order.pop_front() {
                self.seen.remove(&old);
            }
        }
        let rule = crate::api_mcp::match_autoreply_rule(rules, msg.text, is_group)?;
        let reply = rule.reply_text.trim();
        if reply.is_empty() || msg.text.trim() == reply {
            return None;
        }
        let thread_key = (account.to_owned(), thread_id.to_owned());
        if self
            .last_reply
            .get(&thread_key)
            .is_some_and(|last| now_ms - last < THREAD_COOLDOWN_MS)
        {
            return None;
        }
        let recent = self.recent.entry(account.to_owned()).or_default();
        while recent.front().is_some_and(|t| now_ms - t >= 60_000) {
            recent.pop_front();
        }
        if recent.len() >= MAX_REPLIES_PER_MINUTE {
            return None;
        }
        recent.push_back(now_ms);
        self.last_reply.insert(thread_key, now_ms);
        Some(rule.reply_text)
    }
}

/// The app's gate.
pub fn gate() -> &'static std::sync::Mutex<ReplyGate> {
    static GATE: std::sync::OnceLock<std::sync::Mutex<ReplyGate>> = std::sync::OnceLock::new();
    GATE.get_or_init(|| std::sync::Mutex::new(ReplyGate::default()))
}

/// Rules file of `uin`; the old shared file when there is no usable account.
pub fn rules_path_for(uin: &str) -> PathBuf {
    if crate::account_manager::is_safe_uin(uin) {
        crate::account_manager::account_dir(uin).join(crate::api_mcp::AUTOREPLY_FILE)
    } else {
        PathBuf::from(crate::api_mcp::AUTOREPLY_FILE)
    }
}

/// Outcome of reading one rules file.
enum ReadRules {
    Rules(Vec<AutoReplyRule>),
    Missing,
    /// Present but unreadable or not valid rules: never replaced, never migrated over.
    Broken,
}

fn read_rules(path: &Path) -> ReadRules {
    match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<Vec<AutoReplyRule>>(&text) {
            Ok(rules) => ReadRules::Rules(rules),
            Err(_) => ReadRules::Broken,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => ReadRules::Missing,
        Err(_) => ReadRules::Broken,
    }
}

/// Write `text` to `path` only if `path` does not exist yet, atomically. `Ok(false)` when another
/// writer created it first.
fn write_if_absent(path: &Path, text: &[u8]) -> anyhow::Result<bool> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let staging = path.with_extension(format!("migrate-{}-{nanos}", std::process::id()));
    crate::data_dir::write_private_atomic(&staging, text)?;
    let linked = std::fs::hard_link(&staging, path);
    let _ = std::fs::remove_file(&staging);
    match linked {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Rules stored at `path`. Only when `path` does not exist does it start from a copy of the
/// rules at `legacy` (the old shared file), created without overwriting a file another writer
/// made meanwhile. A file that exists but cannot be read or parsed yields no rules (no
/// auto-reply) and is left as it is.
pub fn load_rules_at(path: &Path, legacy: &Path) -> Vec<AutoReplyRule> {
    match read_rules(path) {
        ReadRules::Rules(rules) => return rules,
        ReadRules::Broken => {
            crate::logger::log_error("auto_reply", "the account's rules file is unreadable; auto-reply is off");
            return Vec::new();
        }
        ReadRules::Missing => {}
    }
    if path == legacy {
        return Vec::new();
    }
    let ReadRules::Rules(rules) = read_rules(legacy) else {
        return Vec::new();
    };
    let created = serde_json::to_string_pretty(&rules)
        .map_err(anyhow::Error::from)
        .and_then(|text| write_if_absent(path, text.as_bytes()));
    match created {
        Ok(true) => rules,
        Ok(false) => match read_rules(path) {
            ReadRules::Rules(winner) => winner,
            _ => Vec::new(),
        },
        Err(_) => {
            crate::logger::log_error("auto_reply", "could not copy the shared rules for an account");
            rules
        }
    }
}

/// Rules of `uin`. An account without its own file starts from a copy of the old shared
/// rules (so nothing set up before stops working), saved as its own from then on.
pub fn load_rules_for(uin: &str) -> Vec<AutoReplyRule> {
    load_rules_at(&rules_path_for(uin), Path::new(crate::api_mcp::AUTOREPLY_FILE))
}

/// Save the rules of `uin` only.
pub fn save_rules_for(uin: &str, rules: &[AutoReplyRule]) -> anyhow::Result<()> {
    save_rules_at(&rules_path_for(uin), rules)
}

/// Save `rules` at `path`, replacing it.
pub fn save_rules_at(path: &Path, rules: &[AutoReplyRule]) -> anyhow::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(rules)?;
    crate::data_dir::write_private_atomic(path, text.as_bytes())
}
