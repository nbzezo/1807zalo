//! "Kho": the Cloud conversation as a list of items in folders instead of a message stream.
//!
//! Items are built on the store writer from the stored messages plus the ones only in RAM; the
//! folders live in [`crate::cloud_library`]. The library only reads messages and files them.

use std::collections::{HashMap, HashSet};

use anyhow::Result;

use super::threads::ThreadDataState;
use crate::account_manager::AccountStamp;
use crate::app_core::cloud_items::{CloudItem, CloudLibraryEvent, ItemKind, OpenTarget, Tile};
use crate::app_core::events::GuiEvent;
use crate::app_core::settings::AppSettings;
use crate::chat::{ChatMessage, Thread};
use crate::cloud_library::{CloudFolders, Folder, FolderState, ItemRef};
use crate::message_model::MessageKind;
use crate::ui_core::cloud_library::{Mark, DAY_HEIGHT, ROW_HEIGHT};
use crate::ui_core::media::photo_open_target;
use crate::ui_core::message_kind::{
    attachment_download_target, classify_attachment, is_sticker_message, is_zalo_file_or_video_message,
    is_zalo_photo_message, photo_primary_url, AttachmentKind,
};

/// Newest stored messages read into the library.
const READ_LIMIT: usize = 20_000;
/// Longest one-line title kept for an item.
const TITLE_CHARS: usize = 200;
/// The chat saves new messages in the background, so the library is read once more this long
/// after the last change.
const SETTLE_SECS: f64 = 2.0;
pub const LOADING_OLDER: &str = "Đang kiểm tra tin nhắn cũ từ máy chủ Zalo…";

fn short_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= TITLE_CHARS {
        return line;
    }
    let mut cut: String = line.chars().take(TITLE_CHARS).collect();
    cut.push('…');
    cut
}

fn non_blank(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

fn is_http(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// First web address in `text`.
fn url_in_text(text: &str) -> Option<&str> {
    let start = match (text.find("https://"), text.find("http://")) {
        (Some(a), Some(b)) => a.min(b),
        (a, b) => a.or(b)?,
    };
    let rest = &text[start..];
    Some(&rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())])
}

/// Host of `url` without `www.`.
fn domain_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.strip_prefix("www.").unwrap_or(host)
}

struct Described {
    kind: ItemKind,
    tile: Tile,
    title: String,
    source: String,
    open: OpenTarget,
    thumb: Option<String>,
}

fn describe_file(msg: &ChatMessage) -> Described {
    let attachment = classify_attachment(msg).unwrap_or(AttachmentKind::GenericFile);
    let url = attachment_download_target(msg).unwrap_or_default().to_owned();
    let name = crate::chat::resolve_attachment_file_name(
        msg.link_title.as_deref(),
        msg.text.trim(),
        msg.link_url.as_deref().unwrap_or_default(),
    );
    let (tile, label) = match attachment {
        AttachmentKind::Image => (Tile::Photo, "Ảnh"),
        AttachmentKind::Video => (Tile::Video, "Video"),
        AttachmentKind::Voice => (Tile::Voice, "Tin nhắn thoại"),
        AttachmentKind::Audio => (Tile::Voice, "Âm thanh"),
        AttachmentKind::Pdf => (Tile::Pdf, "PDF"),
        AttachmentKind::Word => (Tile::Word, "Word"),
        AttachmentKind::Excel => (Tile::Excel, "Excel"),
        AttachmentKind::PowerPoint => (Tile::PowerPoint, "PowerPoint"),
        AttachmentKind::Archive => (Tile::Archive, "Tập tin nén"),
        AttachmentKind::Text | AttachmentKind::GenericFile => (Tile::OtherFile, "Tập tin"),
    };
    let size = non_blank(msg.link_desc.as_deref())
        .filter(|s| s.len() < 24 && s.ends_with('B') && s.starts_with(|c: char| c.is_ascii_digit()));
    let title =
        non_blank(Some(&name)).or(non_blank(msg.link_title.as_deref())).map_or_else(|| label.to_owned(), short_line);
    let thumb = non_blank(msg.link_thumb.as_deref()).map(str::to_owned);
    let open = match attachment {
        _ if url.is_empty() => OpenTarget::Message,
        AttachmentKind::Image => OpenTarget::Photo { thumb: thumb.clone().unwrap_or_else(|| url.clone()), full: url },
        AttachmentKind::Video => OpenTarget::Video { url },
        AttachmentKind::Voice => OpenTarget::Message,
        _ => OpenTarget::File { url, name: title.clone() },
    };
    Described {
        kind: if matches!(tile, Tile::Photo | Tile::Video) { ItemKind::Media } else { ItemKind::File },
        tile,
        title,
        source: size.map_or_else(|| label.to_owned(), |size| format!("{label} · {size}")),
        open,
        thumb: thumb.filter(|_| matches!(tile, Tile::Photo | Tile::Video)),
    }
}

fn describe(msg: &ChatMessage) -> Option<Described> {
    let text = msg.text.trim();
    let plain = |title: String, source: &str| Described {
        kind: ItemKind::Text,
        tile: Tile::Text,
        title,
        source: source.to_owned(),
        open: OpenTarget::Message,
        thumb: None,
    };
    if is_sticker_message(msg).is_some() {
        return Some(plain("Nhãn dán".into(), "Nhãn dán"));
    }
    if is_zalo_file_or_video_message(msg) {
        return Some(describe_file(msg));
    }
    if is_zalo_photo_message(msg) {
        let thumb =
            photo_primary_url(msg).or(msg.link_thumb.as_deref()).or(msg.link_url.as_deref()).filter(|u| !u.is_empty());
        let caption = text.strip_prefix("[Hình ảnh]").unwrap_or(text);
        return Some(Described {
            kind: ItemKind::Media,
            tile: Tile::Photo,
            title: non_blank(msg.link_title.as_deref())
                .or(non_blank(Some(caption)))
                .map_or_else(|| "Hình ảnh".into(), short_line),
            source: "Ảnh".into(),
            open: thumb.map_or(OpenTarget::Message, |t| OpenTarget::Photo {
                thumb: t.to_owned(),
                full: photo_open_target(msg, t),
            }),
            thumb: thumb.map(str::to_owned),
        });
    }
    let url = msg.link_url.as_deref().filter(|u| is_http(u)).or_else(|| url_in_text(text));
    if let Some(url) = url.filter(|_| !matches!(msg.kind, MessageKind::Location | MessageKind::Contact)) {
        return Some(Described {
            kind: ItemKind::Link,
            tile: Tile::Link,
            title: short_line(non_blank(msg.link_title.as_deref()).or(non_blank(Some(text))).unwrap_or(url)),
            source: domain_of(url).to_owned(),
            open: OpenTarget::Url(url.to_owned()),
            thumb: non_blank(msg.link_thumb.as_deref()).filter(|u| is_http(u)).map(str::to_owned),
        });
    }
    let title = non_blank(Some(text)).or(non_blank(msg.link_title.as_deref()))?;
    Some(plain(short_line(title), "Văn bản"))
}

/// Turn one message into a library item; `None` for recalled, deleted, expired and system
/// messages.
pub fn classify(msg: &ChatMessage) -> Option<CloudItem> {
    let gone = matches!(msg.kind, MessageKind::Recall | MessageKind::System | MessageKind::Delete)
        || msg.text.trim_start().starts_with("[Đã thu hồi]")
        || crate::chat::is_location_tombstone_text(&msg.text)
        || msg.id.starts_with("call_")
        || msg.is_blank_placeholder();
    if gone {
        return None;
    }
    let Described { kind, tile, title, source, open, thumb } = describe(msg)?;
    let search_text = format!("{title}\n{source}\n{}", msg.text);
    Some(CloudItem {
        item: ItemRef::new(msg.storage_message_id(), &msg.client_message_id),
        message_id: msg.id.clone(),
        ts: crate::clock::normalize_ts_ms(msg.ts),
        time: crate::clock::local_datetime(msg.ts).map_or_else(|| msg.time.clone(), |t| t.format("%H:%M").to_string()),
        sender: msg.sender.clone(),
        kind,
        tile,
        sort_key: crate::vn_search::fold_vn_search(&title),
        title,
        source,
        open,
        thumb,
        search_text,
    })
}

/// Library items of `stored` and `live` messages, newest first. A live message replaces its
/// stored row, so a recall that is not saved yet already hides the item.
pub fn collect_items(stored: &[ChatMessage], live: &[ChatMessage]) -> Vec<CloudItem> {
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut seen_cli: HashSet<String> = HashSet::new();
    let mut items = Vec::new();
    for msg in live.iter().chain(stored) {
        let item = ItemRef::new(msg.storage_message_id(), &msg.client_message_id);
        let known =
            seen_ids.contains(&item.msg_id) || (!item.cli_msg_id.is_empty() && seen_cli.contains(&item.cli_msg_id));
        if known {
            continue;
        }
        items.extend(classify(msg));
        seen_ids.insert(item.msg_id);
        if !item.cli_msg_id.is_empty() {
            seen_cli.insert(item.cli_msg_id);
        }
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.ts));
    items
}

/// Folder shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    All,
    Unfiled,
    Folder(i64),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Newest,
    Oldest,
    Name,
}

impl Sort {
    pub const ALL: [Self; 3] = [Self::Newest, Self::Oldest, Self::Name];

    pub fn label(self) -> &'static str {
        match self {
            Self::Newest => "Mới nhất",
            Self::Oldest => "Cũ nhất",
            Self::Name => "Tên A–Z",
        }
    }
}

/// What the list shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewQuery {
    pub scope: Scope,
    pub kind: Option<ItemKind>,
    pub sort: Sort,
    pub text: String,
}

/// Indices into `items` (newest first) that match `query`, in its order.
pub fn visible_items(items: &[CloudItem], folders: &FolderState, query: &ViewQuery) -> Vec<usize> {
    let mut text = crate::vn_search::VnQuery::new(&query.text);
    let mut shown: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| query.kind.is_none_or(|k| k == i.kind))
        .filter(|(_, i)| match query.scope {
            Scope::All => true,
            Scope::Unfiled => folders.links.folder_of(&i.item).is_none(),
            Scope::Folder(id) => folders.links.folder_of(&i.item) == Some(id),
        })
        .filter(|(_, i)| text.matches(&i.search_text))
        .map(|(index, _)| index)
        .collect();
    match query.sort {
        Sort::Newest => {}
        Sort::Oldest => shown.reverse(),
        Sort::Name => shown.sort_by(|&a, &b| items[a].sort_key.cmp(&items[b].sort_key)),
    }
    shown
}

/// Day heading: "Hôm nay", "Hôm qua" or `dd/mm/yyyy`.
pub fn day_heading(ts: i64, today: chrono::NaiveDate) -> String {
    let Some(day) = crate::clock::local_datetime(ts).map(|t| t.date_naive()) else {
        return "Không rõ ngày".into();
    };
    if day == today {
        "Hôm nay".into()
    } else if today.pred_opt() == Some(day) {
        "Hôm qua".into()
    } else {
        day.format("%d/%m/%Y").to_string()
    }
}

/// The kinds the list can be narrowed to.
pub const KINDS: [(Option<ItemKind>, &str); 5] = [
    (None, "Tất cả"),
    (Some(ItemKind::Media), "Ảnh/Video"),
    (Some(ItemKind::File), "File"),
    (Some(ItemKind::Link), "Link"),
    (Some(ItemKind::Text), "Văn bản"),
];

pub enum Line {
    Day(String),
    Item(usize),
}

/// The filtered list with the top of every line, rebuilt only when its inputs change.
pub struct ShownItems {
    revision: u64,
    query: ViewQuery,
    today: chrono::NaiveDate,
    /// Indices of the items.
    pub items: Vec<usize>,
    pub lines: Vec<(f32, Line)>,
    pub height: f32,
}

/// What a folder name is asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameTarget {
    /// A new folder that takes these items.
    New(Vec<ItemRef>),
    Rename(i64),
}

pub struct NameDialog {
    pub target: NameTarget,
    pub text: String,
    pub error: String,
    pub saving: bool,
}

impl NameDialog {
    /// Title and confirming button.
    pub fn texts(&self) -> (&'static str, &'static str) {
        match self.target {
            NameTarget::New(_) => ("Thư mục mới", "Tạo"),
            NameTarget::Rename(_) => ("Đổi tên thư mục", "Lưu"),
        }
    }

    pub fn is_ready(&self) -> bool {
        !self.text.trim().is_empty() && !self.saving
    }
}

/// A change of the folders, with the text of its toast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderChange {
    kind: ChangeKind,
    pub told: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ChangeKind {
    Create(String, Vec<ItemRef>),
    Rename(i64, String),
    Delete(i64),
    Move(Vec<ItemRef>, Option<i64>),
}

impl FolderChange {
    /// # Errors
    /// Why the folders stay as they were.
    pub fn run(&self, folders: &CloudFolders) -> Result<()> {
        match &self.kind {
            ChangeKind::Create(name, items) if items.is_empty() => folders.create(name).map(|_| ()),
            ChangeKind::Create(name, items) => folders.create_with(name, items).map(|_| ()),
            ChangeKind::Rename(id, name) => folders.rename(*id, name),
            ChangeKind::Delete(id) => folders.delete(*id),
            ChangeKind::Move(items, folder) => folders.move_items(items, *folder),
        }
    }
}

fn moved_text(count: usize, folder: Option<&str>) -> String {
    match folder {
        Some(name) => format!("Đã chuyển {count} mục vào {name}"),
        None => format!("Đã đưa {count} mục về Chưa xếp"),
    }
}

/// Items per folder.
#[derive(Default)]
pub struct Counts {
    pub unfiled: usize,
    pub by_folder: HashMap<i64, usize>,
}

/// What to do about the messages of the conversation changing.
#[derive(Debug, PartialEq)]
pub enum Follow {
    /// The list is up to date, or on its way.
    Rest,
    /// Look again after this many seconds.
    LookAfter(f64),
    /// Read the stored messages with [`read`].
    Read,
}

/// What the user is told about an answer of the store.
#[derive(Debug, PartialEq, Eq)]
pub enum Told {
    Nothing,
    Done(String),
    Failed(String),
    /// The folder name was refused; the dialog says why.
    NameRefused,
}

/// State of the library, for one account.
#[derive(Default)]
pub struct CloudLibrary {
    pub items: Vec<CloudItem>,
    pub folders: FolderState,
    pub loaded: bool,
    pub failed: bool,
    reading: bool,
    /// Conversation and data version of the last read.
    read_for: Option<(String, u64)>,
    settle_at: Option<f64>,
    /// The store changed without the messages in memory.
    stale: bool,
    /// Bumped when items or folders change.
    revision: u64,
    pub query: ViewQuery,
    shown: Option<ShownItems>,
    selected: HashSet<ItemRef>,
    pub name_dialog: Option<NameDialog>,
    /// Folder that is deleted once the user confirms.
    pub confirm_delete: Option<Folder>,
}

/// Whether `thread_id` is the account's own Cloud conversation, whose id is `cloud_id`.
pub fn is_own_cloud(cloud_id: &str, thread_id: &str, is_group: bool) -> bool {
    !is_group && !cloud_id.is_empty() && thread_id == cloud_id
}

/// Whether the Cloud conversation shows as "Kho". A jump to one of its messages (search,
/// reminder, "Xem trong tin nhắn") always shows the messages.
pub fn is_shown(settings: &mut AppSettings, data: &ThreadDataState, thread_id: &str) -> bool {
    let jumping = data.quote_jump.as_ref().is_some_and(|jump| jump.scroll_pending && jump.thread_id == thread_id);
    if jumping {
        settings.cloud_library_view = false;
    }
    settings.cloud_library_view
}

/// Read the library of `origin` on the store writer. `live` are the messages of the conversation in memory.
pub fn read(
    origin: AccountStamp,
    thread_id: String,
    live: Vec<ChatMessage>,
    reply: impl FnOnce(GuiEvent) + Send + 'static,
) {
    let account = origin.uin.clone();
    let work = move |store: &mut crate::store::MessageStore| {
        let mut thread = Thread { id: thread_id, ..Default::default() };
        store.hydrate_history_page(&mut thread, None, READ_LIMIT)?;
        let folders = CloudFolders::new(&store.conn, &account)?.state()?;
        Ok((collect_items(&thread.messages, &live), folders))
    };
    submit(origin, work, CloudLibraryEvent::Loaded, reply);
}

/// Queue a change of the folders; the toast shows once it is saved.
pub fn change(origin: AccountStamp, change: FolderChange, reply: impl FnOnce(GuiEvent) + Send + 'static) {
    let account = origin.uin.clone();
    let work = move |store: &mut crate::store::MessageStore| {
        let folders = CloudFolders::new(&store.conn, &account)?;
        change.run(&folders)?;
        Ok((folders.state()?, change.told))
    };
    submit(origin, work, |result| CloudLibraryEvent::Changed { result }, reply);
}

fn submit<T: Send + 'static>(
    origin: AccountStamp,
    work: impl FnOnce(&mut crate::store::MessageStore) -> Result<T> + Send + 'static,
    event: impl FnOnce(Result<T, String>) -> CloudLibraryEvent + Send + 'static,
    reply: impl FnOnce(GuiEvent) + Send + 'static,
) {
    let db = crate::store::db_path_for_account(&origin.uin);
    crate::store_jobs::shared().submit_with_reply(db, "cloud_library", work, move |result| {
        reply(GuiEvent::CloudLibrary { origin, event: event(result.map_err(|e| e.to_string())) });
    });
}

impl CloudLibrary {
    /// Follow the messages of `thread_id`, whose data has this version `now` (seconds): read again
    /// when they changed, and once more after the change was saved.
    pub fn follow(&mut self, thread_id: &str, version: u64, now: f64) -> Follow {
        if self.reading {
            return Follow::Rest;
        }
        let is_read = self.read_for.as_ref().is_some_and(|(id, read)| id == thread_id && *read == version);
        let current = is_read && !std::mem::take(&mut self.stale);
        if current {
            match self.settle_at {
                Some(at) if now < at => return Follow::LookAfter((at - now).max(0.05)),
                Some(_) => {}
                None => return Follow::Rest,
            }
        }
        if self.read_for.as_ref().is_some_and(|(id, _)| id != thread_id) {
            self.loaded = false;
            self.items.clear();
            self.selected.clear();
            self.revision += 1;
        }
        self.settle_at = (!current).then_some(now + SETTLE_SECS);
        self.read_for = Some((thread_id.to_owned(), version));
        self.reading = true;
        Follow::Read
    }

    /// Messages may have changed in the store alone, as after an import: read them again.
    pub fn outdated(&mut self) {
        self.stale = true;
    }

    /// The store could not be read: do it again.
    pub fn retry(&mut self) {
        self.failed = false;
        self.read_for = None;
    }

    /// Take an answer of the store for this account.
    pub fn came(&mut self, event: CloudLibraryEvent) -> Told {
        match event {
            CloudLibraryEvent::Loaded(result) => {
                self.reading = false;
                self.failed = result.is_err();
                match result {
                    Ok((items, folders)) => {
                        let known: HashSet<&ItemRef> = items.iter().map(|i| &i.item).collect();
                        self.selected.retain(|i| known.contains(i));
                        self.items = items;
                        self.loaded = true;
                        self.install_folders(folders);
                    }
                    Err(error) => crate::logger::log_error("cloud_library", &error),
                }
                Told::Nothing
            }
            CloudLibraryEvent::Changed { result: Ok((folders, told)) } => {
                self.install_folders(folders);
                if self.name_dialog.as_ref().is_some_and(|dialog| dialog.saving) {
                    self.name_dialog = None;
                }
                Told::Done(told)
            }
            CloudLibraryEvent::Changed { result: Err(error) } => {
                match self.name_dialog.as_mut().filter(|dialog| dialog.saving) {
                    Some(dialog) => {
                        dialog.saving = false;
                        dialog.error = error;
                        Told::NameRefused
                    }
                    None => Told::Failed(error),
                }
            }
        }
    }

    fn install_folders(&mut self, folders: FolderState) {
        self.folders = folders;
        if matches!(self.query.scope, Scope::Folder(_)) && self.current_folder().is_none() {
            self.query.scope = Scope::All;
        }
        self.revision += 1;
    }

    pub fn find(&self, item: &ItemRef) -> Option<&CloudItem> {
        self.items.iter().find(|known| known.item == *item)
    }

    pub fn folder(&self, id: i64) -> Option<&Folder> {
        self.folders.folders.iter().find(|folder| folder.id == id)
    }

    /// Folder of an item, `None` while it is in none.
    pub fn folder_of(&self, item: &ItemRef) -> Option<&Folder> {
        self.folder(self.folders.links.folder_of(item)?)
    }

    pub fn current_folder(&self) -> Option<&Folder> {
        match self.query.scope {
            Scope::Folder(id) => self.folder(id),
            Scope::All | Scope::Unfiled => None,
        }
    }

    /// The folder all of `items` are in.
    pub fn shared_folder(&self, items: &[ItemRef]) -> Option<i64> {
        let folder_of = |item| self.folders.links.folder_of(item);
        let first = folder_of(items.first()?)?;
        items.iter().all(|item| folder_of(item) == Some(first)).then_some(first)
    }

    pub fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        for item in &self.items {
            match self.folders.links.folder_of(&item.item) {
                Some(id) => *counts.by_folder.entry(id).or_default() += 1,
                None => counts.unfiled += 1,
            }
        }
        counts
    }

    /// What can be shown: everything, what is in no folder, and the folders, with their sizes.
    pub fn scopes(&self) -> Vec<(Scope, String, usize)> {
        let counts = self.counts();
        let mut scopes = vec![
            (Scope::All, "Tất cả".to_owned(), self.items.len()),
            (Scope::Unfiled, "Chưa xếp".to_owned(), counts.unfiled),
        ];
        scopes.extend(self.folders.folders.iter().map(|folder| {
            let count = counts.by_folder.get(&folder.id).copied().unwrap_or(0);
            (Scope::Folder(folder.id), folder.name.clone(), count)
        }));
        scopes
    }

    pub fn is_selected(&self, item: &ItemRef) -> bool {
        self.selected.contains(item)
    }

    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    pub fn toggle(&mut self, item: &ItemRef) {
        if !self.selected.remove(item) {
            self.selected.insert(item.clone());
        }
    }

    pub fn deselect(&mut self) {
        self.selected.clear();
    }

    /// Selected items, newest first.
    pub fn selection(&self) -> Vec<ItemRef> {
        self.items.iter().map(|i| &i.item).filter(|i| self.selected.contains(*i)).cloned().collect()
    }

    /// What dragging `item` takes along.
    pub fn dragged(&self, item: &ItemRef) -> Vec<ItemRef> {
        if self.is_selected(item) {
            self.selection()
        } else {
            vec![item.clone()]
        }
    }

    pub fn move_items(&mut self, items: Vec<ItemRef>, folder: Option<i64>) -> FolderChange {
        self.selected.clear();
        let name = folder.and_then(|id| self.folder(id)).map(|folder| folder.name.as_str());
        FolderChange { told: moved_text(items.len(), name), kind: ChangeKind::Move(items, folder) }
    }

    pub fn ask_name(&mut self, target: NameTarget) {
        let text = match target {
            NameTarget::New(_) => String::new(),
            NameTarget::Rename(id) => self.folder(id).map(|folder| folder.name.clone()).unwrap_or_default(),
        };
        self.name_dialog = Some(NameDialog { target, text, error: String::new(), saving: false });
    }

    /// Save the typed folder name.
    pub fn save_name(&mut self) -> Option<FolderChange> {
        let dialog = self.name_dialog.as_mut().filter(|dialog| dialog.is_ready())?;
        dialog.saving = true;
        let name = dialog.text.clone();
        let shown = name.split_whitespace().collect::<Vec<_>>().join(" ");
        Some(match &dialog.target {
            NameTarget::New(items) => {
                if !items.is_empty() {
                    self.selected.clear();
                }
                let told = if items.is_empty() {
                    format!("Đã tạo thư mục {shown}")
                } else {
                    moved_text(items.len(), Some(&shown))
                };
                FolderChange { kind: ChangeKind::Create(name, items.clone()), told }
            }
            NameTarget::Rename(id) => {
                FolderChange { kind: ChangeKind::Rename(*id, name), told: format!("Đã đổi tên thành {shown}") }
            }
        })
    }

    /// Delete a folder: at once when it is empty, else after the user confirms.
    pub fn delete_folder(&mut self, id: i64) -> Option<FolderChange> {
        if self.counts().by_folder.contains_key(&id) {
            self.confirm_delete = self.folder(id).cloned();
            return None;
        }
        Some(Self::deletion(id))
    }

    /// The user confirmed.
    pub fn delete_confirmed(&mut self) -> Option<FolderChange> {
        self.confirm_delete.take().map(|folder| Self::deletion(folder.id))
    }

    fn deletion(id: i64) -> FolderChange {
        FolderChange { kind: ChangeKind::Delete(id), told: "Đã xóa thư mục, các mục về Chưa xếp".into() }
    }

    /// Title and text of the question before a folder is deleted.
    pub fn delete_question(&self) -> Option<(String, String)> {
        let folder = self.confirm_delete.as_ref()?;
        let count = self.counts().by_folder.get(&folder.id).copied().unwrap_or(0);
        let about = format!("{count} mục trong thư mục sẽ về Chưa xếp. Tin nhắn không bị xóa.");
        Some((format!("Xóa thư mục {}?", folder.name), about))
    }

    pub fn is_asking(&self) -> bool {
        self.name_dialog.is_some() || self.confirm_delete.is_some()
    }

    pub fn close_dialogs(&mut self) {
        self.name_dialog = None;
        self.confirm_delete = None;
    }

    /// Whether the items are shown as a grid of pictures.
    pub fn is_grid(&self) -> bool {
        self.query.kind == Some(ItemKind::Media)
    }

    /// Title and hint of an empty list.
    pub fn empty_text(&self) -> (&'static str, &'static str) {
        if !self.query.text.trim().is_empty() || self.query.kind.is_some() {
            ("Không tìm thấy mục nào", "Thử từ khóa khác hoặc chọn Tất cả.")
        } else if self.query.scope == Scope::Unfiled && !self.items.is_empty() {
            ("Mọi mục đã có thư mục", "Mục mới gửi vào Cloud sẽ hiện ở đây.")
        } else if self.query.scope == Scope::All || self.query.scope == Scope::Unfiled {
            ("Kho chưa có gì", "Gửi ảnh, file hoặc link vào Cloud của tôi để thấy ở đây.")
        } else {
            ("Thư mục này chưa có gì", "Kéo mục vào đây, hoặc bấm ⋯ ở một mục rồi chọn thư mục.")
        }
    }

    /// Match the shown items to the query on the day `today`. Returns whether they changed.
    pub fn refresh_shown(&mut self, today: chrono::NaiveDate) -> bool {
        let is_fresh = |s: &ShownItems| s.revision == self.revision && s.query == self.query && s.today == today;
        if self.shown.as_ref().is_some_and(is_fresh) {
            return false;
        }
        let items = visible_items(&self.items, &self.folders, &self.query);
        let mut lines = Vec::with_capacity(items.len() + 16);
        let mut top = 0.0;
        let mut last_day = String::new();
        for &index in &items {
            if self.query.sort != Sort::Name {
                let day = day_heading(self.items[index].ts, today);
                if day != last_day {
                    lines.push((top, Line::Day(day.clone())));
                    top += DAY_HEIGHT;
                    last_day = day;
                }
            }
            lines.push((top, Line::Item(index)));
            top += ROW_HEIGHT;
        }
        let query = self.query.clone();
        self.shown = Some(ShownItems { revision: self.revision, query, today, items, lines, height: top });
        true
    }

    /// The items to show, after [`Self::refresh_shown`].
    pub fn shown(&self) -> Option<&ShownItems> {
        self.shown.as_ref()
    }
}

/// Color and mark of an item without a picture; a link has the color of the app.
pub fn tile_mark(tile: Tile) -> Mark {
    use crate::ui_core::{lucide, tokens::fixed};
    let icon = |color, glyph| Mark { color: Some(color), text: glyph, is_icon: true };
    let word = |color, text| Mark { color: Some(color), text, is_icon: false };
    match tile {
        Tile::Photo => icon(fixed::FILE_OTHER, lucide::IMAGE),
        Tile::Video => icon(fixed::FILE_VIDEO, lucide::FILM),
        Tile::Voice => icon(fixed::FILE_OTHER, lucide::MIC),
        Tile::Word => word(fixed::FILE_WORD, "DOC"),
        Tile::Excel => word(fixed::FILE_EXCEL, "XLS"),
        Tile::PowerPoint => word(fixed::FILE_POWERPOINT, "PPT"),
        Tile::Pdf => word(fixed::FILE_PDF, "PDF"),
        Tile::Archive => word(fixed::FILE_ARCHIVE, "ZIP"),
        Tile::OtherFile => icon(fixed::FILE_OTHER, lucide::PAPERCLIP),
        Tile::Link => Mark { color: None, text: lucide::LINK, is_icon: true },
        Tile::Text => icon(fixed::FILE_OTHER, lucide::FILE_TEXT),
    }
}
