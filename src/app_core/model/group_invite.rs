//! "Thêm thành viên" and "Tạo nhóm": the friends picked for a group, and what became of the request.

use std::collections::HashSet;

use super::threads::ThreadDataState;
use crate::app_core::worker::WorkerCmd;
use crate::chat::Thread;
use crate::group_create::CreatedGroup;
use crate::group_invite::{candidates, Candidate, InviteOutcome};
use crate::text_norm::truncate_chars;

const ADD_TITLE: &str = "Thêm thành viên";
pub const CREATE_TITLE: &str = "Tạo nhóm";
pub const NAME: &str = "Tên nhóm";
pub const NAME_HINT: &str = "Để trống thì lấy tên các thành viên";
pub const SEARCH_HINT: &str = "Tìm bạn bè theo tên";
pub const SEARCH_NAME: &str = "Tìm bạn bè để thêm";
/// Shown while no friend can be offered: what, and why.
const NOBODY: &str = "Không có bạn bè phù hợp";
pub const CLOSE: &str = "Đóng";
/// People a new group needs besides the user.
const FEWEST: usize = 2;
/// Longest name made of the names of the members, in characters.
const MADE_NAME: usize = 60;
const NOT_SENT: &str = "Không gửi được yêu cầu. Hãy thử lại.";

/// The account that invites.
#[derive(Clone, Copy)]
pub struct Host<'a> {
    pub uin: &'a str,
    pub send2me_id: &'a str,
    pub friend_ids: &'a HashSet<String>,
}

/// What the offered friends were listed from: the search text, then how many conversations, locked
/// ones, friends and members there were.
type ListKey = (String, [usize; 4]);

/// The open dialog.
#[derive(Debug, Default)]
pub struct GroupInvite {
    /// Empty for a new group.
    pub group_id: String,
    pub group_name: String,
    pub query: String,
    /// Id and name of the picked friends, in order.
    pub selected: Vec<(String, String)>,
    pub sending: bool,
    pub error: String,
    pub rows: Vec<Candidate>,
    rows_key: Option<ListKey>,
}

impl GroupInvite {
    pub fn new(group_id: &str, group_name: &str) -> Self {
        Self { group_id: group_id.to_owned(), group_name: group_name.to_owned(), ..Self::default() }
    }

    /// A new group, with `first` picked already.
    pub fn create(first: Option<(String, String)>) -> Self {
        Self { selected: first.into_iter().collect(), ..Self::default() }
    }

    pub fn is_new(&self) -> bool {
        self.group_id.is_empty()
    }

    pub fn title(&self) -> &'static str {
        if self.is_new() {
            CREATE_TITLE
        } else {
            ADD_TITLE
        }
    }

    /// Shown while no friend can be offered: what, and why.
    pub fn nobody(&self) -> (&'static str, &'static str) {
        (
            NOBODY,
            if self.is_new() {
                "Chỉ hiện bạn bè trên Zalo."
            } else {
                "Chỉ hiện bạn bè chưa ở trong nhóm."
            },
        )
    }

    /// The typed name of the new group, or one made of the names of its members.
    fn new_name(&self) -> String {
        let typed = self.group_name.trim();
        if !typed.is_empty() {
            return typed.to_owned();
        }
        let names: Vec<&str> = self.selected.iter().map(|(_, name)| name.trim()).collect();
        truncate_chars(&names.join(", "), MADE_NAME).into_owned()
    }

    /// List the friends again if something changed. `locked` tells hidden conversations whose PIN
    /// was not given; nothing shows that they exist.
    pub fn refresh(&mut self, data: &ThreadDataState, host: Host, locked: impl Fn(&Thread) -> bool) {
        let members = data.group_members_map.get(&self.group_id).map(Vec::as_slice).unwrap_or_default();
        let locked: HashSet<&str> = data.threads.iter().filter(|t| locked(t)).map(|t| t.id.as_str()).collect();
        let counts = [data.threads.len(), locked.len(), host.friend_ids.len(), members.len()];
        let key = (self.query.clone(), counts);
        if self.rows_key.as_ref() == Some(&key) {
            return;
        }
        self.rows = candidates(&data.threads, host.friend_ids, members, host.uin, host.send2me_id, &self.query);
        self.rows.retain(|row| !locked.contains(row.id.as_str()));
        self.selected.retain(|(id, _)| !members.iter().any(|member| member.id == *id));
        self.rows_key = Some(key);
    }

    pub fn picked(&self, id: &str) -> bool {
        self.selected.iter().any(|(picked, _)| picked == id)
    }

    /// Pick a friend, or no longer.
    pub fn toggle(&mut self, id: &str, name: &str) {
        if self.picked(id) {
            self.selected.retain(|(picked, _)| picked != id);
        } else {
            self.selected.push((id.to_owned(), name.to_owned()));
        }
    }

    pub fn group_line(&self) -> String {
        if self.is_new() {
            return format!("Chọn ít nhất {FEWEST} người");
        }
        format!("Nhóm: {}", truncate_chars(&self.group_name, 40))
    }

    pub fn button(&self) -> String {
        match (self.sending, self.is_new()) {
            (true, true) => "Đang tạo…".to_owned(),
            (true, false) => "Đang thêm…".to_owned(),
            (false, true) => format!("{CREATE_TITLE} ({})", self.selected.len()),
            (false, false) => format!("Thêm ({})", self.selected.len()),
        }
    }

    pub fn is_ready(&self) -> bool {
        self.selected.len() >= if self.is_new() { FEWEST } else { 1 } && !self.sending
    }

    /// The request for the picked friends.
    pub fn command(&self, uin: &str, activation_gen: u64) -> WorkerCmd {
        let uin = uin.to_owned();
        let user_ids = self.selected.iter().map(|(id, _)| id.clone()).collect();
        if self.is_new() {
            return WorkerCmd::CreateGroup { uin, activation_gen, name: self.new_name(), user_ids };
        }
        WorkerCmd::InviteToGroup { uin, activation_gen, group_id: self.group_id.clone(), user_ids }
    }

    /// The worker took the request, or did not.
    pub fn asked(&mut self, sent: bool) {
        self.sending = sent;
        self.error = if sent { String::new() } else { NOT_SENT.to_owned() };
    }
}

/// What the user is told of an invitation.
#[derive(Debug, PartialEq, Eq)]
pub enum InviteTold {
    /// Everyone was asked.
    Done(String),
    /// Somebody was refused.
    Refused(String),
    /// Nothing was sent; `None` when the dialog shows why.
    Failed(Option<String>),
}

/// Take the answer to the request for a new group, which [`GroupInvite::create`] asked for. The dialog
/// closes, or shows why it did not work.
pub fn create_answered(
    dialog: &mut Option<GroupInvite>,
    result: Result<&CreatedGroup, String>,
    threads: &[Thread],
) -> InviteTold {
    let asked = dialog.as_mut().filter(|dialog| dialog.sending && dialog.is_new());
    match result {
        Ok(group) => {
            let picked = asked.map(|dialog| std::mem::take(&mut dialog.selected));
            if picked.is_some() {
                *dialog = None;
            }
            if group.rejected.is_empty() {
                return InviteTold::Done(format!("Đã tạo nhóm: {}", group.name));
            }
            let picked = picked.unwrap_or_default();
            let refused = group.rejected.iter().map(|(id, code)| {
                let name = picked.iter().find(|(known, _)| known == id).map(|(_, name)| name.clone());
                let name = name.unwrap_or_else(|| name_in(threads, id));
                if code.is_empty() {
                    name
                } else {
                    format!("{name} (mã {code})")
                }
            });
            let refused = refused.collect::<Vec<_>>().join(", ");
            InviteTold::Refused(format!("Đã tạo nhóm: {}. Không thêm được: {refused}.", group.name))
        }
        Err(why) => failed(asked, format!("Không tạo được nhóm: {why}")),
    }
}

fn name_in(threads: &[Thread], id: &str) -> String {
    let friend = threads.iter().find(|thread| !thread.is_group && thread.id == id);
    friend.map_or_else(|| "Người dùng Zalo".to_owned(), |friend| friend.name.clone())
}

fn failed(asked: Option<&mut GroupInvite>, text: String) -> InviteTold {
    let Some(dialog) = asked else { return InviteTold::Failed(Some(text)) };
    dialog.sending = false;
    dialog.error = text;
    InviteTold::Failed(None)
}

/// Take the answer to an invitation to `group_id`. The dialog that asked closes, or shows why it did
/// not work. The members of the group are to be read again unless it failed.
pub fn invite_answered(
    dialog: &mut Option<GroupInvite>,
    group_id: &str,
    result: Result<InviteOutcome, String>,
    threads: &[Thread],
) -> InviteTold {
    let asked = dialog.as_mut().filter(|dialog| dialog.sending && dialog.group_id == group_id);
    match result {
        Ok(outcome) => {
            if asked.is_some() {
                *dialog = None;
            }
            let text = outcome.summary(|id| name_in(threads, id));
            if outcome.rejected.is_empty() {
                InviteTold::Done(text)
            } else {
                InviteTold::Refused(text)
            }
        }
        Err(why) => failed(asked, format!("Không thêm được thành viên: {why}")),
    }
}
