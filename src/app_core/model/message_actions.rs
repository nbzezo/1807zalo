//! What the user does to a message from its menu: share, pin, keep, and see who reacted.

use std::cmp::Reverse;
use std::collections::HashMap;

use super::threads::ThreadDataState;
use crate::account_manager::AccountStamp;
use crate::app_core::worker::WorkerCmd;
use crate::chat::{is_placeholder_thread_name, ChatMessage, Thread};
use crate::clock::normalize_ts_ms;
use crate::labels::{matches_any, Label};
use crate::message_model::MessageKind;
use crate::pin_pending::{PinSend, PinState, PinTracker, Settle};
use crate::reactions::ReactionSummary;
use crate::text_norm::truncate_chars;
use crate::ui_core::lucide;
use crate::vn_search::NameQuery;

/// Told when a pinned message could not be pinned on the board of the group.
pub fn pin_failed(why: &str) -> String {
    format!("⚠️ Không ghim được tin nhắn: {why}")
}

/// Told once the server answered whether a message was shared, and whether it was.
pub fn shared_with(name: &str, error: Option<&str>) -> (String, bool) {
    match error {
        None => (format!("Đã chuyển tiếp tới {name}"), true),
        Some(why) => (format!("Chuyển tiếp tới {name} thất bại: {why}"), false),
    }
}

/// Which conversations the share dialog lists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ShareTab {
    #[default]
    Recent,
    Groups,
    Friends,
}

impl ShareTab {
    pub const ALL: [Self; 3] = [Self::Recent, Self::Groups, Self::Friends];

    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Gần đây",
            Self::Groups => "Nhóm trò chuyện",
            Self::Friends => "Bạn bè",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareKind {
    Photo,
    Sticker,
    File,
    Text,
}

impl ShareKind {
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Photo => lucide::IMAGE,
            Self::Sticker => lucide::SMILE,
            Self::File => lucide::FILE_TEXT,
            Self::Text => lucide::FORWARD,
        }
    }
}

/// What of a shared message the dialog shows.
#[derive(Debug, PartialEq, Eq)]
pub struct SharePreview {
    pub kind: ShareKind,
    pub title: String,
    pub detail: Option<String>,
}

/// A conversation the message can go to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareTarget {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub is_group: bool,
    pub is_cloud: bool,
    /// Colors of its labels.
    pub labels: Vec<[u8; 3]>,
}

/// A message about to be shared, and with whom.
#[derive(Debug, Clone)]
pub struct Share {
    pub message: ChatMessage,
    pub filter: String,
    pub tab: ShareTab,
    /// Labels the list is narrowed to.
    pub labels: Vec<i64>,
    pub picked: Vec<String>,
    /// Sent after the message.
    pub note: String,
}

impl Share {
    pub fn new(message: ChatMessage) -> Self {
        let (filter, note) = Default::default();
        Self { message, filter, tab: ShareTab::default(), labels: Vec::new(), picked: Vec::new(), note }
    }

    pub fn preview(&self) -> SharePreview {
        const PHOTO: &str = "[Hình ảnh]";
        const FILE: &str = "[Tập tin]";
        let (msg, text) = (&self.message, self.message.text.trim());
        let detail = |mark: &str| {
            let rest = text.strip_prefix(mark).map(str::trim).filter(|rest| !rest.is_empty());
            rest.map(|rest| truncate_chars(rest, 64).into_owned())
        };
        let (kind, title, detail) = if msg.kind == MessageKind::Photo || text.starts_with(PHOTO) {
            (ShareKind::Photo, "Chia sẻ hình ảnh".to_owned(), detail(PHOTO))
        } else if msg.sticker_id.is_some() || msg.kind == MessageKind::Sticker {
            (ShareKind::Sticker, "Chia sẻ nhãn dán".to_owned(), None)
        } else if msg.kind == MessageKind::File || text.starts_with(FILE) {
            (ShareKind::File, "Chia sẻ tập tin".to_owned(), detail(FILE))
        } else {
            (ShareKind::Text, truncate_chars(text, 72).into_owned(), None)
        };
        SharePreview { kind, title, detail }
    }

    /// Conversations listed, the ones last talked in first. `locked`: hidden, without its PIN.
    pub fn targets(
        &self,
        threads: &[Thread],
        (catalog, by_thread): (&[Label], &HashMap<String, Vec<i64>>),
        locked: impl Fn(&Thread) -> bool,
    ) -> Vec<ShareTarget> {
        let query = self.filter.trim();
        let (names, id_query) = (NameQuery::new(query), query.to_lowercase());
        let mut found: Vec<_> = threads
            .iter()
            .filter_map(|t| {
                let is_cloud = t.name.contains("Cloud của tôi");
                let is_active = !t.messages.is_empty() || !t.preview.trim().is_empty() || is_cloud;
                let is_nameless = is_placeholder_thread_name(&t.name, &t.id);
                let in_tab = match self.tab {
                    ShareTab::Recent => true,
                    ShareTab::Groups => t.is_group,
                    ShareTab::Friends => !(t.is_group || is_cloud || t.presentation.is_oa == Some(true)),
                };
                let attached = by_thread.get(&t.id).map_or(&[][..], Vec::as_slice);
                let is_wanted = query.is_empty() || names.matches(&t.name) || t.id.to_lowercase().contains(&id_query);
                let is_listed = in_tab && is_wanted && (is_active || !is_nameless);
                if !is_listed || !matches_any(attached, &self.labels) || locked(t) {
                    return None;
                }
                let last = t.messages.last().map_or(0, |m| normalize_ts_ms(m.ts));
                let dots = catalog.iter().filter(|label| attached.contains(&label.id));
                let target = ShareTarget {
                    id: t.id.clone(),
                    name: t.name.clone(),
                    avatar: t.avatar.clone(),
                    is_group: t.is_group,
                    is_cloud,
                    labels: dots.map(|label| label.color).collect(),
                };
                Some(((!is_cloud, !is_active, is_nameless, Reverse(last)), target))
            })
            .collect();
        found.sort_by(|(a, one), (b, other)| a.cmp(b).then_with(|| one.name.cmp(&other.name)));
        found.into_iter().map(|(_, target)| target).collect()
    }

    pub fn toggle(&mut self, id: &str) {
        match self.picked.iter().position(|picked| picked == id) {
            Some(at) => drop(self.picked.remove(at)),
            None => self.picked.push(id.to_owned()),
        }
    }

    pub fn button(&self) -> String {
        match self.picked.len() {
            0 => "Chia sẻ".to_owned(),
            count => format!("Chia sẻ ({count})"),
        }
    }

    /// What the worker has to do, and what the user is told. `None` when nobody picked is left.
    pub fn send(&self, threads: &[Thread], origin: &AccountStamp) -> Option<(Vec<WorkerCmd>, String)> {
        let picked = self.picked.iter().filter_map(|id| threads.iter().find(|t| t.id == *id));
        let picked: Vec<_> = picked.collect();
        let told = match picked.as_slice() {
            [] => return None,
            [one] => format!("Đang chuyển tiếp tới {}…", one.name),
            all => format!("Đang chuyển tiếp tới {} hội thoại…", all.len()),
        };
        let note = self.note.trim();
        let commands = picked.into_iter().flat_map(|t| {
            let shared = WorkerCmd::Forward {
                origin: origin.clone(),
                target_id: t.id.clone(),
                target_is_group: t.is_group,
                msg: self.message.clone(),
                target_name: t.name.clone(),
            };
            let noted = (!note.is_empty()).then(|| WorkerCmd::SendMessage {
                origin: origin.clone(),
                client_id: None,
                to_id: t.id.clone(),
                text: note.to_owned(),
                is_group: t.is_group,
                mentions: Vec::new(),
            });
            std::iter::once(shared).chain(noted)
        });
        Some((commands.collect(), told))
    }
}

/// Someone who reacted, or the reactions nobody is known for.
#[derive(Debug, PartialEq, Eq)]
pub struct Reactor {
    /// `None`: it is not known who.
    pub who: Option<(String, Option<String>)>,
    /// Each emoji and how often.
    pub emoji: Vec<(String, u64)>,
}

impl Reactor {
    pub fn name(&self) -> &str {
        self.who.as_ref().map_or("Chưa rõ người thả", |(name, _)| name)
    }
}

/// Reactions of one kind.
#[derive(Debug, PartialEq, Eq)]
pub struct ReactionTab {
    pub kind: i32,
    pub emoji: String,
    pub count: u64,
}

/// Who reacted to a message. Only people Zalo reported are named.
#[derive(Debug, PartialEq, Eq)]
pub struct Reactors {
    pub total: u64,
    pub tabs: Vec<ReactionTab>,
    /// The kind shown, `None` for all of them.
    pub tab: Option<i32>,
    pub rows: Vec<Reactor>,
}

/// The people whose pictures stand beside the reactions of a message.
#[derive(Debug, Default, PartialEq)]
pub struct ReactorFaces {
    /// Name and picture.
    pub people: Vec<(String, Option<String>)>,
    /// Reactions of anybody else.
    pub others: u64,
}

/// The account in use: its id, name and picture.
#[derive(Clone, Copy)]
pub struct Me<'a> {
    pub uin: &'a str,
    pub name: &'a str,
    pub avatar: Option<&'a str>,
}

/// What a message is asked to be on the board of the group.
pub struct PinAsked {
    pub pinned: bool,
    /// The call to make now; without one it follows the answer awaited.
    pub command: Option<WorkerCmd>,
}

impl PinAsked {
    pub fn told(&self) -> &'static str {
        if self.pinned {
            "Đang ghim tin nhắn lên bảng tin nhóm…"
        } else {
            "Đang bỏ ghim tin nhắn…"
        }
    }
}

/// Something an answer about a pinned message leads to.
#[derive(Default)]
pub struct PinSettled {
    /// The message is shown differently.
    pub changed: bool,
    pub command: Option<WorkerCmd>,
}

fn pin_command(thread: &Thread, msg: &ChatMessage, send: PinSend, origin: &AccountStamp) -> WorkerCmd {
    WorkerCmd::PinMessage {
        origin: origin.clone(),
        thread_id: thread.id.clone(),
        is_group: thread.is_group,
        msg: msg.clone(),
        pin: send.pin,
        topic_id: send.topic_id,
        seq: send.seq,
    }
}

/// Remember in the store that a message is starred, which lists it among the saved ones.
pub fn save_star(uin: &str, thread_id: &str, msg_id: &str, starred: bool) {
    let (thread_id, msg_id) = (thread_id.to_owned(), msg_id.to_owned());
    let db = crate::store::db_path_for_account(uin);
    crate::store_jobs::shared().submit(db, "gui::star_saved", move |store| {
        if starred {
            store.save_message_item(&msg_id, &thread_id, crate::login::unix_now()).map(drop)
        } else {
            store.unsave_message_item(&msg_id).map(drop)
        }
    });
}

impl ThreadDataState {
    /// The message with this id and time.
    pub fn message(&self, thread_id: &str, msg_id: &str, ts: i64) -> Option<(&Thread, &ChatMessage)> {
        let thread = self.threads.iter().find(|t| t.id == thread_id)?;
        thread.messages.iter().find(|m| m.id == msg_id && m.ts == ts).map(|msg| (thread, msg))
    }

    fn message_mut(&mut self, thread_id: &str, wanted: impl Fn(&ChatMessage) -> bool) -> Option<&mut ChatMessage> {
        self.thread_mut(thread_id)?.messages.iter_mut().find(|m| wanted(m))
    }

    /// The message is not among the saved ones any more. Returns its conversation, when it is loaded.
    pub fn unstar(&mut self, msg_id: &str) -> Option<String> {
        self.threads.iter_mut().find_map(|thread| {
            let msg = thread.messages.iter_mut().find(|msg| msg.id == msg_id)?;
            msg.is_starred = false;
            Some(thread.id.clone())
        })
    }

    /// Star a message or no longer. Returns which.
    pub fn toggle_star(&mut self, thread_id: &str, msg_id: &str, ts: i64) -> Option<bool> {
        let msg = self.message_mut(thread_id, |m| m.id == msg_id && m.ts == ts)?;
        msg.is_starred = !msg.is_starred;
        Some(msg.is_starred)
    }

    /// Show a message as pinned, or no longer, before the server agrees.
    pub fn toggle_pin(
        &mut self,
        pins: &mut PinTracker,
        (thread_id, msg_id, ts): (&str, &str, i64),
        origin: &AccountStamp,
    ) -> Option<PinAsked> {
        let msg = self.message_mut(thread_id, |m| m.id == msg_id && m.ts == ts)?;
        let shown = PinState { pinned: msg.is_pinned, topic_id: msg.board_topic_id.clone() };
        let send = pins.toggle(thread_id, msg_id, shown);
        msg.is_pinned = pins.desired(thread_id, msg_id).unwrap_or(!msg.is_pinned);
        let pinned = msg.is_pinned;
        let (thread, msg) = self.message(thread_id, msg_id, ts)?;
        Some(PinAsked { pinned, command: send.map(|send| pin_command(thread, msg, send, origin)) })
    }

    /// Take over what became of pinning a message.
    pub fn settle_pin(
        &mut self,
        pins: &mut PinTracker,
        (thread_id, msg_id): (&str, &str),
        settle: Settle,
        origin: &AccountStamp,
    ) -> PinSettled {
        match settle {
            Settle::Ignore => PinSettled::default(),
            Settle::Apply(state) => {
                if let Some(msg) = self.message_mut(thread_id, |m| m.id == msg_id) {
                    msg.is_pinned = state.pinned;
                    msg.board_topic_id = state.topic_id;
                }
                PinSettled { changed: true, command: None }
            }
            Settle::Next(send) => {
                let thread = self.threads.iter().find(|t| t.id == thread_id);
                let found = thread.and_then(|t| Some((t, t.messages.iter().find(|m| m.id == msg_id)?)));
                let command = found.map(|(thread, msg)| pin_command(thread, msg, send, origin));
                if command.is_none() {
                    pins.forget(thread_id, msg_id);
                }
                PinSettled { changed: false, command }
            }
        }
    }

    /// Name and picture of someone who reacted, as far as what is loaded tells.
    fn known_reactor(&self, thread: &Thread, id: &str, me: Me) -> Option<(String, Option<String>)> {
        if id == "0" || (!me.uin.is_empty() && id == me.uin) {
            let name = if me.name.is_empty() { "Bạn" } else { me.name };
            return Some((name.to_owned(), me.avatar.map(str::to_owned)));
        }
        let loaded = self.group_members_map.get(&thread.id).into_iter().flatten();
        let mut members = loaded.chain(&thread.presentation.members);
        if let Some(member) = members.find(|m| m.id == id && !m.name.is_empty()) {
            return Some((member.name.clone(), member.avatar.clone()));
        }
        let person = self.threads.iter().find(|t| !t.is_group && t.id == id)?;
        Some((person.name.clone(), person.avatar.clone()))
    }

    /// The first `most` people known to have reacted to `msg`, and how many reactions are not theirs.
    pub fn reactor_faces(&self, thread: &Thread, msg: &ChatMessage, most: usize, me: Me) -> ReactorFaces {
        let mut kinds: Vec<&ReactionSummary> = msg.reaction_summaries.iter().filter(|s| s.count > 0).collect();
        kinds.sort_by_key(|s| Reverse(s.count));
        let mut ids: Vec<&str> = Vec::new();
        let mut people = Vec::new();
        for id in kinds.iter().flat_map(|kind| &kind.reactor_ids) {
            if people.len() == most {
                break;
            }
            if !ids.contains(&id.as_str()) {
                if let Some(person) = self.known_reactor(thread, id, me) {
                    ids.push(id);
                    people.push(person);
                }
            }
        }
        let theirs = kinds.iter().map(|kind| {
            let given = kind.reactor_ids.iter().filter(|id| ids.contains(&id.as_str()));
            given.map(|id| kind.reactor_counts.get(id).copied().unwrap_or(1)).sum::<u64>()
        });
        let theirs = theirs.sum();
        let total = crate::ui_core::message_text::reaction_counts(msg).1;
        ReactorFaces { people, others: total.saturating_sub(theirs) }
    }

    /// Who reacted to a message, of one kind of reaction if `tab` names one it has.
    pub fn reactors(&self, thread_id: &str, msg_id: &str, tab: Option<i32>, me: Me) -> Option<Reactors> {
        let thread = self.threads.iter().find(|t| t.id == thread_id)?;
        let msg = thread.messages.iter().find(|m| m.id == msg_id)?;
        let mut kinds: Vec<&ReactionSummary> = msg.reaction_summaries.iter().filter(|s| s.count > 0).collect();
        kinds.sort_by_key(|s| Reverse(s.count));
        let tab = tab.filter(|kind| kinds.iter().any(|s| s.r_type == Some(*kind)));
        let (mut rows, mut places, mut unknown): (Vec<Reactor>, HashMap<&str, usize>, Vec<_>) = Default::default();
        for kind in kinds.iter().filter(|s| tab.is_none() || s.r_type == tab) {
            let emoji = kind.display_emoji().to_string();
            let mut known = 0;
            for id in &kind.reactor_ids {
                let count = kind.reactor_counts.get(id).copied().unwrap_or(1);
                known += count;
                let at = *places.entry(id).or_insert_with(|| {
                    rows.push(Reactor { who: Some(self.known_reactor(thread, id, me).unwrap_or_else(|| ("Người dùng Zalo".to_owned(), None))), emoji: Vec::new() });
                    rows.len() - 1
                });
                if let Some(row) = rows.get_mut(at) {
                    row.emoji.push((emoji.clone(), count));
                }
            }
            if kind.count > known {
                unknown.push((emoji, kind.count - known));
            }
        }
        if !unknown.is_empty() {
            rows.push(Reactor { who: None, emoji: unknown });
        }
        let tabs = kinds.iter().filter_map(|s| {
            s.r_type.map(|kind| ReactionTab { kind, emoji: s.display_emoji().to_string(), count: s.count })
        });
        Some(Reactors { total: kinds.iter().map(|s| s.count).sum(), tabs: tabs.collect(), tab, rows })
    }
}
