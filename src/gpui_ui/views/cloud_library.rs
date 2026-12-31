//! "Kho": the Cloud conversation as a list of items in folders, in place of the messages.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, img, px, size, AnyElement, App, AppContext, Bounds, ClickEvent, Context, Div, Entity,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ObjectFit, ParentElement, Pixels, Point, Render,
    ScrollStrategy, SharedString, Size, StatefulInteractiveElement, Styled, StyledImage, Subscription, Task, Window,
};
use gpui_component::input::InputState;
use gpui_component::{v_virtual_list, VirtualListScrollHandle};

use super::message_media::video_disc;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_manager::is_safe_uin;
use crate::account_reset::BEING_WIPED;
use crate::app_core::cloud_items::{CloudItem, OpenTarget};
use crate::app_core::desktop::open_external_url;
use crate::app_core::events::GuiEvent;
use crate::app_core::model::cloud_library::{
    self as model, tile_mark, CloudLibrary, FolderChange, Follow, Line, NameTarget, Scope, Sort, Told, ViewQuery,
    KINDS, LOADING_OLDER,
};
use crate::app_core::textures::thumb_cache_key;
use crate::cloud_library::{Folder, ItemRef, MAX_NAME_CHARS};
use crate::gpui_ui::components::button::{Button, TextButton};
use crate::gpui_ui::components::chip::Chip;
use crate::gpui_ui::components::context_menu::{menu_popup, MenuLook, MenuRow, MenuState};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::menu::{menu_divider, MenuItem, NavItem, NavMark};
use crate::gpui_ui::components::notice::empty_state;
use crate::gpui_ui::components::paint::{spinner, SPINNER};
use crate::gpui_ui::components::popup::{popover, Close};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::files::{Away, FileAsk};
use crate::gpui_ui::pictures::{fitted, Shown};
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, pt_px, see_through, solid, through, transparent, white};
use crate::text_norm::truncate_chars;
use crate::thread_version::fingerprint;
use crate::ui_core::cloud_library::{
    grid, CELL_GAP, CELL_HEIGHT, CELL_THUMB_HEIGHT, CHECK, DAY_HEIGHT, FOOTER_HEIGHT, MENU_FOLDERS, MENU_WIDTH,
    NARROW_WIDTH, ROW_HEIGHT, SELECTION_BAR, SIDE_WIDTH, THUMB,
};
use crate::ui_core::lucide;
use crate::ui_core::photo_viewer::GalleryPhoto;
use crate::ui_core::tokens::fixed;
use crate::ui_core::type_scale::TextRole;
use crate::ui_core::workspace_layout::SHEET_RADIUS;

const FIND: &str = "Tìm trong kho";
/// Room a check mark or "⋯" takes clicks in.
const HIT: f32 = 30.0;
/// Pictures are kept in few sizes, as the width of a cell follows that of the window.
const FITTED_STEP: f32 = 128.0;
/// Between the drop target's name and the pointer.
const LABEL_AT: (f32, f32) = (14.0, 10.0);

#[derive(Clone)]
enum MenuFor {
    Item(ItemRef),
    Pick(Vec<ItemRef>),
    Folder(Folder),
}

/// What the measured list was laid out for: pictures side by side, and the size of a point.
type Laid = (Option<usize>, Pixels);

pub(super) struct LibraryPage {
    pub(super) data: CloudLibrary,
    search: Entity<InputState>,
    scroll: VirtualListScrollHandle,
    /// Heights of the drawn rows, the last one being the footer.
    rows: Rc<Vec<Size<Pixels>>>,
    laid: Laid,
    menu: Entity<MenuState>,
    menu_for: Option<MenuFor>,
    menu_at: Point<Pixels>,
    since: Instant,
    /// Looks at the messages again when a change had time to be saved.
    look_after: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

impl LibraryPage {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(FIND));
        let typed = cx.observe(&search, |view, field, cx| {
            let text = field.read(cx).value().to_string();
            view.narrow(|query| query.text = text, cx);
        });
        let menu = cx.new(|cx| MenuState::new(window, cx));
        let redraw = cx.observe(&menu, |_, _, cx| cx.notify());
        Self {
            data: CloudLibrary::default(),
            search,
            scroll: VirtualListScrollHandle::new(),
            rows: Rc::default(),
            laid: (None, px(0.0)),
            menu,
            menu_for: None,
            menu_at: Point::default(),
            since: cx.background_executor().now(),
            look_after: None,
            _subscriptions: [typed, redraw],
        }
    }
}

/// An item dragged onto a folder; the picked ones come along.
struct Dragged(ItemRef);

/// What follows the pointer meanwhile.
struct DragLabel {
    count: usize,
    /// Where in the dragged element the pointer took it.
    at: Point<Pixels>,
}

impl Render for DragLabel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let card = div()
            .px(pt(6.0))
            .py(pt(6.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(10.0))
            .shadow(popup_shadow(&pal, window))
            .role_text(TextRole::Label)
            .text_color(pal.text_primary)
            .child(format!("{} mục", self.count));
        let left = self.at.x + pt_px(LABEL_AT.0, window);
        div().flex().pl(left).pt(self.at.y + pt_px(LABEL_AT.1, window)).child(card)
    }
}

/// Where an element was drawn, for a menu that opens next to it.
type Spot = Rc<Cell<Bounds<Pixels>>>;

fn spot() -> (Spot, impl IntoElement) {
    let place = Spot::default();
    let kept = place.clone();
    (place, canvas(move |bounds, _, _| kept.set(bounds), |_, (), _, _| ()).absolute().inset_0())
}

/// Keeps a press on `control` from the row around it.
fn on_top(control: impl IntoElement) -> Div {
    div().flex_none().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(control)
}

fn item_id(part: &str, item: &ItemRef) -> SharedString {
    format!("kho-{part}-{}-{}", item.msg_id, item.cli_msg_id).into()
}

/// Rows that scroll when there are many.
fn folder_rows(rows: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    let list = div().id("kho-menu-folders").flex().flex_col().gap(pt(2.0)).max_h(pt(MENU_FOLDERS));
    list.overflow_y_scroll().children(rows).into_any_element()
}

impl Workspace {
    /// Whether the open conversation is the account's own Cloud.
    pub(super) fn cloud_is_open(&self) -> bool {
        let is_own =
            |open: &crate::chat::Thread| model::is_own_cloud(&self.account.send2me_id, &open.id, open.is_group);
        self.data.selected().is_some_and(is_own)
    }

    /// Whether "Kho" is in the place of the messages.
    pub fn shows_library(&self, cx: &App) -> bool {
        self.settings.read(cx).cloud_library_view && self.cloud_is_open()
    }

    /// The same before drawing: a jump to a message leaves "Kho".
    pub(super) fn settle_library(&self, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.data.selected().map(|open| &open.id).filter(|_| self.cloud_is_open()) else { return false };
        self.settings.update(cx, |settings, _| model::is_shown(settings, &self.data, id))
    }

    /// Header switch "Tin nhắn | Kho".
    pub(super) fn show_library(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, cx| {
            settings.cloud_library_view = shown;
            settings.save();
            cx.notify();
        });
        if shown {
            self.end_chat_search(cx);
            self.close_stickers(cx);
            self.message_menu.update(cx, |menu, cx| menu.forget(cx));
            self.deselect_text(cx);
        } else {
            self.leave_library(cx);
        }
        cx.notify();
    }

    /// "Kho" is no longer drawn, or the app is being locked.
    pub(super) fn leave_library(&mut self, cx: &mut Context<Self>) {
        self.library.menu.update(cx, |menu, cx| menu.forget(cx));
        self.library.menu_for = None;
        self.library.data.close_dialogs();
    }

    pub(super) fn focus_library_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.library.search.update(cx, |field, cx| field.focus(window, cx));
    }

    pub fn library(&self) -> &CloudLibrary {
        &self.library.data
    }

    /// Change what the list shows, and start at its top.
    fn narrow(&mut self, change: impl FnOnce(&mut ViewQuery), cx: &mut Context<Self>) {
        let before = self.library.data.query.clone();
        change(&mut self.library.data.query);
        if self.library.data.query != before {
            self.library.scroll.scroll_to_item(0, ScrollStrategy::Top);
            cx.notify();
        }
    }

    /// Send an answer of the store back to this screen.
    fn library_reply(cx: &mut Context<Self>) -> impl FnOnce(GuiEvent) + Send + 'static {
        let (reply, answer) = std::sync::mpsc::channel();
        let answer = cx.background_spawn(async move { answer.recv() });
        cx.spawn(async move |view, cx| {
            if let Ok(event) = answer.await {
                let _ = view.update(cx, |view, cx| view.library_came(event, cx));
            }
        })
        .detach();
        move |event| {
            let _ = reply.send(event);
        }
    }

    /// The store answered for the library of this screen.
    pub fn library_came(&mut self, event: GuiEvent, cx: &mut Context<Self>) {
        let GuiEvent::CloudLibrary { event, .. } = event else { return };
        match self.library.data.came(event) {
            Told::Nothing | Told::NameRefused => {}
            Told::Done(text) => cx.emit(WorkspaceEvent::Told(text)),
            Told::Failed(why) => cx.emit(WorkspaceEvent::Warned(why)),
        }
        cx.notify();
    }

    fn change_folders(&mut self, change: Option<FolderChange>, cx: &mut Context<Self>) {
        if let Some(change) = change.filter(|_| is_safe_uin(&self.account.uin)) {
            model::change(self.stamp(), change, Self::library_reply(cx));
        }
        cx.notify();
    }

    /// Read the library when the conversation changed.
    fn follow_library(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.data.selected().filter(|_| is_safe_uin(&self.account.uin) && !self.wiping) else {
            return;
        };
        let now = cx.background_executor().now().duration_since(self.library.since).as_secs_f64();
        match self.library.data.follow(&open.id, fingerprint(&open.messages), now) {
            Follow::Rest => {}
            Follow::LookAfter(wait) => {
                self.library.look_after = Some(cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(Duration::from_secs_f64(wait)).await;
                    let _ = view.update(cx, |_, cx| cx.notify());
                }));
            }
            Follow::Read => {
                let (id, live) = (open.id.clone(), open.messages.clone());
                model::read(self.stamp(), id, live, Self::library_reply(cx));
            }
        }
    }

    /// Whether the folders have to stay as they are for now, which the user is told.
    fn folders_wait(&self, cx: &mut Context<Self>) -> bool {
        if self.wiping {
            cx.emit(WorkspaceEvent::Told(BEING_WIPED.to_owned()));
        }
        self.wiping
    }

    fn ask_folder_name(&mut self, target: NameTarget, cx: &mut Context<Self>) {
        self.library.data.ask_name(target);
        cx.emit(WorkspaceEvent::AskFolder);
        cx.notify();
    }

    /// The name in the dialog was changed.
    pub fn type_folder_name(&mut self, text: String, cx: &mut Context<Self>) {
        if let Some(dialog) = self.library.data.name_dialog.as_mut().filter(|dialog| dialog.text != text) {
            dialog.text = text;
            dialog.error.clear();
            cx.notify();
        }
    }

    pub fn save_folder_name(&mut self, cx: &mut Context<Self>) {
        if self.folders_wait(cx) {
            return;
        }
        let change = self.library.data.save_name();
        self.change_folders(change, cx);
    }

    pub fn remove_folder(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.folders_wait(cx) {
            return;
        }
        let change = self.library.data.delete_folder(id);
        if change.is_none() {
            cx.emit(WorkspaceEvent::AskFolder);
        }
        self.change_folders(change, cx);
    }

    pub fn delete_folder_confirmed(&mut self, cx: &mut Context<Self>) {
        if self.folders_wait(cx) {
            return;
        }
        let change = self.library.data.delete_confirmed();
        self.change_folders(change, cx);
    }

    pub fn close_folder_dialog(&mut self, cx: &mut Context<Self>) {
        self.library.data.close_dialogs();
        cx.notify();
    }

    fn move_items(&mut self, items: Vec<ItemRef>, folder: Option<i64>, cx: &mut Context<Self>) {
        if self.folders_wait(cx) {
            return;
        }
        let change = self.library.data.move_items(items, folder);
        self.change_folders(Some(change), cx);
    }

    fn library_menu(&mut self, menu: MenuFor, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.library.menu_for = Some(menu);
        self.library.menu_at = at;
        self.library.menu.update(cx, |menu, cx| menu.open(at, window, cx));
        cx.notify();
    }

    fn show_in_chat(&mut self, item: &ItemRef, cx: &mut Context<Self>) {
        let Some(id) = self.library.data.find(item).map(|item| item.message_id.clone()) else { return };
        self.show_library(false, cx);
        self.open_message(&id, None, cx);
    }

    fn open_item(&mut self, item: &ItemRef, cx: &mut Context<Self>) {
        let Some(item_here) = self.library.data.find(item).cloned() else { return };
        let CloudItem { open, message_id, title, sender, time, .. } = item_here;
        match open {
            OpenTarget::Message => self.show_in_chat(item, cx),
            OpenTarget::Url(url) => {
                if let Err(why) = open_external_url(&url) {
                    cx.emit(WorkspaceEvent::Warned(why));
                }
            }
            OpenTarget::Photo { thumb, full } => {
                let photo = GalleryPhoto {
                    tex_key: thumb_cache_key(&thumb),
                    thumb_url: thumb,
                    full_url: full,
                    title,
                    sender,
                    time,
                };
                self.look_at(photo, cx);
            }
            OpenTarget::File { url, name } => {
                let away = Away::Download(url.clone());
                self.file_asked(FileAsk::Open { url, msg_id: message_id, file_name: name, away }, cx);
            }
            OpenTarget::Video { url } => self.file_asked(FileAsk::Video(url), cx),
        }
    }

    fn older_items(&mut self, cx: &mut Context<Self>) {
        self.ask_older();
        let asked = self.data.selected().is_some_and(|open| self.data.hydrating_threads.contains(&open.id));
        if asked && !self.stored_only {
            cx.emit(WorkspaceEvent::Told(LOADING_OLDER.to_owned()));
        }
        cx.notify();
    }

    /// The library in place of the message stream and composer.
    pub(super) fn render_library(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.follow_library(cx);
        let pal = palette(cx);
        let narrow = width < NARROW_WIDTH;
        let side = (!narrow).then(|| self.library_folders(window, cx));
        let pad = if narrow { 10.0 } else { 18.0 };
        let room = width - 2.0 * pad - if narrow { 0.0 } else { SIDE_WIDTH };
        let list = self.library_list(room, narrow, window, cx);
        let bar = (self.library.data.selected_count() > 0).then(|| self.selection_bar(cx));
        let content = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(pt(pad))
            .pt(pt(12.0))
            .child(self.library_tools(narrow, cx))
            .child(div().relative().flex().flex_col().flex_1().min_h_0().mt(pt(8.0)).child(list))
            .children(bar);
        let menu = self.open_library_menu(window, cx);
        let page = div().flex().flex_1().min_h_0().w_full().bg(through(&pal, pal.bg_chat_canvas));
        page.children(side).child(content).children(menu)
    }

    fn library_folders(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let mut everything = Vec::new();
        let mut folders = Vec::new();
        for (scope, name, count) in self.library.data.scopes() {
            let glyph = match scope {
                Scope::All => lucide::LIST,
                Scope::Unfiled => lucide::ARCHIVE,
                Scope::Folder(_) => lucide::FOLDER,
            };
            let row = self.scope_row(scope, glyph, name, count, cx);
            if matches!(scope, Scope::Folder(_)) { &mut folders } else { &mut everything }.push(row);
        }
        let add = NavItem::new("kho-new-folder", NavMark::Icon(lucide::PLUS), "Thư mục mới", false)
            .on_click(cx.listener(|view, _, _, cx| view.ask_folder_name(NameTarget::New(Vec::new()), cx)));
        let heading = div().h(pt(20.0)).pl(pt(8.0)).role_text(TextRole::Caption).text_color(pal.text_muted);
        div()
            .id("kho-folders")
            .flex()
            .flex_col()
            .flex_none()
            .w(pt(SIDE_WIDTH))
            .h_full()
            .gap(pt(2.0))
            .px(pt(8.0))
            .py(pt(12.0))
            .bg(pal.bg_sidebar)
            .when(pal.is_deep, |el| el.rounded_bl(pt(SHEET_RADIUS)))
            .border_r(pt(1.0))
            .border_color(pal.border)
            .overflow_y_scroll()
            .children(everything)
            .child(heading.mt(pt(10.0)).mb(pt(4.0)).child("Thư mục"))
            .children(folders)
            .child(div().flex_none().child(add))
    }

    /// Row of the folder column; items are dropped on it.
    fn scope_row(
        &self,
        scope: Scope,
        glyph: &'static str,
        name: String,
        count: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = SharedString::from(match scope {
            Scope::All => "kho-all".to_owned(),
            Scope::Unfiled => "kho-unfiled".to_owned(),
            Scope::Folder(id) => format!("kho-folder-{id}"),
        });
        let selected = self.library.data.query.scope == scope;
        let row = NavItem::new(id, NavMark::Icon(glyph), name, selected)
            .count(count, false)
            .on_click(cx.listener(move |view, _, _, cx| view.narrow(|query| query.scope = scope, cx)));
        let row = div().flex_none().relative().child(row);
        let target = match scope {
            Scope::All => return row.into_any_element(),
            Scope::Unfiled => None,
            Scope::Folder(id) => Some(id),
        };
        let primary = palette(cx).primary;
        let dropped = cx.listener(move |view, items: &Dragged, _, cx| {
            view.move_items(view.library.data.dragged(&items.0), target, cx)
        });
        let frame = div().absolute().inset_0().rounded(pt(6.0)).border(pt(1.5)).border_color(transparent());
        let frame = frame.drag_over::<Dragged>(move |style, _, _, _| style.border_color(primary)).on_drop(dropped);
        let folder = target.and_then(|id| self.library.data.folder(id)).cloned();
        row.child(frame)
            .when_some(folder, |row, folder| {
                let open = cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    view.library_menu(MenuFor::Folder(folder.clone()), event.position, window, cx);
                });
                row.on_mouse_down(MouseButton::Right, open)
            })
            .into_any_element()
    }

    fn library_tools(&self, narrow: bool, cx: &mut Context<Self>) -> Div {
        let view = cx.entity();
        let sort = self.library.data.query.sort;
        let trigger = Chip::new("kho-sort", sort.label(), false).trailing(lucide::CHEVRON_DOWN);
        let sorts = popover("kho-sort-menu", trigger, 200.0, move |close, _, _| {
            let row = |choice: Sort| {
                let (view, close) = (view.clone(), close.clone());
                let row = MenuItem::new(choice.label(), choice.label());
                let row = if choice == sort { row.icon(lucide::CHECK) } else { row };
                row.on_click(move |_, window, cx| {
                    close(window, cx);
                    view.update(cx, |view, cx| view.narrow(|query| query.sort = choice, cx));
                })
                .into_any_element()
            };
            spaced(Sort::ALL.map(row))
        });
        let field = TextField::new(&self.library.search, FIND).search();
        let line = div().flex().items_center().gap(pt(8.0)).h(pt(28.0));
        let line = line.child(div().flex_1().min_w_0().child(field)).child(div().flex_none().child(sorts));
        let chips = KINDS.map(|(kind, label)| {
            let id = SharedString::from(format!("kho-kind-{label}"));
            let pick = cx.listener(move |view, _, _, cx| view.narrow(|query| query.kind = kind, cx));
            Chip::new(id, label, self.library.data.query.kind == kind).on_click(pick)
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(pt(8.0))
            .children(narrow.then(|| self.folder_choice(cx)))
            .child(line)
            .child(div().flex().flex_wrap().gap(pt(8.0)).children(chips))
    }

    /// Folder choice of a narrow window, with the actions the column has on right click.
    fn folder_choice(&self, cx: &mut Context<Self>) -> Div {
        let lib = &self.library.data;
        let (rows, scope, folder) = (lib.scopes(), lib.query.scope, lib.current_folder().cloned());
        let (name, count) =
            rows.iter().find(|row| row.0 == scope).map_or(("Tất cả", lib.items.len()), |row| (&row.1, row.2));
        let label = format!("{} {} ({count})", lucide::FOLDER, truncate_chars(name, 28));
        let trigger = Chip::new("kho-folder", label, false).trailing(lucide::CHEVRON_DOWN);
        let view = cx.entity();
        let menu = popover("kho-folder-menu", trigger, 200.0, move |close, _, cx| {
            let act = |act: Act| closing(&view, close, act);
            let choices = rows.iter().enumerate().map(|(index, (choice, name, count))| {
                let choice = *choice;
                let row = MenuItem::new(("kho-scope", index), format!("{name} ({count})"));
                let row = if choice == scope { row.icon(lucide::CHECK) } else { row };
                let pick = act(Rc::new(move |view, cx| view.narrow(|query| query.scope = choice, cx)));
                row.on_click(pick).into_any_element()
            });
            let new = MenuItem::new("kho-add", "Thư mục mới").icon(lucide::PLUS);
            let new = new.on_click(act(Rc::new(|view, cx| view.ask_folder_name(NameTarget::New(Vec::new()), cx))));
            let mut all = vec![folder_rows(choices), menu_divider(cx).into_any_element(), new.into_any_element()];
            if let Some(id) = folder.as_ref().map(|folder| folder.id) {
                let rename = rename_row();
                let rename =
                    rename.on_click(act(Rc::new(move |view, cx| view.ask_folder_name(NameTarget::Rename(id), cx))));
                let delete = delete_row().on_click(act(Rc::new(move |view, cx| view.remove_folder(id, cx))));
                all.extend([rename.into_any_element(), delete.into_any_element()]);
            }
            spaced(all)
        });
        div().flex().child(menu)
    }

    /// "Đã chọn N" at the bottom, so ticking an item never moves the rows under the pointer.
    fn selection_bar(&self, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let (place, measured) = spot();
        let pick = cx.listener(move |view, _, window, cx| {
            let items = view.library.data.selection();
            view.library_menu(MenuFor::Pick(items), place.get().origin, window, cx);
        });
        let drop = cx.listener(|view, _, _, cx| {
            view.library.data.deselect();
            cx.notify();
        });
        let count = format!("Đã chọn {}", self.library.data.selected_count());
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(pt(SELECTION_BAR))
            .my(pt(8.0))
            .px(pt(12.0))
            .gap(pt(8.0))
            .rounded(pt(8.0))
            .bg(pal.bg_selected)
            .role_text(TextRole::Body)
            .text_color(pal.text_primary)
            .child(div().flex_1().min_w_0().truncate().strong().child(count))
            .child(
                div()
                    .relative()
                    .child(Button::primary("kho-file", "Chuyển vào thư mục").on_click(pick))
                    .child(measured),
            )
            .child(Button::secondary("kho-deselect", "Bỏ chọn").on_click(drop))
    }

    fn library_list(&mut self, width: f32, narrow: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let column = || div().flex().flex_col().size_full();
        if !self.library.data.loaded {
            let waiting = div().flex().justify_center().pt(pt(48.0));
            if !self.library.data.failed {
                return waiting.child(spinner("kho-loading", SPINNER, pal.text_muted)).into_any_element();
            }
            let title = "Không đọc được kho trên máy này";
            let failed = empty_state(lucide::CLOUD, title, "Tin nhắn vẫn còn trong dạng Tin nhắn.", cx);
            let again = Button::secondary("kho-again", "Thử lại").on_click(cx.listener(|view, _, _, cx| {
                view.library.data.retry();
                cx.notify();
            }));
            let again = div().flex().justify_center().pt(pt(8.0)).child(again);
            return column().child(failed).child(again).into_any_element();
        }
        let changed = self.library.data.refresh_shown(chrono::Local::now().date_naive());
        let is_grid = self.library.data.is_grid();
        let room = width - BAR_ROOM;
        let (columns, cell) = grid(room);
        let laid = (is_grid.then_some(columns), pt_px(1.0, window));
        if changed || self.library.laid != laid {
            self.library.laid = laid;
            self.library.rows = Rc::new(self.row_sizes(laid, window));
        }
        if self.library.rows.len() == 1 {
            let (title, hint) = self.library.data.empty_text();
            let nothing = empty_state(lucide::FOLDER_OPEN, title, hint, cx);
            return column().child(nothing).child(self.library_footer(cx).mt(pt(12.0))).into_any_element();
        }
        let scroll = self.library.scroll.clone();
        let rows =
            v_virtual_list(cx.entity(), "kho-rows", self.library.rows.clone(), move |view, range, window, cx| {
                let draw = |index| view.library_row(index, (is_grid.then_some(columns), cell), narrow, window, cx);
                range.map(draw).collect::<Vec<AnyElement>>()
            });
        let bar = scrolling::bar(&scroll, window, cx);
        div().relative().size_full().child(rows.track_scroll(&scroll)).child(bar).into_any_element()
    }

    fn row_sizes(&self, (columns, _): Laid, window: &Window) -> Vec<Size<Pixels>> {
        let row = |height: f32| size(px(0.0), pt_px(height, window));
        let Some(shown) = self.library.data.shown() else { return vec![row(FOOTER_HEIGHT)] };
        let mut sizes: Vec<_> = match columns {
            Some(columns) => vec![row(CELL_HEIGHT + CELL_GAP); shown.items.len().div_ceil(columns)],
            None => {
                let height = |line: &(f32, Line)| if matches!(line.1, Line::Day(_)) { DAY_HEIGHT } else { ROW_HEIGHT };
                shown.lines.iter().map(|line| row(height(line))).collect()
            }
        };
        sizes.push(row(FOOTER_HEIGHT));
        sizes
    }

    /// Line number `index` of the list, or of the grid of so many columns this wide.
    fn library_row(
        &self,
        index: usize,
        (columns, cell): (Option<usize>, f32),
        narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(shown) = self.library.data.shown() else { return div().into_any_element() };
        let row = div().w_full().pr(pt(BAR_ROOM));
        if let Some(columns) = columns {
            let first = index * columns;
            let last = (first + columns).min(shown.items.len());
            let Some(items) = shown.items.get(first..last).filter(|items| !items.is_empty()) else {
                return self.library_footer(cx).into_any_element();
            };
            let items = items.iter().filter_map(|at| self.library.data.items.get(*at));
            let cells: Vec<_> = items.map(|item| self.library_cell(item, cell, window, cx)).collect();
            return row.flex().gap(pt(CELL_GAP)).children(cells).into_any_element();
        }
        match shown.lines.get(index).map(|line| &line.1) {
            Some(Line::Day(day)) => {
                let day = div().role_text(TextRole::Caption).text_color(palette(cx).text_muted).child(day.clone());
                row.flex().h(pt(DAY_HEIGHT)).pb(pt(7.5)).items_end().child(day).into_any_element()
            }
            Some(Line::Item(at)) => {
                let item = self.library.data.items.get(*at).map(|item| self.library_item(item, narrow, window, cx));
                row.h(pt(ROW_HEIGHT)).py(pt(1.0)).children(item).into_any_element()
            }
            None => self.library_footer(cx).into_any_element(),
        }
    }

    /// The pressed, dragged and right-clicked element of an item, without its look.
    fn library_target(&self, item: &CloudItem, window: &mut Window, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let selected = self.library.data.is_selected(&item.item);
        let (key, menu_key) = (item.item.clone(), item.item.clone());
        let view = cx.entity();
        let click = Self::on_click(cx, move |view, _, cx| {
            if view.library.data.selected_count() == 0 {
                view.open_item(&key, cx);
            } else {
                view.library.data.toggle(&key);
                cx.notify();
            }
        });
        let menu = cx.listener(move |view, event: &MouseDownEvent, window, cx| {
            view.library_menu(MenuFor::Item(menu_key.clone()), event.position, window, cx);
        });
        Press::new(item_id("item", &item.item), format!("{}, {}, {}", item.title, item.source, item.time))
            .toggle(Role::Button, selected)
            .radius(8.0)
            .on_click(Some(click))
            .render(window, cx)
            .on_mouse_down(MouseButton::Right, menu)
            .on_drag(Dragged(item.item.clone()), move |dragged, at, _, cx| {
                let count = view.read(cx).library.data.dragged(&dragged.0).len();
                cx.new(|_| DragLabel { count, at })
            })
    }

    fn library_check(&self, item: &CloudItem, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let on = self.library.data.is_selected(&item.item);
        let key = item.item.clone();
        let toggle = Self::on_click(cx, move |view, _, cx| {
            view.library.data.toggle(&key);
            cx.notify();
        });
        let id = item_id("check", &item.item);
        let mark = div().flex().items_center().justify_center().size(pt(CHECK)).rounded(pt(4.0)).map(|mark| {
            if on {
                mark.bg(pal.primary).text_color(pal.primary_fg).child(icon(lucide::CHECK, 13.0))
            } else {
                let mark = mark.bg(pal.bg_chat_canvas).border(pt(1.5)).border_color(pal.text_muted);
                mark.group_hover(id.clone(), |style| style.border_color(pal.primary))
            }
        });
        let press =
            Press::new(id.clone(), format!("Chọn {}", item.title)).toggle(Role::CheckBox, on).on_click(Some(toggle));
        on_top(press.render(window, cx).group(id).size(pt(HIT)).justify_center().child(mark))
    }

    fn library_more(&self, item: &CloudItem, on_picture: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let (place, measured) = spot();
        let key = item.item.clone();
        let open = Self::on_click(cx, move |view, window, cx| {
            view.library_menu(MenuFor::Item(key.clone()), place.get().bottom_left(), window, cx);
        });
        let press = Press::new(item_id("more", &item.item), format!("Thao tác với {}", item.title));
        let button = press.on_click(Some(open)).render(window, cx);
        let button = button.size(pt(HIT)).justify_center().text_color(pal.text_secondary);
        let button = if on_picture {
            button.bg(pal.bg_elevated.opacity(210.0 / 255.0)).hover(|style| style.bg(pal.bg_elevated))
        } else {
            button.hover(|style| style.bg(pal.bg_input_track))
        };
        on_top(button.child(icon(lucide::ELLIPSIS, 16.0)).child(measured))
    }

    fn library_thumb(&self, item: &CloudItem, (width, height): (f32, f32), window: &mut Window, cx: &mut App) -> Div {
        let frame = div().relative().flex().flex_none().items_center().justify_center();
        let frame = frame.w(pt(width)).h(pt(height)).rounded(pt(8.0)).overflow_hidden();
        let side = (2.0 * width.max(height) / FITTED_STEP).ceil() * FITTED_STEP;
        let shown = item.thumb.as_ref().map(|url| fitted(thumb_cache_key(url), url, side, window, cx));
        let film = match &item.open {
            OpenTarget::Video { url } => {
                let state = self.files.read(cx).video(url, &self.account.uin);
                Some(video_disc(state, 26.0, icon(lucide::FILM, 14.0).into_any_element()))
            }
            _ => None,
        };
        if let Some(Shown::Ready(picture)) = shown {
            let film = film.map(|film| {
                let film = film.absolute().left(pt(0.5 * width - 13.0)).top(pt(0.5 * height - 13.0));
                film.bg(see_through(fixed::MEDIA_CONTROLS_BG))
            });
            let picture = img(picture).size_full().rounded(pt(8.0)).object_fit(ObjectFit::Cover);
            return frame.child(picture).children(film);
        }
        let mark = tile_mark(item.tile);
        let pal = palette(cx);
        let frame = frame.bg(mark.color.map_or(pal.primary, solid)).text_color(mark.color.map_or(pal.primary_fg, |_| white()));
        if let Some(film) = film {
            frame.child(film)
        } else if mark.is_icon {
            frame.child(icon(mark.text, 18.0))
        } else {
            frame.role_text(TextRole::Label).strong().child(mark.text)
        }
    }

    fn library_item(&self, item: &CloudItem, narrow: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let folder = (!narrow).then(|| {
            let name = self.library.data.folder_of(&item.item).map(|folder| folder.name.clone());
            let tag = div().flex_none().max_w(pt(156.0)).px(pt(7.0)).py(pt(2.0)).rounded(pt(6.0)).border(pt(1.0));
            let tag = tag.ml(pt(12.0)).truncate().role_text(TextRole::Label);
            match name {
                Some(name) => tag.border_color(pal.border).text_color(pal.text_secondary).child(written(name)),
                None => tag.border_color(transparent()).text_color(pal.text_muted).child("Chưa xếp"),
            }
        });
        let title = div().truncate().role_text(TextRole::Body).text_color(pal.text_primary);
        let about = div().truncate().role_text(TextRole::Label).text_color(pal.text_muted);
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(pt(2.0))
            .ml(pt(12.0))
            .child(title.child(written(item.title.clone())))
            .child(about.child(written(format!("{} · {}", item.source, item.time))));
        let selected = self.library.data.is_selected(&item.item);
        self.library_target(item, window, cx)
            .size_full()
            .pl(pt(2.0))
            .pr(pt(6.0))
            .map(|row| if selected { row.bg(pal.bg_selected) } else { row.hover(|style| style.bg(pal.bg_hover)) })
            .child(self.library_check(item, window, cx))
            .child(self.library_thumb(item, (THUMB, THUMB), window, cx).ml(pt(6.0)))
            .child(words)
            .children(folder)
            .child(self.library_more(item, false, window, cx).ml(pt(8.0)))
            .into_any_element()
    }

    fn library_cell(&self, item: &CloudItem, width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let day = crate::clock::local_datetime(item.ts);
        let day = day.map_or_else(|| item.time.clone(), |day| day.format("%d/%m/%Y").to_string());
        let ring = self
            .library
            .data
            .is_selected(&item.item)
            .then(|| div().absolute().inset_0().rounded(pt(8.0)).border(pt(2.0)).border_color(pal.primary));
        let picture = div()
            .relative()
            .flex_none()
            .child(self.library_thumb(item, (width, CELL_THUMB_HEIGHT), window, cx))
            .children(ring)
            .child(self.library_check(item, window, cx).absolute().left(pt(2.0)).top(pt(2.0)))
            .child(self.library_more(item, true, window, cx).absolute().right(pt(4.0)).top(pt(4.0)));
        let title = div().truncate().role_text(TextRole::Body).text_color(pal.text_primary);
        self.library_target(item, window, cx)
            .flex_col()
            .items_start()
            .w(pt(width))
            .h(pt(CELL_HEIGHT))
            .child(picture)
            .child(title.w_full().mt(pt(4.0)).child(written(item.title.clone())))
            .child(div().role_text(TextRole::Label).text_color(pal.text_muted).child(day))
            .into_any_element()
    }

    fn library_footer(&self, cx: &Context<Self>) -> Div {
        let pal = palette(cx);
        let id = self.data.selected().map(|open| open.id.as_str()).unwrap_or_default();
        let loading = self.data.hydrating_threads.contains(id);
        let complete = self.data.history_reached_start.contains(id);
        let line = |text: &'static str| div().role_text(TextRole::Label).text_color(pal.text_muted).child(text);
        let more = if complete {
            line("Đã tải hết tin cũ.").into_any_element()
        } else {
            let text = if loading { "Đang tải tin cũ…" } else { "Tải thêm tin cũ" };
            let older = cx.listener(|view, _, _, cx| view.older_items(cx));
            TextButton::new("kho-older", None, text).enabled(!loading).on_click(older).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .w_full()
            .h(pt(FOOTER_HEIGHT))
            .pt(pt(16.0))
            .gap(pt(6.0))
            .child(line("Kho chỉ hiện tin đã tải về máy này."))
            .child(more)
    }

    /// The open "⋯", folder or "Chuyển vào thư mục" menu.
    fn open_library_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let menu = self.library.menu_for.clone()?;
        let (state, view, lib) = (self.library.menu.clone(), cx.entity(), &self.library.data);
        let rows = |close: &Close, _: &mut Window, cx: &mut App| {
            let act = |act: Act| closing(&view, close, act);
            let mut rows: Vec<MenuRow> = Vec::new();
            match menu {
                MenuFor::Folder(folder) => {
                    let id = folder.id;
                    let rename = act(Rc::new(move |view, cx| view.ask_folder_name(NameTarget::Rename(id), cx)));
                    let delete = act(Rc::new(move |view, cx| view.remove_folder(id, cx)));
                    rows.extend([rename_row().on_click(rename).into(), delete_row().on_click(delete).into()]);
                }
                MenuFor::Pick(items) => {
                    let shared = lib.shared_folder(&items);
                    let to = |folder: Option<i64>| {
                        let items = items.clone();
                        act(Rc::new(move |view, cx| view.move_items(items.clone(), folder, cx)))
                    };
                    if !lib.folders.folders.is_empty() {
                        let folders = lib.folders.folders.iter().map(|folder| {
                            let glyph = if shared == Some(folder.id) { lucide::CHECK } else { lucide::FOLDER };
                            let id = SharedString::from(format!("kho-to-{}", folder.id));
                            let row = MenuItem::new(id, folder.name.clone()).icon(glyph);
                            row.on_click(to(Some(folder.id))).into_any_element()
                        });
                        rows.extend([folder_rows(folders).into(), menu_divider(cx).into()]);
                    }
                    rows.push(MenuItem::new("kho-unfile", "Chưa xếp").icon(lucide::ARCHIVE).on_click(to(None)).into());
                    let new = act(Rc::new(move |view, cx| view.ask_folder_name(NameTarget::New(items.clone()), cx)));
                    rows.push(MenuItem::new("kho-add", "Thư mục mới").icon(lucide::PLUS).on_click(new).into());
                }
                MenuFor::Item(key) => {
                    let Some(item) = lib.find(&key) else { return rows };
                    let on = |run: fn(&mut Self, &ItemRef, &mut Context<Self>)| {
                        let key = key.clone();
                        act(Rc::new(move |view, cx| run(view, &key, cx)))
                    };
                    if item.open != OpenTarget::Message {
                        let open = MenuItem::new("kho-open", "Mở").icon(lucide::EXTERNAL_LINK);
                        rows.push(open.on_click(on(Self::open_item)).into());
                    }
                    let show = MenuItem::new("kho-show", "Xem trong tin nhắn").icon(lucide::MESSAGE_SQUARE);
                    rows.push(show.on_click(on(Self::show_in_chat)).into());
                    rows.push(menu_divider(cx).into());
                    let (chosen, view) = (key.clone(), view.clone());
                    let pick = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        view.update(cx, |view, cx| {
                            view.library_menu(MenuFor::Pick(vec![chosen.clone()]), view.library.menu_at, window, cx);
                        });
                    };
                    rows.push(
                        MenuItem::new("kho-move", "Chuyển vào thư mục…").icon(lucide::FOLDER).on_click(pick).into(),
                    );
                    if lib.folder_of(&key).is_some() {
                        let out = MenuItem::new("kho-out", "Bỏ khỏi thư mục").icon(lucide::X);
                        let leave = on(|view, key, cx| view.move_items(vec![key.clone()], None, cx));
                        rows.push(out.on_click(leave).into());
                    }
                }
            }
            rows
        };
        menu_popup(&state, MenuLook::Page, MENU_WIDTH, rows, window, cx)
    }
}

/// What a row of a menu does.
type Act = Rc<dyn Fn(&mut Workspace, &mut Context<Workspace>)>;

/// Closes the menu, then does `act`.
fn closing(view: &Entity<Workspace>, close: &Close, act: Act) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let (view, close) = (view.clone(), close.clone());
    move |_, window, cx| {
        close(window, cx);
        view.update(cx, |view, cx| act(view, cx));
    }
}

/// The rows of a menu below a chip, which stand a little apart.
fn spaced(rows: impl IntoIterator<Item = AnyElement>) -> Vec<AnyElement> {
    vec![div().flex().flex_col().gap(pt(6.0)).children(rows).into_any_element()]
}

fn rename_row() -> MenuItem {
    MenuItem::new("kho-rename", "Đổi tên").icon(lucide::PENCIL)
}

fn delete_row() -> MenuItem {
    MenuItem::new("kho-delete", "Xóa thư mục (giữ lại các mục)").icon(lucide::TRASH_2).danger()
}

/// `text` cut to the longest folder name.
pub(super) fn folder_name(text: &str) -> &str {
    let end: Range<usize> = 0..text.char_indices().nth(MAX_NAME_CHARS).map_or(text.len(), |(at, _)| at);
    &text[end]
}
