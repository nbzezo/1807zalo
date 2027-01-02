//! "Workspace nhóm": what the user keeps about a group. Their own note, saved by itself while they
//! type, how busy the group is, and the words they watch its messages for.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::chat::{ChatMessage, Thread};
use crate::group_llm::{GroupContext, LlmProvider};
use crate::group_stats::GroupStats;
use crate::llm::UnifiedProvider;
use crate::login::unix_now;
use crate::store::MessageStore;
use crate::store_reads::{watch_keyword_to_add, watch_list_lacks};
use crate::store_writes::{group_note_save_settles, StoreWriteKind};
use crate::text_norm::truncate_chars;

pub const TITLE: &str = "Workspace nhóm";
pub const MAY_READ_FILES: &str = "Cho AI đọc ảnh và tệp";
pub const MAY_READ_UNKNOWN: &str = "Không đọc được quyền riêng tư của nhóm";
pub const RETRY: &str = "Thử lại";
pub const NOTE_HINT: &str = "Ghi chú riêng cho nhóm này…";
pub const NOTE_UNREADABLE: &str = "Không tải được ghi chú (lỗi DB).";
pub const STATS: &str = "Thống kê";
pub const RECOUNT: &str = "Làm mới";
pub const RECOUNT_HINT: &str = "Tính lại thống kê";
pub const TOP_SENDERS: &str = "Top người gửi";
pub const WATCH: &str = "Theo dõi từ khóa";
pub const WATCH_HINT: &str = "Thêm từ khóa, Enter để theo dõi…";
pub const UNWATCH_HINT: &str = "Bỏ theo dõi từ khóa";
/// Told when a word is watched already, or could not be stored.
pub const WATCH_REFUSED: &str = "Từ khóa đã có hoặc lưu thất bại";
pub const MATCHES: &str = "Tin khớp mới nhất";
pub const NO_MATCHES: &str = "Chưa có tin nào khớp từ khóa.";
pub const MATCH_HINT: &str = "Nhảy tới tin nhắn";
pub const SUMMARIZE: &str = "✨ Tóm tắt nhóm";
pub const SUMMARIZING: &str = "⏳ Đang tóm tắt nhóm…";
pub const SUMMARY: &str = "Tóm tắt";
/// Shown below the button, as the messages leave the app.
pub const SUMMARY_ABOUT: &str =
    "Gửi 30 tin gần nhất, ghi chú và thống kê của nhóm tới mô hình AI đặt ở Cài đặt → Tiện ích. Nếu để trống ở đó thì dùng cấu hình opencode, hoặc Ollama trên máy.";
pub const COPY: &str = "Sao chép";
pub const SUMMARY_COPIED: &str = "Đã sao chép tóm tắt";
pub const NOTHING_TO_SUM_UP: &str = "Nhóm chưa có tin nhắn nào để tóm tắt.";
const SUMMARY_UNREADABLE: &str = "Không đọc được tin nhắn của nhóm (lỗi DB).";
const SET_UP_AI: &str = "Kiểm tra lại ở Cài đặt → Tiện ích → Cấu hình mô hình AI.";

const TYPING: &str = "Đang nhập…";
const SAVE_FAILED: &str = "Lưu thất bại, sẽ thử lại";
/// Pause in typing after which the note is saved.
const SAVE_AFTER: Duration = Duration::from_secs(1);
/// Time before a failed save is tried again.
const SAVE_AGAIN_AFTER: Duration = Duration::from_secs(3);
/// Time the numbers are shown before they are counted again.
const COUNT_AGAIN_AFTER: Duration = Duration::from_secs(30);
/// Groups whose numbers are kept.
const COUNTED_GROUPS: usize = 24;
const MATCHES_SHOWN: usize = 10;
const PREVIEW_CHARS: usize = 48;
const SENDERS_SHOWN: usize = 5;
const NAME_CHARS: usize = 18;
/// Tallest and lowest bar of a day, in points.
const BAR: (f32, f32) = (22.0, 2.0);

#[derive(Default)]
struct Group {
    note: String,
    /// The stored note is here: only then it may be changed.
    known: bool,
    reading: bool,
    /// Something else than the user wrote the note since it was read.
    outdated: bool,
    /// The note was changed while it was being read, so what comes is older.
    overtaken: bool,
    unreadable: bool,
    /// Last change of the note that is not stored yet.
    edited_at: Option<Instant>,
    saving: bool,
    failed_at: Option<Instant>,
    /// How far the saving is, in words.
    state: String,
    keywords: Vec<String>,
    /// Word being typed.
    word: String,
    stats: Option<(Instant, GroupStats)>,
    counting: bool,
    /// The last summary, or why there is none.
    summary: Option<Result<String, String>>,
    summarizing: bool,
}

impl Group {
    /// Time until the note has to be saved, if it changed.
    fn saves_in(&self, now: Instant) -> Option<Duration> {
        let edited = self.edited_at.filter(|_| !self.saving)?;
        let left = |since: Instant, wait: Duration| wait.saturating_sub(now.saturating_duration_since(since));
        let retry = self.failed_at.map_or(Duration::ZERO, |at| left(at, SAVE_AGAIN_AFTER));
        Some(left(edited, SAVE_AFTER).max(retry))
    }

    fn save(&mut self, thread_id: &str) -> StoreWriteKind {
        self.saving = true;
        self.failed_at = None;
        StoreWriteKind::GroupNote { thread_id: thread_id.to_owned(), text: self.note.clone(), updated_at: unix_now() }
    }
}

/// What to do with a word the user wants to watch for.
#[derive(Debug, PartialEq, Eq)]
pub enum Watch {
    /// Nothing was typed.
    Nothing,
    /// It is watched already.
    Refused,
    /// Store it, and read the list again.
    Add(String),
}

/// The groups looked at since the account was opened.
#[derive(Default)]
pub struct GroupWorkspace {
    groups: HashMap<String, Group>,
}

impl GroupWorkspace {
    fn group(&mut self, id: &str) -> &mut Group {
        self.groups.entry(id.to_owned()).or_default()
    }

    /// The group is on screen. Whether its note and words have to be read, which starts now.
    pub fn read_due(&mut self, id: &str) -> bool {
        let group = self.group(id);
        let due = !group.reading && !group.unreadable && (!group.known || group.outdated);
        if due {
            group.reading = true;
            (group.outdated, group.overtaken) = (false, false);
        }
        due
    }

    /// The stored note and words came. A note the user is changing stays as it is.
    pub fn came(&mut self, id: &str, stored: Result<(String, Vec<String>), String>) {
        let Some(group) = self.groups.get_mut(id) else { return };
        group.reading = false;
        match stored {
            Ok((note, keywords)) => {
                if group.edited_at.is_none() && !group.overtaken {
                    group.note = note;
                }
                group.keywords = keywords;
                group.known = true;
                group.unreadable = false;
            }
            Err(error) => {
                crate::logger::log_error("group_workspace::read", &error);
                group.unreadable = !group.known;
            }
        }
    }

    /// Read again after that failed.
    pub fn read_again(&mut self, id: &str) {
        self.group(id).unreadable = false;
    }

    /// A script or an agent may have written the note.
    pub fn may_have_changed(&mut self, id: &str) {
        if let Some(group) = self.groups.get_mut(id) {
            group.outdated = true;
        }
    }

    pub fn is_unreadable(&self, id: &str) -> bool {
        self.groups.get(id).is_some_and(|group| group.unreadable)
    }

    /// The note, once it was read.
    pub fn note(&self, id: &str) -> Option<&str> {
        self.groups.get(id).filter(|group| group.known).map(|group| group.note.as_str())
    }

    /// How far the saving of the note is, in words, or nothing.
    pub fn note_state(&self, id: &str) -> &str {
        self.groups.get(id).map_or("", |group| &group.state)
    }

    /// The user changed the note. Before the stored one was read this does nothing, as saving it
    /// would replace that.
    pub fn type_note(&mut self, id: &str, text: String, now: Instant) {
        let Some(group) = self.groups.get_mut(id).filter(|group| group.known && group.note != text) else { return };
        group.note = text;
        group.edited_at = Some(now);
        (group.overtaken, group.saving) = (true, false);
        group.state = TYPING.to_owned();
    }

    /// The notes to save now. One of a group that is not in `threads` waits: the conversation may be
    /// on its way out, and nothing about it may be stored again.
    pub fn saves_due(&mut self, threads: &[Thread], now: Instant) -> Vec<StoreWriteKind> {
        self.saves(threads, |group| group.saves_in(now) == Some(Duration::ZERO))
    }

    /// Every note that is not stored yet, to save without waiting: the user goes away.
    pub fn flush(&mut self, threads: &[Thread]) -> Vec<StoreWriteKind> {
        self.saves(threads, |group| group.edited_at.is_some())
    }

    fn saves(&mut self, threads: &[Thread], due: impl Fn(&Group) -> bool) -> Vec<StoreWriteKind> {
        let due = self.groups.iter_mut().filter(|(id, group)| due(group) && threads.iter().any(|t| t.id == **id));
        due.map(|(id, group)| group.save(id)).collect()
    }

    /// Time until [`Self::saves_due`] has something to save.
    pub fn next_save(&self, threads: &[Thread], now: Instant) -> Option<Duration> {
        let waits =
            |(id, group): (&String, &Group)| group.saves_in(now).filter(|_| threads.iter().any(|t| t.id == *id));
        self.groups.iter().filter_map(waits).min()
    }

    /// The note `text` was stored, or not. What was typed since is still to be saved.
    pub fn saved(&mut self, id: &str, text: &str, stored: bool, now: Instant) {
        let Some(group) = self.groups.get_mut(id) else { return };
        group.saving = false;
        if !stored {
            group.failed_at = Some(now);
            group.state = SAVE_FAILED.to_owned();
        } else if group.edited_at.is_some() && group_note_save_settles(text, Some(&group.note)) {
            group.edited_at = None;
            group.state = format!("Đã lưu {}", crate::clock::message_time(unix_now().saturating_mul(1000)));
        }
    }

    pub fn keywords(&self, id: &str) -> &[String] {
        self.groups.get(id).map_or(&[], |group| &group.keywords)
    }

    /// The word being typed.
    pub fn word(&self, id: &str) -> &str {
        self.groups.get(id).map_or("", |group| &group.word)
    }

    pub fn type_word(&mut self, id: &str, word: String) {
        self.group(id).word = word;
    }

    /// Watch for the word that was typed.
    pub fn watch(&mut self, id: &str) -> Watch {
        let group = self.group(id);
        if group.word.trim().is_empty() {
            return Watch::Nothing;
        }
        let Some(word) = watch_keyword_to_add(&group.keywords, &group.word) else { return Watch::Refused };
        group.keywords.push(word.clone());
        group.keywords.sort();
        group.word.clear();
        Watch::Add(word)
    }

    pub fn unwatch(&mut self, id: &str, word: &str) {
        if let Some(group) = self.groups.get_mut(id) {
            let word = word.trim().to_lowercase();
            group.keywords.retain(|known| known.trim().to_lowercase() != word);
        }
    }

    /// The words were read again after `added` was stored, or one was taken away. Returns what to
    /// tell the user, if anything.
    pub fn watched(&mut self, id: &str, added: Option<&str>, stored: Result<Vec<String>, ()>) -> Option<&'static str> {
        let lost = added.is_some_and(|word| stored.as_ref().map_or(true, |words| watch_list_lacks(words, word)));
        if let (Some(group), Ok(words)) = (self.groups.get_mut(id), stored) {
            group.keywords = words;
        }
        lost.then_some(WATCH_REFUSED)
    }

    /// Whether the messages have to be counted, which starts now.
    pub fn count_due(&mut self, id: &str, now: Instant) -> bool {
        let group = self.group(id);
        let fresh = group.stats.as_ref().is_some_and(|(at, _)| now.saturating_duration_since(*at) < COUNT_AGAIN_AFTER);
        let due = !fresh && !group.counting;
        group.counting |= due;
        due
    }

    pub fn counted(&mut self, id: &str, stats: GroupStats, now: Instant) {
        if let Some(group) = self.groups.get_mut(id) {
            group.counting = false;
            group.stats = Some((now, stats));
        }
    }

    pub fn stats(&self, id: &str) -> Option<&GroupStats> {
        self.groups.get(id)?.stats.as_ref().map(|(_, stats)| stats)
    }

    /// The user wants them counted again.
    pub fn recount(&mut self, id: &str) {
        self.group(id).stats = None;
    }

    /// The user wants a summary. Whether to ask for one, which starts now.
    pub fn start_summary(&mut self, id: &str) -> bool {
        !std::mem::replace(&mut self.group(id).summarizing, true)
    }

    /// The summary came, or why there is none. One of a conversation deleted meanwhile is dropped.
    pub fn summarized(&mut self, id: &str, summary: Result<String, String>) {
        if let Some(group) = self.groups.get_mut(id) {
            group.summarizing = false;
            group.summary = Some(summary);
        }
    }

    pub fn is_summarizing(&self, id: &str) -> bool {
        self.groups.get(id).is_some_and(|group| group.summarizing)
    }

    pub fn summary(&self, id: &str) -> Option<&Result<String, String>> {
        self.groups.get(id)?.summary.as_ref()
    }

    /// Let go of numbers that were not looked at for long, but not of those of `open`.
    pub fn compact(&mut self, open: Option<&str>) {
        let mut counted: Vec<_> =
            self.groups.iter().filter_map(|(id, group)| Some((group.stats.as_ref()?.0, id.clone()))).collect();
        counted.sort();
        let extra = counted.len().saturating_sub(COUNTED_GROUPS);
        for (_, id) in counted.into_iter().filter(|(_, id)| Some(id.as_str()) != open).take(extra) {
            self.group(&id).stats = None;
        }
    }

    /// The conversation was deleted: a note that is not stored yet must not come back either.
    pub fn forget_thread(&mut self, id: &str) {
        self.groups.remove(id);
    }
}

/// A message with a watched word.
#[derive(Debug, PartialEq, Eq)]
pub struct Match {
    pub msg_id: String,
    /// Who wrote it and when, and below that how it starts.
    pub text: String,
}

/// The newest messages with one of the `keywords`.
pub fn matches(messages: &[ChatMessage], keywords: &[String]) -> Vec<Match> {
    let words: Vec<String> = keywords.iter().map(|word| word.to_lowercase()).filter(|word| !word.is_empty()).collect();
    let has_word = |msg: &&ChatMessage| {
        let text = msg.text.to_lowercase();
        words.iter().any(|word| text.contains(word))
    };
    let shown = |msg: &ChatMessage| {
        let mut preview: String = msg.text.chars().take(PREVIEW_CHARS).collect();
        if preview.len() < msg.text.len() {
            preview.push('…');
        }
        Match { msg_id: msg.id.clone(), text: format!("{} · {}\n{preview}", msg.sender, msg.time) }
    };
    messages.iter().rev().filter(has_word).take(MATCHES_SHOWN).map(shown).collect()
}

pub fn totals_line(stats: &GroupStats) -> String {
    format!("Tổng {} tin · 7 ngày {} tin", stats.total, stats.last_7d)
}

pub fn kinds_line(stats: &GroupStats) -> String {
    format!("Ảnh {} · File {} · Link {} · Voice {}", stats.photos, stats.files, stats.links, stats.voices)
}

pub fn peak_line(stats: &GroupStats) -> String {
    match stats.peak_hour {
        Some(hour) => format!("Giờ sôi động: {hour:02}h ({} tin)", stats.peak_hour_count),
        None => "Giờ sôi động: —".to_owned(),
    }
}

/// Who wrote most, and how many messages.
pub fn top_senders(stats: &GroupStats) -> impl Iterator<Item = (String, usize)> + '_ {
    let shown = |(name, count): &(String, usize)| (truncate_chars(name, NAME_CHARS).into_owned(), *count);
    stats.top_senders.iter().take(SENDERS_SHOWN).map(shown)
}

/// Heights of the bars of the last seven days in points, today last, or `None` without messages.
pub fn bar_heights(stats: &GroupStats) -> Option<[f32; 7]> {
    let most = stats.daily.iter().max().copied().filter(|most| *most > 0)?;
    Some(stats.daily.map(|count| (count as f32 / most as f32 * BAR.0).max(BAR.1)))
}

/// Count the messages of a group, stored and loaded. Opens the store: not for the UI thread.
pub fn count_group(uin: &str, thread: Option<&Thread>) -> GroupStats {
    let store = MessageStore::open(&crate::store::db_path_for_account(uin)).ok();
    crate::group_stats::compute_group_stats(store.as_ref(), thread)
}

/// Have the AI model the user set up sum a group up, or say why not. Opens the store and waits for
/// the network: not for the UI thread.
///
/// # Errors
/// Returns what to tell the user.
pub fn summarize_group(uin: &str, threads: &[Thread], group_id: &str) -> Result<String, String> {
    let context = {
        let store = MessageStore::open(&crate::store::db_path_for_account(uin)).map_err(|error| {
            crate::logger::log_error("group_workspace::summary", &error.to_string());
            SUMMARY_UNREADABLE.to_owned()
        })?;
        crate::group_llm::build_group_context(&store, threads, group_id)
    };
    let provider = UnifiedProvider::from_saved();
    if provider.ep.is_stub() {
        return Err(format!("Chưa nhập đủ Base URL và tên model. {SET_UP_AI}"));
    }
    let text = summarize_with(&provider, &context)?;
    Ok(format!("{text}\n\n— {} · {}", provider.ep.model, provider.ep.base_url))
}

/// Ask `provider` to sum up `context`. Nothing is asked about a group without messages.
///
/// # Errors
/// Returns what to tell the user.
pub fn summarize_with(provider: &impl LlmProvider, context: &GroupContext) -> Result<String, String> {
    if context.recent_messages.iter().all(|message| message.text.trim().is_empty()) {
        return Err(NOTHING_TO_SUM_UP.to_owned());
    }
    let text = provider.summarize(context).map_err(|error| match error.downcast_ref::<reqwest::Error>() {
        Some(error) if error.is_timeout() => "Mô hình AI trả lời quá lâu, hãy thử lại.".to_owned(),
        Some(error) if error.is_connect() => format!("Không kết nối được mô hình AI. {SET_UP_AI}"),
        _ => format!("Mô hình AI báo lỗi: {error}"),
    })?;
    let text = text.trim();
    if text.is_empty() {
        return Err("Mô hình AI không trả lời gì, hãy thử lại.".to_owned());
    }
    Ok(text.to_owned())
}

/// Store whether an AI may read the photos and files of a group, and note that in its log.
///
/// # Errors
/// Returns the SQLite error of the setting. One of the log is only logged.
pub fn store_may_read_files(store: &mut MessageStore, thread_id: &str, allowed: bool) -> anyhow::Result<()> {
    let value = if allowed { "true" } else { "false" };
    store.thread_kv_set(thread_id, crate::thread_script::PRIVACY_KEY, value)?;
    let note = format!("GUI set llm_read_attachments={allowed}");
    if let Err(error) = store.push_script_log(thread_id, "privacy", "info", &note) {
        crate::logger::log_error("group_workspace::privacy", &error.to_string());
    }
    Ok(())
}
