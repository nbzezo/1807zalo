//! The panel with the details of the open conversation: what is folded, what was shared in it and
//! the words of its rows.

use std::collections::HashSet;

use super::own_names;
use super::threads::ThreadDataState;
use crate::app_core::settings::AppSettings;
use crate::app_core::textures::thumb_cache_key;
use crate::app_core::worker::WorkerCmd;
use crate::chat::{
    is_zalo_photo_cdn_url, resolve_attachment_file_name, ChatMessage, FriendshipStatus, SidebarMember, Thread,
    VanishSetting, VANISH_DURATIONS,
};
use crate::text_norm::nfc;
use crate::ui_core::chat_header::{HeaderTone, Peer};
use crate::ui_core::lucide;
use crate::ui_core::media::photo_open_target;
use crate::ui_core::message_kind::{
    attachment_download_target, is_sticker_message, is_zalo_file_or_video_message, is_zalo_photo_message,
    photo_primary_url,
};
use crate::ui_core::tokens::{fixed, Rgb};
use crate::ui_core::workspace_layout::drawer_open_after_mode_change;
use crate::vn_search::NameQuery;

pub const SYNCING: &str = "Đang đồng bộ lịch sử hội thoại…";
/// The same, from the round button of a person.
pub const SYNCING_ALL: &str = "Đang đồng bộ dữ liệu hội thoại…";
/// The button that drops the name the user gave.
pub const NAME_FROM_ZALO: &str = "Dùng lại tên từ Zalo";
/// Who sees the new name of a group: the choices, and what each means.
pub const FOR_ALL: &str = "Cả nhóm";
pub const FOR_ME: &str = "Chỉ mình bạn";
pub const SEEN_BY_ALL: &str = "Mọi thành viên thấy tên mới, cả trên điện thoại.";
pub const SEEN_BY_ME: &str = "Chỉ đổi trong ứng dụng này, người khác không thấy.";
pub const NOT_RENAMED: &str = "Không đổi được tên nhóm";
pub const NOT_LOADED: &str = "Chưa tải tin nhắn gốc — hãy tải thêm lịch sử rồi thử lại.";
/// Row of the right-click menu of a photo, file or link.
pub const TO_MESSAGE: &str = "Đi đến tin nhắn";
pub const ID_COPIED: &str = "Đã sao chép ID hội thoại vào bộ nhớ tạm";

/// Pinned messages the board lists.
pub const PINNED_SHOWN: usize = 4;
/// Members the panel lists itself. The others are on a page of their own.
pub const MEMBERS_SHOWN: usize = 5;

/// Shared groups the panel lists before "Xem tất cả".
pub const COMMON_SHOWN: usize = 3;

/// A page that fills the panel in place of the details.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfoPage {
    Members,
    /// What the leaders of a group change.
    Manage,
    /// Who was kept out of it.
    Blocked,
}

/// A part of the panel that folds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Members,
    /// Groups shared with the person.
    Common,
    /// People who ask to join the group.
    Waiting,
    Board,
    Media,
    Files,
    Links,
    Drive,
    Security,
    Scripts,
}

impl Section {
    fn starts_open(self) -> bool {
        !matches!(self, Self::Drive | Self::Scripts)
    }

    pub fn title(self, is_group: bool) -> &'static str {
        match self {
            Self::Members => "Thành viên nhóm",
            Self::Common => "Nhóm chung",
            Self::Waiting => "Chờ duyệt vào nhóm",
            Self::Board if is_group => "Bảng tin nhóm",
            Self::Board => "Bảng tin hội thoại",
            Self::Media => "Ảnh/Video",
            Self::Files => "File",
            Self::Links => "Link",
            Self::Drive => "Lưu tệp lên Drive",
            Self::Security => "Thiết lập bảo mật",
            Self::Scripts => "Tự động hóa & Script",
        }
    }

    /// What stands in place of a list with nothing in it.
    pub fn empty(self) -> &'static str {
        match self {
            Self::Common => "Chưa có nhóm chung",
            Self::Files => "Chưa có File được chia sẻ trong hội thoại này",
            Self::Links => "Chưa có Link được chia sẻ trong hội thoại này",
            _ => "Chưa có Ảnh/Video được chia sẻ trong hội thoại này",
        }
    }

    /// Rows a list shows, before and after "Xem tất cả".
    fn shown(self, all: bool) -> usize {
        match (self, all) {
            (Self::Media, false) => 4,
            (Self::Media, true) => 40,
            (Self::Common, false) => COMMON_SHOWN,
            (Self::Common, true) => usize::MAX,
            (_, false) => 3,
            (_, true) => 30,
        }
    }
}

/// A new name being typed for a conversation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Renaming {
    pub thread_id: String,
    pub text: String,
    /// The name is for all members of the group, not only for the user.
    pub for_all: bool,
    /// Zalo was asked to rename the group.
    pub sending: bool,
}

/// What the rename of a group asks of the worker, or why it asks nothing.
#[derive(Debug, PartialEq, Eq)]
pub enum GroupName {
    /// The group and its new name.
    Ask(String, String),
    /// It is called so already.
    Same,
    /// Nothing was typed, or the last request is on its way.
    Wait,
}

/// State of the panel. Each conversation keeps what was folded in it.
#[derive(Debug, Default)]
pub struct ThreadInfo {
    pub open: bool,
    /// Whether it lay over the chat when last drawn.
    overlay: Option<bool>,
    folded: HashSet<(String, Section)>,
    whole: HashSet<(String, Section)>,
    /// Conversations whose "Ghi chú, ghim, bình chọn" row was opened.
    notes: HashSet<String>,
    pub renaming: Option<Renaming>,
    pub member_query: String,
    /// The page that fills the panel, and its group.
    page: Option<(String, InfoPage)>,
}

impl ThreadInfo {
    pub fn new(open: bool) -> Self {
        Self { open, ..Self::default() }
    }

    /// The panel is about to be drawn, over the chat or beside it. `saved` is whether the user wants
    /// it beside the chat.
    pub fn place(&mut self, overlay: bool, saved: bool) {
        if self.overlay != Some(overlay) {
            self.open = drawer_open_after_mode_change(self.overlay, overlay, self.open, saved);
            self.overlay = Some(overlay);
        }
    }

    /// Whether it is open over the chat, where Escape closes it.
    pub fn covers_chat(&self) -> bool {
        self.open && self.overlay == Some(true)
    }

    /// Open or close it. Returns what to keep in the settings, if anything.
    pub fn show(&mut self, open: bool) -> Option<bool> {
        self.open = open;
        if !open {
            self.page = None;
        }
        (self.overlay != Some(true)).then_some(open)
    }

    pub fn is_open(&self, thread_id: &str, section: Section) -> bool {
        self.folded.contains(&(thread_id.to_owned(), section)) != section.starts_open()
    }

    pub fn fold(&mut self, thread_id: &str, section: Section) {
        flip(&mut self.folded, (thread_id.to_owned(), section));
    }

    /// Whether the whole list of `section` is shown.
    pub fn is_whole(&self, thread_id: &str, section: Section) -> bool {
        self.whole.contains(&(thread_id.to_owned(), section))
    }

    pub fn show_whole(&mut self, thread_id: &str, section: Section) {
        flip(&mut self.whole, (thread_id.to_owned(), section));
    }

    /// Fill the panel with `page` of the group `thread_id`.
    pub fn go_to(&mut self, thread_id: &str, page: InfoPage) {
        self.page = Some((thread_id.to_owned(), page));
        self.member_query.clear();
    }

    /// Leave the page for the one it was opened from.
    pub fn go_back(&mut self) {
        self.page =
            self.page.take().filter(|(_, page)| *page == InfoPage::Blocked).map(|(id, _)| (id, InfoPage::Manage));
        self.member_query.clear();
    }

    pub fn page_of(&self, thread_id: &str) -> Option<InfoPage> {
        self.page.as_ref().filter(|(id, _)| id == thread_id).map(|(_, page)| *page)
    }

    pub fn shows_members(&self, thread_id: &str) -> bool {
        self.page_of(thread_id) == Some(InfoPage::Members)
    }

    /// Rows of the list of `section` to show.
    pub fn limit(&self, thread_id: &str, section: Section) -> usize {
        section.shown(self.is_whole(thread_id, section))
    }

    pub fn toggle_notes(&mut self, thread_id: &str) {
        flip(&mut self.notes, thread_id.to_owned());
    }

    pub fn shows_notes(&self, thread_id: &str) -> bool {
        self.notes.contains(thread_id)
    }

    /// Text of the new name while `thread_id` is being renamed.
    pub fn new_name(&mut self, thread_id: &str) -> Option<&mut String> {
        self.renaming.as_mut().filter(|renaming| renaming.thread_id == thread_id).map(|renaming| &mut renaming.text)
    }

    /// The pencil was clicked. `at_zalo` is the name others see, when the user gave another one.
    /// Returns the text to start from if a name is being typed now. A group is renamed for everybody
    /// unless the user says otherwise.
    pub fn toggle_renaming(&mut self, thread: &Thread, at_zalo: Option<&str>) -> Option<String> {
        let stops = self.new_name(&thread.id).is_some();
        let text = if thread.is_group { at_zalo.unwrap_or(&thread.name) } else { &thread.name };
        self.renaming = (!stops).then(|| Renaming {
            thread_id: thread.id.clone(),
            text: text.to_owned(),
            for_all: thread.is_group,
            sending: false,
        });
        (!stops).then(|| text.to_owned())
    }

    /// Choose who sees the new name of the group `thread`. `typed` is what the field holds. Returns
    /// the name to start from instead, unless the user wrote something else already.
    pub fn rename_for(&mut self, for_all: bool, thread: &Thread, at_zalo: Option<&str>, typed: &str) -> Option<String> {
        let renaming =
            self.renaming.as_mut().filter(|renaming| renaming.thread_id == thread.id && !renaming.sending)?;
        let of = |for_all: bool| if for_all { at_zalo.unwrap_or(&thread.name) } else { thread.name.as_str() };
        let untouched = typed == of(renaming.for_all);
        renaming.for_all = for_all;
        untouched.then(|| of(for_all).to_owned())
    }

    /// Ask for the typed name of `thread_id` for all its members, who see `now` today.
    pub fn group_name(&mut self, thread_id: &str, now: &str) -> GroupName {
        let Some(renaming) = self.renaming.as_mut().filter(|renaming| renaming.thread_id == thread_id) else {
            return GroupName::Wait;
        };
        let name = nfc(renaming.text.trim()).into_owned();
        if name.is_empty() || renaming.sending {
            return GroupName::Wait;
        }
        if name == now {
            self.renaming = None;
            return GroupName::Same;
        }
        renaming.sending = true;
        GroupName::Ask(thread_id.to_owned(), name)
    }

    /// The request for a new name of `thread_id` ended. What is typed stays if it did not work.
    pub fn group_named(&mut self, thread_id: &str, worked: bool) {
        if let Some(renaming) = self.renaming.as_mut().filter(|r| r.thread_id == thread_id && r.sending) {
            renaming.sending = false;
            if worked {
                self.renaming = None;
            }
        }
    }

    /// Give `thread_id` of account `uin` the typed name. Returns the words for the user; an empty
    /// name changes nothing.
    pub fn rename(
        &mut self,
        thread_id: &str,
        threads: &mut [Thread],
        settings: &mut AppSettings,
        uin: &str,
    ) -> Option<String> {
        let renaming = self.renaming.take_if(|renaming| renaming.thread_id == thread_id)?;
        let name = renaming.text.trim();
        let thread = threads.iter_mut().find(|thread| thread.id == thread_id).filter(|_| !name.is_empty())?;
        own_names::give(settings, uin, thread, name);
        Some(format!("Đã cập nhật tên hội thoại: {name}"))
    }

    /// Show the name from Zalo again. Returns the words for the user.
    pub fn take_name_back(
        &mut self,
        thread_id: &str,
        threads: &mut [Thread],
        settings: &mut AppSettings,
        uin: &str,
    ) -> Option<String> {
        let thread = threads.iter_mut().find(|thread| thread.id == thread_id)?;
        let told = own_names::take_back(settings, uin, thread)?;
        self.renaming = None;
        Some(told)
    }

    /// A person is listed under another id now.
    pub(super) fn follow(&mut self, from: &str, to: &str) {
        for sections in [&mut self.folded, &mut self.whole] {
            let kept: Vec<_> = sections.extract_if(|(id, _)| id == from).collect();
            sections.extend(kept.into_iter().map(|(_, section)| (to.to_owned(), section)));
        }
        if self.notes.remove(from) {
            self.notes.insert(to.to_owned());
        }
        if let Some(renaming) = self.renaming.as_mut().filter(|renaming| renaming.thread_id == from) {
            to.clone_into(&mut renaming.thread_id);
        }
    }

    /// `thread_id` was deleted.
    pub fn forget_thread(&mut self, thread_id: &str) {
        self.folded.retain(|(id, _)| id != thread_id);
        self.whole.retain(|(id, _)| id != thread_id);
        self.notes.remove(thread_id);
        self.page.take_if(|(id, _)| id == thread_id);
        self.renaming.take_if(|renaming| renaming.thread_id == thread_id);
    }
}

/// Put `key` in, or take it out. Returns whether it is in now.
fn flip<K: std::hash::Hash + Eq>(set: &mut HashSet<K>, key: K) -> bool {
    if set.remove(&key) {
        return false;
    }
    set.insert(key)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedPhoto {
    pub msg_id: String,
    pub key: String,
    pub thumb: String,
    pub full: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedFile {
    pub msg_id: String,
    pub name: String,
    pub url: String,
    pub badge: FileBadge,
    pub about: String,
    pub time: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedLink {
    pub msg_id: String,
    pub title: String,
    pub url: String,
    pub domain: String,
    pub time: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedMessage {
    pub id: String,
    pub sender: String,
    pub text: String,
    pub time: String,
}

/// Coloured square of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileBadge {
    Word,
    Excel,
    PowerPoint,
    Pdf,
    Video,
    Archive,
    Other,
}

impl FileBadge {
    fn of(name: &str, msg: &ChatMessage) -> Self {
        let lower = name.to_ascii_lowercase();
        let ends = |endings: &[&str]| endings.iter().any(|ending| lower.ends_with(ending));
        if ends(&[".doc", ".docx"]) {
            Self::Word
        } else if ends(&[".xls", ".xlsx", ".csv"]) {
            Self::Excel
        } else if ends(&[".ppt", ".pptx"]) {
            Self::PowerPoint
        } else if ends(&[".pdf"]) {
            Self::Pdf
        } else if ends(&[".mp4", ".mov", ".mkv", ".webm"])
            || msg.link_src.as_deref() == Some("Video Zalo")
            || msg.text.trim().starts_with("[Video]")
        {
            Self::Video
        } else if ends(&[".zip", ".rar", ".7z"]) {
            Self::Archive
        } else {
            Self::Other
        }
    }

    /// Letters or the icon in the square. `None` is the triangle of a video.
    pub fn mark(self) -> Option<&'static str> {
        match self {
            Self::Word => Some("DOC"),
            Self::Excel => Some("XLS"),
            Self::PowerPoint => Some("PPT"),
            Self::Pdf => Some("PDF"),
            Self::Archive => Some("ZIP"),
            Self::Video => None,
            Self::Other => Some(lucide::FILE_TEXT),
        }
    }

    pub fn color(self) -> Rgb {
        match self {
            Self::Word => fixed::FILE_WORD,
            Self::Excel => fixed::FILE_EXCEL,
            Self::PowerPoint => fixed::FILE_POWERPOINT,
            Self::Pdf => fixed::FILE_PDF,
            Self::Video => fixed::FILE_VIDEO,
            Self::Archive => fixed::FILE_ARCHIVE,
            Self::Other => fixed::FILE_OTHER,
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Self::Word => "Word",
            Self::Excel => "Excel",
            Self::PowerPoint => "PowerPoint",
            Self::Pdf => "PDF",
            Self::Video => "Video",
            Self::Archive => "Nén",
            Self::Other => "Tập tin",
        }
    }
}

/// What the loaded messages of a conversation hold for the panel, newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shared {
    pub photos: Vec<SharedPhoto>,
    pub files: Vec<SharedFile>,
    pub links: Vec<SharedLink>,
    pub pinned: Vec<PinnedMessage>,
}

impl Shared {
    pub fn of(messages: &[ChatMessage]) -> Self {
        let newest = || messages.iter().rev();
        Self {
            photos: newest().filter_map(photo).take(Section::Media.shown(true)).collect(),
            files: newest().filter_map(file).take(Section::Files.shown(true)).collect(),
            links: newest().filter_map(link).take(Section::Links.shown(true)).collect(),
            pinned: newest().filter(|msg| msg.is_pinned).map(pinned).collect(),
        }
    }

    /// Whether `section` holds more than it lists at first.
    pub fn has_more(&self, section: Section) -> bool {
        let count = match section {
            Section::Media => self.photos.len(),
            Section::Files => self.files.len(),
            _ => self.links.len(),
        };
        count > section.shown(false)
    }

    /// Words of the row that opens the notes.
    pub fn notes_row(&self) -> String {
        if self.pinned.is_empty() {
            "Ghi chú, ghim, bình chọn".to_owned()
        } else {
            format!("Ghi chú, ghim ({}), bình chọn", self.pinned.len())
        }
    }
}

fn some_text(text: &Option<String>) -> Option<&str> {
    text.as_deref().filter(|text| !text.trim().is_empty())
}

fn photo(msg: &ChatMessage) -> Option<SharedPhoto> {
    let text = msg.text.trim();
    let is_photo = is_zalo_photo_message(msg)
        || msg.link_src.as_deref() == Some("Hình ảnh Zalo")
        || text == "[Hình ảnh]"
        || text.starts_with("[Hình ảnh] ");
    if !is_photo || is_sticker_message(msg).is_some() {
        return None;
    }
    let thumb = photo_primary_url(msg).or(msg.link_thumb.as_deref()).or(msg.link_url.as_deref());
    let thumb = thumb.filter(|url| !url.is_empty())?;
    Some(SharedPhoto {
        msg_id: msg.id.clone(),
        key: thumb_cache_key(thumb),
        thumb: thumb.to_owned(),
        full: photo_open_target(msg, thumb),
        title: msg.link_title.clone().unwrap_or_else(|| "Hình ảnh đã chia sẻ".to_owned()),
    })
}

fn file(msg: &ChatMessage) -> Option<SharedFile> {
    if !is_zalo_file_or_video_message(msg) {
        return None;
    }
    let link = msg.link_url.as_deref().unwrap_or_default();
    let mut name = resolve_attachment_file_name(msg.link_title.as_deref(), msg.text.trim(), link);
    if name.trim().is_empty() {
        name = some_text(&msg.link_title).unwrap_or(msg.text.trim()).to_owned();
    }
    let badge = FileBadge::of(&name, msg);
    Some(SharedFile {
        msg_id: msg.id.clone(),
        url: attachment_download_target(msg).unwrap_or_default().to_owned(),
        badge,
        about: some_text(&msg.link_desc).filter(|about| about.len() < 24).unwrap_or(badge.kind()).to_owned(),
        time: msg.time.clone(),
        name,
    })
}

fn link(msg: &ChatMessage) -> Option<SharedLink> {
    if is_sticker_message(msg).is_some() || is_zalo_photo_message(msg) || is_zalo_file_or_video_message(msg) {
        return None;
    }
    let is_web = |url: &&str| url.starts_with("http://") || url.starts_with("https://");
    let url = msg.link_url.as_deref().filter(is_web).or_else(|| {
        let text = msg.text.trim();
        let from = &text[text.find("https://").or_else(|| text.find("http://"))?..];
        from.split(char::is_whitespace).next()
    })?;
    if is_zalo_photo_cdn_url(url) {
        return None;
    }
    let host = url.split_once("://").map_or(url, |(_, rest)| rest).split('/').next().unwrap_or("link");
    Some(SharedLink {
        msg_id: msg.id.clone(),
        title: some_text(&msg.link_title).unwrap_or(url).to_owned(),
        url: url.to_owned(),
        domain: host.trim_start_matches("www.").to_owned(),
        time: msg.time.clone(),
    })
}

fn pinned(msg: &ChatMessage) -> PinnedMessage {
    PinnedMessage { id: msg.id.clone(), sender: msg.sender.clone(), text: msg.text.clone(), time: msg.time.clone() }
}

/// Who the conversation is with, under its name.
pub fn about(peer: Peer, online: Option<&(bool, String)>) -> (String, HeaderTone) {
    use HeaderTone::{Accent, Muted, Online, Secondary, Stranger, Warning};
    let (text, tone) = match peer {
        Peer::Group => ("Nhóm đang hoạt động", Online),
        Peer::Cloud => ("Lưu trữ đám mây cá nhân", Accent),
        Peer::System => ("Tài khoản hệ thống · OA", Accent),
        Peer::Own => ("Tài khoản của bạn", Accent),
        Peer::Person(FriendshipStatus::Friend) => {
            return match online.filter(|(_, when)| !when.is_empty()) {
                Some((now, when)) => {
                    (format!("{} Đã kết bạn · {when}", lucide::CHECK), if *now { Online } else { Secondary })
                }
                None => (format!("{} Đã kết bạn", lucide::CHECK), Secondary),
            }
        }
        Peer::Person(FriendshipStatus::IncomingPending) => ("📩 Đã gửi lời mời kết bạn cho bạn", Accent),
        Peer::Person(FriendshipStatus::OutgoingPending) => ("⏳ Đã gửi lời mời kết bạn", Warning),
        Peer::Person(FriendshipStatus::Stranger) => ("Người lạ · Chưa kết bạn", Stranger),
        Peer::Person(FriendshipStatus::Unknown) => ("Đang kiểm tra kết bạn…", Muted),
    };
    (text.to_owned(), tone)
}

/// State of the disappearing messages.
pub fn vanish_line(vanish: Option<&VanishSetting>) -> String {
    let Some(secs) = vanish.map(|vanish| vanish.duration_sec).filter(|secs| *secs > 0) else {
        return "Đang tắt · Chỉ ẩn phía bạn".to_owned();
    };
    match VANISH_DURATIONS.iter().find(|(lasts, _)| *lasts == secs) {
        Some((_, label)) => format!("Đang bật ({label}) · Chỉ ẩn phía bạn"),
        None => format!("Đang bật ({secs} giây) · Chỉ ẩn phía bạn"),
    }
}

/// The id of a conversation, short enough for its row.
pub fn short_id(id: &str) -> String {
    let count = id.chars().count();
    if count <= 10 {
        return id.to_owned();
    }
    let (start, end): (String, String) = (id.chars().take(4).collect(), id.chars().skip(count - 4).collect());
    format!("{start}...{end}")
}

/// Role of a member, and whether it is the one of the owner.
pub fn role_name(member: &SidebarMember) -> Option<(&'static str, bool)> {
    match member.role.as_str() {
        "creator" => Some(("Trưởng nhóm", true)),
        "admin" => Some(("Phó nhóm", false)),
        _ => None,
    }
}

/// The owner of the group and the deputies first, everybody else as they came.
pub fn leaders_first(members: &mut [SidebarMember]) {
    members.sort_by_key(|member| match role_name(member) {
        Some((_, owner)) => usize::from(!owner),
        None => 2,
    });
}

/// Members of the open group, as far as they are known.
pub fn members<'a>(data: &'a ThreadDataState, thread: &'a Thread) -> &'a [SidebarMember] {
    data.group_members_map.get(&thread.id).map_or(&thread.presentation.members, |members| members)
}

pub fn matching<'a>(members: &'a [SidebarMember], query: &str) -> Vec<&'a SidebarMember> {
    let query = query.trim().to_lowercase();
    let name = NameQuery::new(&query);
    let fits = |member: &&SidebarMember| query.is_empty() || name.matches(&member.name) || member.id.contains(&query);
    members.iter().filter(fits).collect()
}

impl ThreadDataState {
    /// The user wants messages to go after `duration_sec`, or with 0 no longer.
    pub fn choose_vanish(&mut self, thread_id: &str, duration_sec: i64) {
        if duration_sec > 0 {
            self.vanish_user_disabled.remove(thread_id);
        } else {
            self.vanish_user_disabled.insert(thread_id.to_owned());
        }
    }
}

/// Read the messages of a conversation over from the server and this machine.
pub fn sync_again(data: &mut ThreadDataState, thread_id: &str) -> Option<[WorkerCmd; 2]> {
    let thread = data.threads.iter().find(|thread| thread.id == thread_id)?;
    let (is_group, have) = (thread.is_group, thread.messages.len());
    for known in [
        &mut data.history_reached_start,
        &mut data.history_local_end,
        &mut data.hydrated_threads,
        &mut data.hydrating_threads,
    ] {
        known.remove(thread_id);
    }
    let group_id = thread_id.to_owned();
    Some([WorkerCmd::RefreshThreads, WorkerCmd::LoadGroupHistory { group_id, is_group, have, user_initiated: true }])
}
