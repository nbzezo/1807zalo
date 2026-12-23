//! "Kho": the Cloud conversation as a list of items in folders instead of a message stream.
//!
//! Items are built on the store writer from the stored messages plus the ones only in RAM; the
//! folders live in [`crate::cloud_library`]. The view only reads messages and files them.

use std::collections::HashSet;

use super::controls::{self, NavItem, NavMark};
use super::messages::{
    attachment_download_target, classify_attachment, is_sticker_message, is_zalo_file_or_video_message,
    is_zalo_photo_message, photo_open_target, photo_primary_url, AttachmentKind,
};
use super::*;
use crate::cloud_library::{CloudFolders, Folder, FolderState, ItemRef};
use crate::message_model::MessageKind;

/// Newest stored messages read into the library.
const READ_LIMIT: usize = 20_000;
/// Longest one-line title kept for an item.
const TITLE_CHARS: usize = 200;
/// The chat saves new messages in the background, so the library is read once more this long
/// after the last change.
const SETTLE_SECS: f64 = 2.0;
const SIDE_WIDTH: f32 = 220.0;
/// Below this width the folder column becomes a menu above the list.
const NARROW_WIDTH: f32 = 640.0;
const ROW_HEIGHT: f32 = 60.0;
const DAY_HEIGHT: f32 = 34.0;
const FOOTER_HEIGHT: f32 = 76.0;
const CELL_MIN_WIDTH: f32 = 150.0;
const CELL_THUMB_HEIGHT: f32 = 112.0;
const CELL_HEIGHT: f32 = CELL_THUMB_HEIGHT + 44.0;
const CELL_GAP: f32 = 12.0;
const THUMB: f32 = 44.0;
const SELECTION_BAR: f32 = 44.0;
const CHECK: f32 = 18.0;

/// Which chip an item belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Media,
    File,
    Link,
    Text,
}

/// What "Mở" does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenTarget {
    Photo { thumb: String, full: String },
    Video { url: String },
    File { url: String, name: String },
    Url(String),
    /// Nothing to open outside the conversation: show the message.
    Message,
}

/// Mark on the 44 px tile when there is no picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tile {
    Photo,
    Video,
    Voice,
    Word,
    Excel,
    PowerPoint,
    Pdf,
    Archive,
    OtherFile,
    Link,
    Text,
}

/// One row of the library.
#[derive(Clone, Debug)]
pub struct CloudItem {
    pub item: ItemRef,
    /// Id the conversation shows the message under.
    pub message_id: String,
    pub ts: i64,
    pub time: String,
    pub sender: String,
    pub kind: ItemKind,
    pub tile: Tile,
    pub title: String,
    /// Domain, or the type and size.
    pub source: String,
    pub open: OpenTarget,
    pub thumb: Option<String>,
    search_text: String,
    sort_key: String,
}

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
    let title = non_blank(Some(&name)).or(non_blank(msg.link_title.as_deref())).map_or_else(|| label.to_owned(), short_line);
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
        let thumb = photo_primary_url(msg)
            .or(msg.link_thumb.as_deref())
            .or(msg.link_url.as_deref())
            .filter(|u| !u.is_empty());
        let caption = text.strip_prefix("[Hình ảnh]").unwrap_or(text);
        return Some(Described {
            kind: ItemKind::Media,
            tile: Tile::Photo,
            title: non_blank(msg.link_title.as_deref()).or(non_blank(Some(caption))).map_or_else(|| "Hình ảnh".into(), short_line),
            source: "Ảnh".into(),
            open: thumb.map_or(OpenTarget::Message, |t| OpenTarget::Photo { thumb: t.to_owned(), full: photo_open_target(msg, t) }),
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
        let known = seen_ids.contains(&item.msg_id) || (!item.cli_msg_id.is_empty() && seen_cli.contains(&item.cli_msg_id));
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
    const ALL: [Self; 3] = [Self::Newest, Self::Oldest, Self::Name];

    fn label(self) -> &'static str {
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

enum Line {
    Day(String),
    Item(usize),
}

/// The filtered list with the top of every line, rebuilt only when its inputs change.
struct CachedView {
    revision: u64,
    query: ViewQuery,
    today: chrono::NaiveDate,
    shown: Vec<usize>,
    lines: Vec<(f32, Line)>,
    height: f32,
}

enum MenuKind {
    Item(usize),
    Pick(Vec<ItemRef>),
    Folder(Folder),
}

struct OpenMenu {
    at: Pos2,
    kind: MenuKind,
}

enum NameTarget {
    /// A new folder that takes these items.
    New(Vec<ItemRef>),
    Rename(i64),
}

struct NameDialog {
    target: NameTarget,
    text: String,
    error: String,
    saving: bool,
    focused: bool,
}

/// Account-scoped state of the library.
#[derive(Default)]
pub(crate) struct CloudLibraryState {
    items: Vec<CloudItem>,
    folders: FolderState,
    loaded: bool,
    failed: bool,
    reading: bool,
    /// Conversation and data version of the last read.
    read_for: Option<(String, u64)>,
    settle_at: Option<f64>,
    /// Bumped when items or folders change.
    revision: u64,
    query: ViewQuery,
    view: Option<CachedView>,
    selected: HashSet<ItemRef>,
    menu: Option<OpenMenu>,
    name_dialog: Option<NameDialog>,
    confirm_delete: Option<Folder>,
    focus_search: bool,
}

/// What came back from the store writer for the library.
pub enum CloudLibraryEvent {
    Loaded(Result<(Vec<CloudItem>, FolderState), String>),
    /// A folder change with the text of its toast.
    Changed { result: Result<(FolderState, String), String> },
}

/// Items dragged onto a folder.
struct DraggedItems(Vec<ItemRef>);

enum KhoAction {
    Open(usize),
    ShowInChat(usize),
    Toggle(usize),
    Menu(Pos2, MenuKind),
    Move(Vec<ItemRef>, Option<i64>),
    NameDialog(NameTarget, String),
    DeleteFolder(Folder),
    Scope(Scope),
    ClearSelection,
    LoadOlder,
    Reload,
}

fn moved_toast(count: usize, folder: Option<&str>) -> String {
    match folder {
        Some(name) => format!("Đã chuyển {count} mục vào {name}"),
        None => format!("Đã đưa {count} mục về Chưa xếp"),
    }
}

/// Center crop of a `tw`×`th` picture into a box of ratio `aspect`.
fn cover_uv(tex: &TextureHandle, aspect: f32) -> Rect {
    let [tw, th] = tex.resolution();
    let ratio = (tw.max(1) as f32 / th.max(1) as f32) / aspect.max(0.01);
    let (x, y) = if ratio > 1.0 { ((1.0 - 1.0 / ratio) * 0.5, 0.0) } else { (0.0, (1.0 - ratio) * 0.5) };
    Rect::from_min_max(Pos2::new(x, y), Pos2::new(1.0 - x, 1.0 - y))
}

fn paint_check(ui: &egui::Ui, pal: &ThemePalette, rect: Rect, on: bool, hovered: bool) {
    let painter = ui.painter();
    let rounding = CornerRadius::same(4);
    if on {
        painter.rect_filled(rect, rounding, pal.primary);
        draw_lucide_icon(painter, rect.center(), lucide::CHECK, 13.0, pal.primary_fg);
    } else {
        let edge = if hovered { pal.primary } else { pal.text_muted };
        painter.rect(rect, rounding, pal.bg_chat_canvas, Stroke::new(1.5_f32, edge), egui::StrokeKind::Inside);
    }
}

impl ZaloGuiApp {
    /// Whether `thread_id` is the account's own Cloud conversation.
    pub(super) fn is_own_cloud(&self, thread_id: &str, is_group: bool) -> bool {
        !is_group && !self.acct.profile.send2me_id.is_empty() && thread_id == self.acct.profile.send2me_id
    }

    /// Whether the Cloud conversation shows as "Kho". A jump to one of its messages (search,
    /// reminder, "Xem trong tin nhắn") always shows the messages.
    pub(super) fn cloud_library_shown(&mut self, thread_id: &str, is_group: bool) -> bool {
        if !self.settings.cloud_library_view || !self.is_own_cloud(thread_id, is_group) {
            return false;
        }
        let jumping = self
            .acct.thread_data.quote_jump
            .as_ref()
            .is_some_and(|j| j.scroll_pending && j.thread_id == thread_id);
        if jumping {
            self.settings.cloud_library_view = false;
        }
        !jumping
    }

    /// Header switch "Tin nhắn | Kho".
    pub(super) fn cloud_view_switch(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, labels: &[String; 2]) {
        let mut library = self.settings.cloud_library_view;
        let options = [(false, labels[0].as_str()), (true, labels[1].as_str())];
        if controls::segmented(ui, pal, &mut library, &options) {
            self.settings.cloud_library_view = library;
            self.settings.save();
            if library {
                self.acct.dialogs.in_chat_search_open = false;
                self.acct.dialogs.in_chat_search_query.clear();
                self.sticker_picker_open = false;
            }
        }
    }

    pub(super) fn focus_cloud_library_search(&mut self) {
        self.acct.cloud_library.focus_search = true;
    }

    fn read_cloud_library(&mut self, thread_id: &str) {
        if self.acct.cloud_library.reading || !crate::account_manager::is_safe_uin(&self.user_uin) {
            return;
        }
        let live = self
            .acct.thread_data.threads
            .get(self.acct.thread_data.selected_thread_index)
            .filter(|t| t.id == thread_id)
            .map(|t| t.messages.clone())
            .unwrap_or_default();
        let origin = self.stamp();
        let account = origin.uin.clone();
        let thread_id = thread_id.to_owned();
        self.acct.cloud_library.reading = true;
        self.submit_cloud_job(
            origin,
            move |st| {
                let mut thread = Thread { id: thread_id, ..Default::default() };
                st.hydrate_history_page(&mut thread, None, READ_LIMIT)?;
                let folders = CloudFolders::new(&st.conn, &account)?.state()?;
                Ok((collect_items(&thread.messages, &live), folders))
            },
            CloudLibraryEvent::Loaded,
        );
    }

    fn submit_cloud_job<T: Send + 'static>(
        &self,
        origin: crate::account_manager::AccountStamp,
        work: impl FnOnce(&mut crate::store::MessageStore) -> anyhow::Result<T> + Send + 'static,
        event: impl FnOnce(Result<T, String>) -> CloudLibraryEvent + Send + 'static,
    ) {
        let tx = self.event_tx.clone();
        let ctx = self.repaint_ctx.clone();
        crate::store_jobs::shared().submit_with_reply(
            crate::store::db_path_for_account(&origin.uin),
            "gui::cloud_library",
            work,
            move |result| {
                let event = GuiEvent::CloudLibrary { origin, event: event(result.map_err(|e| e.to_string())) };
                if tx.send(event).is_err() {
                    crate::logger::log_error("gui::cloud_library", "GUI event channel closed");
                }
                ctx.request_repaint();
            },
        );
    }

    /// Queue a folder change; the toast shows once it is saved.
    fn change_cloud_folders(&mut self, toast: String, work: impl FnOnce(&CloudFolders<'_>) -> anyhow::Result<()> + Send + 'static) {
        if !crate::account_manager::is_safe_uin(&self.user_uin) {
            return;
        }
        let origin = self.stamp();
        let account = origin.uin.clone();
        self.submit_cloud_job(
            origin,
            move |st| {
                let folders = CloudFolders::new(&st.conn, &account)?;
                work(&folders)?;
                Ok((folders.state()?, toast))
            },
            |result| CloudLibraryEvent::Changed { result },
        );
    }

    pub(super) fn apply_cloud_library_event(&mut self, origin: &crate::account_manager::AccountStamp, event: CloudLibraryEvent) {
        if !crate::store_reads::applies(origin, &self.user_uin, self.active_account_epoch) {
            return;
        }
        let lib = &mut self.acct.cloud_library;
        match event {
            CloudLibraryEvent::Loaded(result) => {
                lib.reading = false;
                lib.failed = result.is_err();
                if let Ok((items, folders)) = result {
                    let known: HashSet<&ItemRef> = items.iter().map(|i| &i.item).collect();
                    lib.selected.retain(|i| known.contains(i));
                    lib.items = items;
                    lib.loaded = true;
                    lib.install_folders(folders);
                }
            }
            CloudLibraryEvent::Changed { result: Ok((folders, toast)) } => {
                lib.install_folders(folders);
                if lib.name_dialog.as_ref().is_some_and(|d| d.saving) {
                    lib.name_dialog = None;
                }
                self.show_toast(toast);
            }
            CloudLibraryEvent::Changed { result: Err(error) } => match lib.name_dialog.as_mut().filter(|d| d.saving) {
                Some(dialog) => {
                    dialog.saving = false;
                    dialog.focused = false;
                    dialog.error = error;
                }
                None => self.show_toast_kind(error, toast::ToastKind::Warning),
            },
        }
    }

    /// The library in place of the message stream and composer.
    pub(super) fn render_cloud_library(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, thread_id: &str) {
        self.follow_cloud_changes(ui.ctx(), thread_id);
        let mut actions = Vec::new();
        self.show_kho_menu(ui, pal, &mut actions);
        let mut full = ui.available_rect_before_wrap();
        full.min.y -= ui.spacing().item_spacing.y;
        ui.allocate_rect(full, Sense::hover());
        let narrow = full.width() < NARROW_WIDTH;
        let mut body = full;
        if !narrow {
            let side = Rect::from_min_size(full.min, Vec2::new(SIDE_WIDTH, full.height()));
            body.min.x = side.right();
            ui.painter().rect_filled(side, CornerRadius::ZERO, pal.bg_sidebar);
            ui.painter().vline(side.right(), side.y_range(), Stroke::new(1.0_f32, pal.border));
            let mut side_ui = ui.new_child(egui::UiBuilder::new().id_salt("kho_side").max_rect(side.shrink2(Vec2::new(8.0, 12.0))));
            side_ui.set_clip_rect(side.intersect(ui.clip_rect()));
            self.kho_folder_column(&mut side_ui, pal, &mut actions);
        }
        let pad = if narrow { 10.0 } else { 18.0 };
        let mut content = Rect::from_min_max(body.min + Vec2::new(pad, 12.0), Pos2::new(body.right() - pad, body.bottom()));
        if !self.acct.cloud_library.selected.is_empty() {
            let bar = Rect::from_min_max(Pos2::new(content.left(), content.bottom() - SELECTION_BAR - 8.0), content.max - Vec2::new(0.0, 8.0));
            content.max.y = bar.top() - 8.0;
            self.kho_selection_bar(ui, pal, bar, &mut actions);
        }
        let mut main = ui.new_child(egui::UiBuilder::new().id_salt("kho_main").max_rect(content));
        main.set_clip_rect(Rect::from_min_max(body.min, Pos2::new(body.right(), content.bottom())).intersect(ui.clip_rect()));
        self.kho_toolbar(&mut main, pal, narrow, &mut actions);
        self.kho_list(&mut main, pal, thread_id, narrow, &mut actions);
        self.kho_drag_label(ui.ctx(), pal);
        self.kho_dialogs(ui.ctx(), pal);
        for action in actions {
            self.run_kho_action(ui.ctx(), thread_id, action);
        }
    }

    /// Read again when the conversation changed, and once more after the change was saved.
    fn follow_cloud_changes(&mut self, ctx: &egui::Context, thread_id: &str) {
        let now = ctx.input(|i| i.time);
        let version = self.chat_data_version.current();
        let lib = &mut self.acct.cloud_library;
        let current = lib.read_for.as_ref().is_some_and(|(id, v)| id == thread_id && *v == version);
        let settled = lib.settle_at.is_some_and(|at| now >= at);
        if lib.reading || (current && !settled) {
            if let Some(at) = lib.settle_at.filter(|_| !lib.reading) {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64((at - now).max(0.05)));
            }
            return;
        }
        if lib.read_for.as_ref().is_some_and(|(id, _)| id != thread_id) {
            lib.loaded = false;
            lib.items.clear();
            lib.selected.clear();
        }
        lib.settle_at = (!current).then_some(now + SETTLE_SECS);
        lib.read_for = Some((thread_id.to_owned(), version));
        self.read_cloud_library(thread_id);
    }

    fn kho_folder_column(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, actions: &mut Vec<KhoAction>) {
        let lib = &self.acct.cloud_library;
        let counts = lib.counts();
        egui::ScrollArea::vertical().id_salt("kho_folders").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let mut row = |ui: &mut egui::Ui, icon, name: &str, count, scope, target: Option<Option<i64>>| {
                let item = NavItem { mark: NavMark::Icon(icon), text: name, count: Some(count), alert: false };
                let resp = controls::nav_item(ui, pal, &item, lib.query.scope == scope);
                if resp.clicked() {
                    actions.push(KhoAction::Scope(scope));
                }
                if let Some(folder) = target {
                    if resp.dnd_hover_payload::<DraggedItems>().is_some() {
                        ui.painter().rect_stroke(resp.rect, CornerRadius::same(6), Stroke::new(1.5_f32, pal.primary), egui::StrokeKind::Inside);
                    }
                    if let Some(dragged) = resp.dnd_release_payload::<DraggedItems>() {
                        actions.push(KhoAction::Move(dragged.0.clone(), folder));
                    }
                }
                resp
            };
            row(ui, lucide::LIST, "Tất cả", lib.items.len(), Scope::All, None);
            row(ui, lucide::ARCHIVE, "Chưa xếp", counts.unfiled, Scope::Unfiled, Some(None));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(RichText::new("Thư mục").role(TextRole::Caption).color(pal.text_muted));
            });
            ui.add_space(4.0);
            let mut menu = None;
            for folder in &lib.folders.folders {
                let count = counts.by_folder.get(&folder.id).copied().unwrap_or(0);
                let resp = ui
                    .push_id(folder.id, |ui| row(ui, lucide::FOLDER, &folder.name, count, Scope::Folder(folder.id), Some(Some(folder.id))))
                    .inner;
                if resp.secondary_clicked() {
                    let at = resp.interact_pointer_pos().unwrap_or_else(|| resp.rect.left_bottom());
                    menu = Some(KhoAction::Menu(at, MenuKind::Folder(folder.clone())));
                }
            }
            let add = NavItem { mark: NavMark::Icon(lucide::PLUS), text: "Thư mục mới", count: None, alert: false };
            let add = controls::nav_item(ui, pal, &add, false);
            actions.extend(menu);
            if add.clicked() {
                actions.push(KhoAction::NameDialog(NameTarget::New(Vec::new()), String::new()));
            }
        });
    }

    fn kho_toolbar(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, narrow: bool, actions: &mut Vec<KhoAction>) {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
        if narrow {
            self.kho_folder_menu(ui, pal, actions);
        }
        let lib = &mut self.acct.cloud_library;
        let line = Vec2::new(ui.available_width(), 28.0);
        ui.allocate_ui_with_layout(line, Layout::right_to_left(Align::Center), |ui| {
            controls::chip_menu(ui, pal, lib.query.sort.label(), 0, |ui| {
                for sort in Sort::ALL {
                    let icon = (sort == lib.query.sort).then_some(lucide::CHECK);
                    if controls::menu_item(ui, pal, icon, sort.label(), None, true, false).clicked() {
                        lib.query.sort = sort;
                        egui::Popup::close_all(ui.ctx());
                    }
                }
            });
            let width = ui.available_width();
            let search = ui
                .allocate_ui_with_layout(Vec2::new(width, 28.0), Layout::left_to_right(Align::Center), |ui| {
                    controls::search_field(ui, pal, &mut lib.query.text, "Tìm trong kho", "Tìm trong kho", width)
                })
                .inner;
            if std::mem::take(&mut lib.focus_search) {
                search.request_focus();
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (kind, label) in [
                (None, "Tất cả"),
                (Some(ItemKind::Media), "Ảnh/Video"),
                (Some(ItemKind::File), "File"),
                (Some(ItemKind::Link), "Link"),
                (Some(ItemKind::Text), "Văn bản"),
            ] {
                if controls::filter_chip(ui, pal, lib.query.kind == kind, label, None).clicked() {
                    lib.query.kind = kind;
                }
            }
        });
    }

    /// "Đã chọn N" at the bottom, so ticking an item never moves the rows under the pointer.
    fn kho_selection_bar(&self, ui: &mut egui::Ui, pal: &ThemePalette, rect: Rect, actions: &mut Vec<KhoAction>) {
        let lib = &self.acct.cloud_library;
        ui.painter().rect_filled(rect, CornerRadius::same(8), pal.bg_selected);
        let line = rect.shrink2(Vec2::new(12.0, 6.0));
        let count = format!("Đã chọn {}", lib.selected.len());
        ui.painter().text(line.left_center(), egui::Align2::LEFT_CENTER, count, role_font_weighted(TextRole::Body, Weight::SemiBold), pal.text_primary);
        let mut bar = ui.new_child(egui::UiBuilder::new().id_salt("kho_selection").max_rect(line).layout(Layout::right_to_left(Align::Center)));
        if controls::secondary_button(&mut bar, pal, "Bỏ chọn", true).clicked() {
            actions.push(KhoAction::ClearSelection);
        }
        let pick = controls::primary_button(&mut bar, pal, "Chuyển vào thư mục", true);
        if pick.clicked() {
            actions.push(KhoAction::Menu(pick.rect.left_top(), MenuKind::Pick(lib.selection())));
        }
    }

    /// Folder choice of a narrow window, with the actions the column has on right click.
    fn kho_folder_menu(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, actions: &mut Vec<KhoAction>) {
        let lib = &self.acct.cloud_library;
        let counts = lib.counts();
        let mut rows = vec![(Scope::All, "Tất cả", lib.items.len()), (Scope::Unfiled, "Chưa xếp", counts.unfiled)];
        rows.extend(
            lib.folders.folders.iter().map(|f| (Scope::Folder(f.id), f.name.as_str(), counts.by_folder.get(&f.id).copied().unwrap_or(0))),
        );
        let (name, count) = rows.iter().find(|r| r.0 == lib.query.scope).map_or(("Tất cả", lib.items.len()), |r| (r.1, r.2));
        let label = format!("{} {} ({count})", lucide::FOLDER, truncate_chars(name, 28));
        let current = lib.current_folder().cloned();
        ui.push_id("kho_folder_choice", |ui| {
            controls::chip_menu(ui, pal, &label, 0, |ui| {
                let mut picked = None;
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for (scope, name, count) in &rows {
                        let icon = (*scope == lib.query.scope).then_some(lucide::CHECK);
                        if controls::menu_item(ui, pal, icon, &format!("{name} ({count})"), None, true, false).clicked() {
                            picked = Some(KhoAction::Scope(*scope));
                        }
                    }
                });
                ui.separator();
                if controls::menu_item(ui, pal, Some(lucide::PLUS), "Thư mục mới", None, true, false).clicked() {
                    picked = Some(KhoAction::NameDialog(NameTarget::New(Vec::new()), String::new()));
                }
                if let Some(folder) = &current {
                    picked = folder_menu_items(ui, pal, folder).or(picked);
                }
                if picked.is_some() {
                    egui::Popup::close_all(ui.ctx());
                }
                actions.extend(picked);
            });
        });
    }

    fn kho_list(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, thread_id: &str, narrow: bool, actions: &mut Vec<KhoAction>) {
        self.acct.cloud_library.refresh_view();
        let lib = &self.acct.cloud_library;
        let Some(view) = lib.view.as_ref() else {
            return;
        };
        if !lib.loaded {
            if lib.failed {
                controls::empty_state(ui, pal, lucide::CLOUD, "Không đọc được kho trên máy này", "Tin nhắn vẫn còn trong dạng Tin nhắn.");
                ui.vertical_centered(|ui| {
                    if controls::secondary_button(ui, pal, "Thử lại", true).clicked() {
                        actions.push(KhoAction::Reload);
                    }
                });
            } else {
                ui.add_space(48.0);
                ui.vertical_centered(|ui| ui.add(egui::Spinner::new().color(pal.text_muted)));
            }
            return;
        }
        let older = OlderState {
            loading: self.acct.thread_data.hydrating_threads.contains(thread_id),
            complete: self.acct.thread_data.history_reached_start.contains(thread_id),
        };
        let grid = lib.query.kind == Some(ItemKind::Media);
        let textures = &self.sticker_textures;
        let failed = &self.failed_stickers;
        let loading = &mut self.loading_stickers;
        // A new filter starts at the top.
        let scroll_id = ("kho_list", format!("{:?}", lib.query));
        egui::ScrollArea::vertical().id_salt(scroll_id).auto_shrink([false, false]).show_viewport(ui, |ui, viewport| {
            if view.shown.is_empty() {
                let (title, hint) = lib.empty_text();
                controls::empty_state(ui, pal, lucide::FOLDER_OPEN, title, hint);
                ui.add_space(12.0);
                kho_footer(ui, pal, older, actions);
                return;
            }
            let width = ui.available_width();
            let origin = ui.max_rect().min;
            let cols = (((width + CELL_GAP) / (CELL_MIN_WIDTH + CELL_GAP)).floor() as usize).max(1);
            let list_height = if grid { view.shown.len().div_ceil(cols) as f32 * (CELL_HEIGHT + CELL_GAP) } else { view.height };
            ui.set_height(list_height + FOOTER_HEIGHT);
            let mut cx = RowContext { lib, pal, textures, loading, failed, narrow, actions };
            if grid {
                let cell_width = (width - CELL_GAP * (cols - 1) as f32) / cols as f32;
                let first = (viewport.top() / (CELL_HEIGHT + CELL_GAP)).floor().max(0.0) as usize * cols;
                for (slot, &index) in view.shown.iter().enumerate().skip(first) {
                    let y = (slot / cols) as f32 * (CELL_HEIGHT + CELL_GAP);
                    if y > viewport.bottom() {
                        break;
                    }
                    let x = (slot % cols) as f32 * (cell_width + CELL_GAP);
                    cx.cell(ui, Rect::from_min_size(origin + Vec2::new(x, y), Vec2::new(cell_width, CELL_HEIGHT)), index);
                }
            } else {
                let first = view.lines.partition_point(|(top, _)| *top + ROW_HEIGHT < viewport.top());
                for (top, line) in view.lines.iter().skip(first).take_while(|(top, _)| *top <= viewport.bottom()) {
                    let at = origin + Vec2::new(0.0, *top);
                    match line {
                        Line::Day(day) => {
                            let pos = at + Vec2::new(0.0, DAY_HEIGHT - 6.0);
                            ui.painter().text(pos, egui::Align2::LEFT_BOTTOM, day, role_font(TextRole::Caption), pal.text_muted);
                        }
                        Line::Item(index) => cx.row(ui, Rect::from_min_size(at, Vec2::new(width, ROW_HEIGHT)), *index),
                    }
                }
            }
            let foot = Rect::from_min_size(origin + Vec2::new(0.0, list_height), Vec2::new(width, FOOTER_HEIGHT));
            let mut foot = ui.new_child(egui::UiBuilder::new().id_salt("kho_footer").max_rect(foot));
            kho_footer(&mut foot, pal, older, actions);
        });
    }

    fn kho_drag_label(&self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(dragged) = egui::DragAndDrop::payload::<DraggedItems>(ctx) else {
            return;
        };
        let Some(pos) = ctx.pointer_interact_pos() else {
            return;
        };
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        egui::Area::new(Id::unique("kho_drag_label"))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .fixed_pos(pos + Vec2::new(14.0, 10.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(RichText::new(format!("{} mục", dragged.0.len())).role(TextRole::Label).color(pal.text_primary));
                });
            });
    }

    /// The open ⋯, folder or "Chuyển vào thư mục" menu. Drawn before the list, so the click that
    /// opened it cannot close it.
    fn show_kho_menu(&mut self, ui: &egui::Ui, pal: &ThemePalette, actions: &mut Vec<KhoAction>) {
        let popup_id = Id::unique("kho_menu");
        let Some(menu) = self.acct.cloud_library.menu.take() else {
            return;
        };
        if !egui::Popup::is_id_open(ui.ctx(), popup_id) {
            return;
        }
        let lib = &self.acct.cloud_library;
        let mut picked = None;
        let mut pick_folder_for = None;
        egui::Popup::new(popup_id, ui.ctx().clone(), menu.at, ui.layer_id())
            .open_memory(None)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .layout(Layout::top_down_justified(Align::LEFT))
            .width(220.0)
            .show(|ui| {
                ui.set_min_width(220.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                match &menu.kind {
                    MenuKind::Folder(folder) => picked = folder_menu_items(ui, pal, folder),
                    MenuKind::Pick(items) => picked = lib.pick_menu(ui, pal, items),
                    MenuKind::Item(index) => {
                        let Some(item) = lib.items.get(*index) else {
                            return;
                        };
                        let entry = |ui: &mut egui::Ui, icon, text| controls::menu_item(ui, pal, Some(icon), text, None, true, false).clicked();
                        if item.open != OpenTarget::Message && entry(ui, lucide::EXTERNAL_LINK, "Mở") {
                            picked = Some(KhoAction::Open(*index));
                        }
                        if entry(ui, lucide::MESSAGE_SQUARE, "Xem trong tin nhắn") {
                            picked = Some(KhoAction::ShowInChat(*index));
                        }
                        ui.separator();
                        if entry(ui, lucide::FOLDER, "Chuyển vào thư mục…") {
                            pick_folder_for = Some(vec![item.item.clone()]);
                        }
                        if lib.folders.links.folder_of(&item.item).is_some() && entry(ui, lucide::X, "Bỏ khỏi thư mục") {
                            picked = Some(KhoAction::Move(vec![item.item.clone()], None));
                        }
                    }
                }
            });
        if picked.is_some() {
            egui::Popup::close_id(ui.ctx(), popup_id);
            actions.extend(picked);
        } else if let Some(items) = pick_folder_for {
            self.acct.cloud_library.menu = Some(OpenMenu { at: menu.at, kind: MenuKind::Pick(items) });
            ui.ctx().request_repaint();
        } else {
            self.acct.cloud_library.menu = Some(menu);
        }
    }

    /// Close the library's own dialogs (Esc from the overlay stack).
    pub(super) fn close_cloud_folder_dialog(&mut self) {
        self.acct.cloud_library.name_dialog = None;
        self.acct.cloud_library.confirm_delete = None;
    }

    pub(super) fn cloud_folder_dialog_open(&self) -> bool {
        self.acct.cloud_library.name_dialog.is_some() || self.acct.cloud_library.confirm_delete.is_some()
    }

    fn kho_dialogs(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        if let Some(folder) = self.acct.cloud_library.confirm_delete.clone() {
            let count = self.acct.cloud_library.counts().by_folder.get(&folder.id).copied().unwrap_or(0);
            let title = format!("Xóa thư mục {}?", folder.name);
            let body = format!("{count} mục trong thư mục sẽ về Chưa xếp. Tin nhắn không bị xóa.");
            let spec = controls::Confirm {
                title: &title,
                body: &body,
                confirm: "Xóa thư mục",
                cancel: "Hủy",
                danger: true,
                enabled: true,
                alternate: None,
            };
            if let Some(confirmed) = controls::confirm_dialog(ctx, pal, Id::unique("kho_delete_folder"), &spec) {
                self.acct.cloud_library.confirm_delete = None;
                if confirmed {
                    self.delete_cloud_folder(folder.id);
                }
            }
        }
        let Some(mut dialog) = self.acct.cloud_library.name_dialog.take() else {
            return;
        };
        let title = match dialog.target {
            NameTarget::New(_) => "Thư mục mới",
            NameTarget::Rename(_) => "Đổi tên thư mục",
        };
        let mut save = false;
        let mut cancel = false;
        let frame = egui::Frame::popup(&ctx.global_style()).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(20));
        let shown = egui::Modal::new(Id::unique("kho_folder_name")).backdrop_color(pal.scrim).frame(frame).show(ctx, |ui| {
            ui.set_width(320.0_f32.min(ctx.content_rect().width() - 72.0));
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.label(RichText::new(title).font(role_font_weighted(TextRole::Title, Weight::SemiBold)).color(pal.text_primary));
            let edit = ui
                .add(
                    egui::TextEdit::singleline(&mut dialog.text)
                        .hint_text("Tên thư mục")
                        .char_limit(crate::cloud_library::MAX_NAME_CHARS)
                        .desired_width(f32::INFINITY),
                )
                .named("Tên thư mục");
            if !std::mem::replace(&mut dialog.focused, true) {
                edit.request_focus();
            }
            if edit.changed() {
                dialog.error.clear();
            }
            if !dialog.error.is_empty() {
                ui.label(RichText::new(&dialog.error).role(TextRole::Label).color(pal.danger_text));
            }
            let ready = !dialog.text.trim().is_empty() && !dialog.saving;
            save = ready && edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let text = if matches!(dialog.target, NameTarget::New(_)) { "Tạo" } else { "Lưu" };
                save |= controls::primary_button(ui, pal, text, ready).clicked();
                cancel = controls::secondary_button(ui, pal, "Hủy", true).clicked();
            });
        });
        if cancel || shown.backdrop_response.clicked() {
            return;
        }
        if save {
            dialog.saving = true;
            self.save_folder_name(&dialog);
        }
        self.acct.cloud_library.name_dialog = Some(dialog);
    }

    fn save_folder_name(&mut self, dialog: &NameDialog) {
        let name = dialog.text.clone();
        let shown = dialog.text.split_whitespace().collect::<Vec<_>>().join(" ");
        match &dialog.target {
            NameTarget::New(items) if items.is_empty() => {
                self.change_cloud_folders(format!("Đã tạo thư mục {shown}"), move |f| f.create(&name).map(|_| ()));
            }
            NameTarget::New(items) => {
                let items = items.clone();
                self.change_cloud_folders(moved_toast(items.len(), Some(&shown)), move |f| f.create_with(&name, &items).map(|_| ()));
                self.acct.cloud_library.selected.clear();
            }
            NameTarget::Rename(id) => {
                let id = *id;
                self.change_cloud_folders(format!("Đã đổi tên thành {shown}"), move |f| f.rename(id, &name));
            }
        }
    }

    fn delete_cloud_folder(&mut self, id: i64) {
        self.change_cloud_folders("Đã xóa thư mục, các mục về Chưa xếp".into(), move |f| f.delete(id));
    }

    fn run_kho_action(&mut self, ctx: &egui::Context, thread_id: &str, action: KhoAction) {
        let lib = &mut self.acct.cloud_library;
        match action {
            KhoAction::Open(index) => {
                if let Some(item) = lib.items.get(index).cloned() {
                    self.open_kho_item(thread_id, item);
                }
            }
            KhoAction::ShowInChat(index) => {
                if let Some(id) = lib.items.get(index).map(|i| i.message_id.clone()) {
                    self.show_kho_item_in_chat(thread_id, id);
                }
            }
            KhoAction::Toggle(index) => {
                if let Some(item) = lib.items.get(index).map(|i| i.item.clone()) {
                    if !lib.selected.remove(&item) {
                        lib.selected.insert(item);
                    }
                }
            }
            KhoAction::Menu(at, kind) => {
                lib.menu = Some(OpenMenu { at, kind });
                egui::Popup::open_id(ctx, Id::unique("kho_menu"));
                ctx.request_repaint();
            }
            KhoAction::Move(items, folder) => {
                let name = folder.and_then(|id| lib.folders.folders.iter().find(|f| f.id == id)).map(|f| f.name.clone());
                lib.selected.clear();
                self.change_cloud_folders(moved_toast(items.len(), name.as_deref()), move |f| f.move_items(&items, folder));
            }
            KhoAction::NameDialog(target, text) => {
                lib.name_dialog = Some(NameDialog { target, text, error: String::new(), saving: false, focused: false });
            }
            KhoAction::DeleteFolder(folder) => {
                if lib.counts().by_folder.contains_key(&folder.id) {
                    lib.confirm_delete = Some(folder);
                } else {
                    self.delete_cloud_folder(folder.id);
                }
            }
            KhoAction::Scope(scope) => lib.query.scope = scope,
            KhoAction::ClearSelection => lib.selected.clear(),
            KhoAction::Reload => {
                lib.failed = false;
                lib.read_for = None;
            }
            KhoAction::LoadOlder => {
                let have = self
                    .acct.thread_data.threads
                    .get(self.acct.thread_data.selected_thread_index)
                    .map_or(0, |t| t.messages.len());
                let sent = WORKER_TX.get().is_some_and(|tx| {
                    tx.send(WorkerCmd::LoadGroupHistory { group_id: thread_id.to_owned(), is_group: false, have, user_initiated: true }).is_ok()
                });
                if sent {
                    self.acct.thread_data.hydrating_threads.insert(thread_id.to_owned());
                    self.show_toast("Đang kiểm tra tin nhắn cũ từ máy chủ Zalo…");
                }
            }
        }
        ctx.request_repaint();
    }

    fn show_kho_item_in_chat(&mut self, thread_id: &str, message_id: String) {
        self.settings.cloud_library_view = false;
        self.settings.save();
        self.open_message(thread_id, message_id, None, 3);
    }

    fn open_kho_item(&mut self, thread_id: &str, item: CloudItem) {
        match item.open {
            OpenTarget::Message => self.show_kho_item_in_chat(thread_id, item.message_id),
            OpenTarget::Url(url) => {
                if let Err(error) = open_external_url(&url) {
                    self.show_toast_kind(error, toast::ToastKind::Warning);
                }
            }
            OpenTarget::Photo { thumb, full } => {
                let hd_tex_key = self.request_hd_texture(&full);
                self.acct.dialogs.image_viewer = Some(ImageViewerModal {
                    tex_key: crate::gui::thumb_cache_key(&thumb),
                    hd_tex_key,
                    full_url: full,
                    title: item.title,
                    sender: item.sender,
                    time: item.time,
                    zoom: 1.0,
                    pan: Vec2::ZERO,
                    gallery: Vec::new(),
                    gallery_index: 0,
                });
            }
            OpenTarget::Video { url } => {
                let thumb_key = item.thumb.as_deref().map(crate::gui::thumb_cache_key);
                self.open_video_player(url, item.title, item.sender, item.time, thumb_key);
            }
            OpenTarget::File { url, name } => self.download_chat_file(url, name),
        }
    }
}

/// Items per folder.
#[derive(Default)]
struct Counts {
    unfiled: usize,
    by_folder: HashMap<i64, usize>,
}

impl CloudLibraryState {
    fn install_folders(&mut self, folders: FolderState) {
        self.folders = folders;
        if matches!(self.query.scope, Scope::Folder(_)) && self.current_folder().is_none() {
            self.query.scope = Scope::All;
        }
        self.revision += 1;
    }

    fn current_folder(&self) -> Option<&Folder> {
        let Scope::Folder(id) = self.query.scope else {
            return None;
        };
        self.folders.folders.iter().find(|f| f.id == id)
    }

    fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        for item in &self.items {
            match self.folders.links.folder_of(&item.item) {
                Some(id) => *counts.by_folder.entry(id).or_default() += 1,
                None => counts.unfiled += 1,
            }
        }
        counts
    }

    /// Selected items, newest first.
    fn selection(&self) -> Vec<ItemRef> {
        self.items.iter().map(|i| &i.item).filter(|i| self.selected.contains(*i)).cloned().collect()
    }

    fn empty_text(&self) -> (&'static str, &'static str) {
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

    fn refresh_view(&mut self) {
        let today = chrono::Local::now().date_naive();
        let fresh = self.view.as_ref().is_some_and(|v| v.revision == self.revision && v.query == self.query && v.today == today);
        if fresh {
            return;
        }
        let shown = visible_items(&self.items, &self.folders, &self.query);
        let mut lines = Vec::with_capacity(shown.len() + 16);
        let mut top = 0.0;
        let mut last_day = String::new();
        for &index in &shown {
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
        self.view = Some(CachedView { revision: self.revision, query: self.query.clone(), today, shown, lines, height: top });
    }

    fn pick_menu(&self, ui: &mut egui::Ui, pal: &ThemePalette, items: &[ItemRef]) -> Option<KhoAction> {
        let mut picked = None;
        let first = items.first().and_then(|i| self.folders.links.folder_of(i));
        let shared = first.filter(|_| items.iter().all(|i| self.folders.links.folder_of(i) == first));
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for folder in &self.folders.folders {
                let icon = if shared == Some(folder.id) { lucide::CHECK } else { lucide::FOLDER };
                if ui.push_id(folder.id, |ui| controls::menu_item(ui, pal, Some(icon), &folder.name, None, true, false)).inner.clicked() {
                    picked = Some(KhoAction::Move(items.to_vec(), Some(folder.id)));
                }
            }
        });
        if !self.folders.folders.is_empty() {
            ui.separator();
        }
        if controls::menu_item(ui, pal, Some(lucide::ARCHIVE), "Chưa xếp", None, true, false).clicked() {
            picked = Some(KhoAction::Move(items.to_vec(), None));
        }
        if controls::menu_item(ui, pal, Some(lucide::PLUS), "Thư mục mới", None, true, false).clicked() {
            picked = Some(KhoAction::NameDialog(NameTarget::New(items.to_vec()), String::new()));
        }
        picked
    }
}

fn folder_menu_items(ui: &mut egui::Ui, pal: &ThemePalette, folder: &Folder) -> Option<KhoAction> {
    let mut picked = None;
    if controls::menu_item(ui, pal, Some(lucide::PENCIL), "Đổi tên", None, true, false).clicked() {
        picked = Some(KhoAction::NameDialog(NameTarget::Rename(folder.id), folder.name.clone()));
    }
    if controls::menu_item(ui, pal, Some(lucide::TRASH_2), "Xóa thư mục (giữ lại các mục)", None, true, true).clicked() {
        picked = Some(KhoAction::DeleteFolder(folder.clone()));
    }
    picked
}

#[derive(Clone, Copy)]
struct OlderState {
    loading: bool,
    complete: bool,
}

fn kho_footer(ui: &mut egui::Ui, pal: &ThemePalette, older: OlderState, actions: &mut Vec<KhoAction>) {
    ui.add_space(16.0);
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(RichText::new("Kho chỉ hiện tin đã tải về máy này.").role(TextRole::Label).color(pal.text_muted));
        if older.complete {
            ui.label(RichText::new("Đã tải hết tin cũ.").role(TextRole::Label).color(pal.text_muted));
        } else {
            let text = if older.loading { "Đang tải tin cũ…" } else { "Tải thêm tin cũ" };
            if controls::text_button(ui, pal, None, text, !older.loading).clicked() {
                actions.push(KhoAction::LoadOlder);
            }
        }
    });
}

struct RowContext<'a> {
    lib: &'a CloudLibraryState,
    pal: &'a ThemePalette,
    textures: &'a HashMap<String, TextureHandle>,
    loading: &'a mut HashSet<String>,
    failed: &'a HashMap<String, (u8, std::time::Instant)>,
    narrow: bool,
    actions: &'a mut Vec<KhoAction>,
}

impl RowContext<'_> {
    /// Row or cell behaviour: open, select, drag, right click. Returns the hover state.
    fn body(&mut self, ui: &egui::Ui, rect: Rect, index: usize) -> bool {
        let item = &self.lib.items[index];
        let selected = self.lib.selected.contains(&item.item);
        let resp = ui.interact(rect, ui.scope_id().with(("kho_item", &item.item)), Sense::click_and_drag());
        let name = format!("{}, {}, {}", item.title, item.source, item.time);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &name));
        if resp.clicked() {
            self.actions.push(if self.lib.selected.is_empty() { KhoAction::Open(index) } else { KhoAction::Toggle(index) });
        }
        if resp.secondary_clicked() {
            let at = resp.interact_pointer_pos().unwrap_or_else(|| rect.center());
            self.actions.push(KhoAction::Menu(at, MenuKind::Item(index)));
        }
        if resp.drag_started() {
            let items = if selected { self.lib.selection() } else { vec![item.item.clone()] };
            resp.dnd_set_drag_payload(DraggedItems(items));
        }
        let hovered = resp.contains_pointer();
        resp.on_hover_cursor(CursorIcon::PointingHand);
        hovered
    }

    fn check(&mut self, ui: &egui::Ui, center: Pos2, index: usize) {
        let item = &self.lib.items[index];
        let on = self.lib.selected.contains(&item.item);
        let hit = Rect::from_center_size(center, Vec2::splat(30.0));
        let resp = ui.interact(hit, ui.scope_id().with(("kho_check", &item.item)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, format!("Chọn {}", item.title)));
        paint_check(ui, self.pal, Rect::from_center_size(center, Vec2::splat(CHECK)), on, resp.hovered());
        if resp.clicked() {
            self.actions.push(KhoAction::Toggle(index));
        }
    }

    fn more(&mut self, ui: &egui::Ui, center: Pos2, index: usize, on_picture: bool) {
        let item = &self.lib.items[index];
        let rect = Rect::from_center_size(center, Vec2::splat(30.0));
        let resp = ui.interact(rect, ui.scope_id().with(("kho_more", &item.item)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Thao tác với {}", item.title)));
        if on_picture {
            ui.painter().rect_filled(rect, CornerRadius::same(6), with_alpha(self.pal.bg_elevated, if resp.hovered() { 255 } else { 210 }));
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(6), self.pal.bg_input_track);
        }
        draw_lucide_icon(ui.painter(), center, lucide::ELLIPSIS, 16.0, self.pal.text_secondary);
        if resp.clicked() {
            self.actions.push(KhoAction::Menu(rect.left_bottom(), MenuKind::Item(index)));
        }
        resp.on_hover_cursor(CursorIcon::PointingHand);
    }

    fn thumb(&mut self, ui: &egui::Ui, rect: Rect, item: &CloudItem) {
        let rounding = CornerRadius::same(8);
        if let Some(url) = &item.thumb {
            let key = crate::gui::thumb_cache_key(url);
            queue_sticker_fetch(self.textures, self.loading, self.failed, key.clone(), url.clone());
            if let Some(tex) = self.textures.get(&key) {
                egui::Image::new(tex).uv(cover_uv(tex, rect.width() / rect.height())).corner_radius(rounding).paint_at(ui, rect);
                if item.tile == Tile::Video {
                    ui.painter().circle_filled(rect.center(), 13.0, rgba(fixed::MEDIA_CONTROLS_BG));
                    draw_lucide_icon(ui.painter(), rect.center(), lucide::FILM, 14.0, Color32::WHITE);
                }
                return;
            }
        }
        let (color, mark, is_icon) = match item.tile {
            Tile::Photo => (rgb(fixed::FILE_OTHER), lucide::IMAGE, true),
            Tile::Video => (rgb(fixed::FILE_VIDEO), lucide::FILM, true),
            Tile::Voice => (rgb(fixed::FILE_OTHER), lucide::MIC, true),
            Tile::Word => (rgb(fixed::FILE_WORD), "W", false),
            Tile::Excel => (rgb(fixed::FILE_EXCEL), "X", false),
            Tile::PowerPoint => (rgb(fixed::FILE_POWERPOINT), "P", false),
            Tile::Pdf => (rgb(fixed::FILE_PDF), "PDF", false),
            Tile::Archive => (rgb(fixed::FILE_ARCHIVE), "ZIP", false),
            Tile::OtherFile => (rgb(fixed::FILE_OTHER), lucide::PAPERCLIP, true),
            Tile::Link => (self.pal.primary, lucide::LINK, true),
            Tile::Text => (rgb(fixed::FILE_OTHER), lucide::FILE_TEXT, true),
        };
        ui.painter().rect_filled(rect, rounding, color);
        if is_icon {
            draw_lucide_icon(ui.painter(), rect.center(), mark, 18.0, Color32::WHITE);
        } else {
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, mark, role_font_weighted(TextRole::Label, Weight::SemiBold), Color32::WHITE);
        }
    }

    fn row(&mut self, ui: &egui::Ui, rect: Rect, index: usize) {
        let pal = self.pal;
        let item = &self.lib.items[index];
        let selected = self.lib.selected.contains(&item.item);
        let hovered = self.body(ui, rect, index);
        if selected || hovered {
            ui.painter().rect_filled(rect.shrink2(Vec2::new(0.0, 1.0)), CornerRadius::same(8), if selected { pal.bg_selected } else { pal.bg_hover });
        }
        let mid = rect.center().y;
        self.check(ui, Pos2::new(rect.left() + 8.0 + CHECK * 0.5, mid), index);
        let thumb = Rect::from_center_size(Pos2::new(rect.left() + 38.0 + THUMB * 0.5, mid), Vec2::splat(THUMB));
        self.thumb(ui, thumb, item);
        self.more(ui, Pos2::new(rect.right() - 21.0, mid), index, false);
        let mut right = rect.right() - 44.0;
        if !self.narrow {
            let folder = self.lib.folders.links.folder_of(&item.item);
            let name = folder.and_then(|id| self.lib.folders.folders.iter().find(|f| f.id == id)).map(|f| f.name.as_str());
            let color = if name.is_some() { pal.text_secondary } else { pal.text_muted };
            let galley = controls::one_line(ui, name.unwrap_or("Chưa xếp"), role_font(TextRole::Label), color, 140.0);
            let tag = Rect::from_min_max(
                Pos2::new(right - galley.size().x - 16.0, mid - galley.size().y * 0.5 - 3.0),
                Pos2::new(right, mid + galley.size().y * 0.5 + 3.0),
            );
            if name.is_some() {
                ui.painter().rect_stroke(tag, CornerRadius::same(6), Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
            }
            ui.painter().galley(tag.min + Vec2::new(8.0, 3.0), galley, color);
            right = tag.left() - 12.0;
        }
        let left = thumb.right() + 12.0;
        let width = (right - left).max(20.0);
        let title = controls::one_line(ui, &item.title, role_font(TextRole::Body), pal.text_primary, width);
        let sub = controls::one_line(ui, &format!("{} · {}", item.source, item.time), role_font(TextRole::Label), pal.text_muted, width);
        let top = mid - (title.size().y + 2.0 + sub.size().y) * 0.5;
        let sub_top = top + title.size().y + 2.0;
        ui.painter().galley(Pos2::new(left, top), title, pal.text_primary);
        ui.painter().galley(Pos2::new(left, sub_top), sub, pal.text_muted);
    }

    fn cell(&mut self, ui: &egui::Ui, rect: Rect, index: usize) {
        let pal = self.pal;
        let item = &self.lib.items[index];
        self.body(ui, rect, index);
        let thumb = Rect::from_min_size(rect.min, Vec2::new(rect.width(), CELL_THUMB_HEIGHT));
        self.thumb(ui, thumb, item);
        if self.lib.selected.contains(&item.item) {
            ui.painter().rect_stroke(thumb, CornerRadius::same(8), Stroke::new(2.0_f32, pal.primary), egui::StrokeKind::Inside);
        }
        self.check(ui, thumb.left_top() + Vec2::splat(17.0), index);
        self.more(ui, thumb.right_top() + Vec2::new(-19.0, 19.0), index, true);
        let title = controls::one_line(ui, &item.title, role_font(TextRole::Body), pal.text_primary, rect.width());
        let sub_top = thumb.bottom() + 4.0 + title.size().y;
        ui.painter().galley(Pos2::new(rect.left(), thumb.bottom() + 4.0), title, pal.text_primary);
        let day = crate::clock::local_datetime(item.ts).map_or_else(|| item.time.clone(), |t| t.format("%d/%m/%Y").to_string());
        ui.painter().text(Pos2::new(rect.left(), sub_top), egui::Align2::LEFT_TOP, day, role_font(TextRole::Label), pal.text_muted);
    }
}
