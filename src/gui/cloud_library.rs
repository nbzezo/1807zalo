//! "Kho" on egui: the Cloud conversation as a list of items in folders. Its rules are in
//! [`crate::app_core::model::cloud_library`].

use super::controls::{self, NavItem, NavMark};
use super::*;
use crate::app_core::drive_files as playback;
use crate::app_core::cloud_items::{CloudItem, CloudLibraryEvent, OpenTarget, Tile};
use crate::app_core::model::cloud_library::{
    self as model, tile_mark, CloudLibrary, Follow, FolderChange, Line, NameTarget, Scope, Sort, Told, KINDS,
};
use crate::cloud_library::{Folder, ItemRef};
use crate::ui_core::cloud_library::{
    grid, CELL_GAP, CELL_HEIGHT, CELL_THUMB_HEIGHT, CHECK, DAY_HEIGHT, FOOTER_HEIGHT, MENU_FOLDERS, MENU_WIDTH,
    NARROW_WIDTH, ROW_HEIGHT, SELECTION_BAR, SIDE_WIDTH, THUMB,
};

enum MenuKind {
    Item(ItemRef),
    Pick(Vec<ItemRef>),
    Folder(Folder),
}

struct OpenMenu {
    at: Pos2,
    kind: MenuKind,
}

/// Account-scoped state of the library.
#[derive(Default)]
pub(crate) struct CloudLibraryState {
    data: CloudLibrary,
    menu: Option<OpenMenu>,
    /// The field of the folder name had the focus.
    name_focused: bool,
    focus_search: bool,
}

/// Items dragged onto a folder.
struct DraggedItems(Vec<ItemRef>);

enum KhoAction {
    Open(ItemRef),
    ShowInChat(ItemRef),
    Toggle(ItemRef),
    Menu(Pos2, MenuKind),
    Move(Vec<ItemRef>, Option<i64>),
    NameDialog(NameTarget),
    DeleteFolder(i64),
    Scope(Scope),
    ClearSelection,
    LoadOlder,
    Reload,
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
        model::is_own_cloud(&self.acct.profile.send2me_id, thread_id, is_group)
    }

    /// Whether the Cloud conversation shows as "Kho". A jump to one of its messages (search,
    /// reminder, "Xem trong tin nhắn") always shows the messages.
    pub(super) fn cloud_library_shown(&mut self, thread_id: &str, is_group: bool) -> bool {
        self.is_own_cloud(thread_id, is_group) && model::is_shown(&mut self.settings, &self.acct.thread_data, thread_id)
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
                self.stickers.open = false;
            }
        }
    }

    pub(super) fn focus_cloud_library_search(&mut self) {
        self.acct.cloud_library.focus_search = true;
    }

    fn read_cloud_library(&mut self, thread_id: &str) {
        let live = self
            .acct.thread_data.threads
            .get(self.acct.thread_data.selected_thread_index)
            .filter(|t| t.id == thread_id)
            .map(|t| t.messages.clone())
            .unwrap_or_default();
        model::read(self.stamp(), thread_id.to_owned(), live, self.cloud_reply());
    }

    fn cloud_reply(&self) -> impl FnOnce(GuiEvent) + Send + 'static {
        let tx = self.event_tx.clone();
        let ctx = self.repaint_ctx.clone();
        move |event| {
            if tx.send(event).is_err() {
                crate::logger::log_error("gui::cloud_library", "GUI event channel closed");
            }
            ctx.request_repaint();
        }
    }

    fn change_cloud_folders(&mut self, change: Option<FolderChange>) {
        if let Some(change) = change.filter(|_| crate::account_manager::is_safe_uin(&self.user_uin)) {
            model::change(self.stamp(), change, self.cloud_reply());
        }
    }

    pub(super) fn apply_cloud_library_event(&mut self, origin: &crate::account_manager::AccountStamp, event: CloudLibraryEvent) {
        if !crate::store_reads::applies(origin, &self.user_uin, self.active_account_epoch) {
            return;
        }
        match self.acct.cloud_library.data.came(event) {
            Told::Nothing => {}
            Told::Done(text) => self.show_toast(text),
            Told::Failed(why) => self.show_toast_kind(why, toast::ToastKind::Warning),
            Told::NameRefused => self.acct.cloud_library.name_focused = false,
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
        if self.acct.cloud_library.data.selected_count() > 0 {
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

    fn follow_cloud_changes(&mut self, ctx: &egui::Context, thread_id: &str) {
        if !crate::account_manager::is_safe_uin(&self.user_uin) {
            return;
        }
        let (now, version) = (ctx.input(|i| i.time), self.chat_data_version.current());
        match self.acct.cloud_library.data.follow(thread_id, version, now) {
            Follow::Rest => {}
            Follow::LookAfter(wait) => ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait)),
            Follow::Read => self.read_cloud_library(thread_id),
        }
    }

    fn kho_folder_column(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, actions: &mut Vec<KhoAction>) {
        let lib = &self.acct.cloud_library.data;
        let scopes = lib.scopes();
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
            for (scope, name, count) in &scopes {
                match scope {
                    Scope::All => row(ui, lucide::LIST, name, *count, *scope, None),
                    Scope::Unfiled => row(ui, lucide::ARCHIVE, name, *count, *scope, Some(None)),
                    Scope::Folder(_) => break,
                };
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(RichText::new("Thư mục").role(TextRole::Caption).color(pal.text_muted));
            });
            ui.add_space(4.0);
            let mut menu = None;
            for (scope, name, count) in &scopes {
                let Scope::Folder(id) = *scope else { continue };
                let Some(folder) = lib.folder(id) else { continue };
                let resp = ui.push_id(id, |ui| row(ui, lucide::FOLDER, name, *count, *scope, Some(Some(id)))).inner;
                if resp.secondary_clicked() {
                    let at = resp.interact_pointer_pos().unwrap_or_else(|| resp.rect.left_bottom());
                    menu = Some(KhoAction::Menu(at, MenuKind::Folder(folder.clone())));
                }
            }
            let add = NavItem { mark: NavMark::Icon(lucide::PLUS), text: "Thư mục mới", count: None, alert: false };
            let add = controls::nav_item(ui, pal, &add, false);
            actions.extend(menu);
            if add.clicked() {
                actions.push(KhoAction::NameDialog(NameTarget::New(Vec::new())));
            }
        });
    }

    fn kho_toolbar(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, narrow: bool, actions: &mut Vec<KhoAction>) {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
        if narrow {
            self.kho_folder_menu(ui, pal, actions);
        }
        let CloudLibraryState { data: lib, focus_search, .. } = &mut self.acct.cloud_library;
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
            if std::mem::take(focus_search) {
                search.request_focus();
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (kind, label) in KINDS {
                if controls::filter_chip(ui, pal, lib.query.kind == kind, label, None).clicked() {
                    lib.query.kind = kind;
                }
            }
        });
    }

    /// "Đã chọn N" at the bottom, so ticking an item never moves the rows under the pointer.
    fn kho_selection_bar(&self, ui: &mut egui::Ui, pal: &ThemePalette, rect: Rect, actions: &mut Vec<KhoAction>) {
        let lib = &self.acct.cloud_library.data;
        ui.painter().rect_filled(rect, CornerRadius::same(8), pal.bg_selected);
        let line = rect.shrink2(Vec2::new(12.0, 6.0));
        let count = format!("Đã chọn {}", lib.selected_count());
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
        let lib = &self.acct.cloud_library.data;
        let rows = lib.scopes();
        let (name, count) = rows.iter().find(|r| r.0 == lib.query.scope).map_or(("Tất cả", lib.items.len()), |r| (r.1.as_str(), r.2));
        let label = format!("{} {} ({count})", lucide::FOLDER, truncate_chars(name, 28));
        let current = lib.current_folder().cloned();
        ui.push_id("kho_folder_choice", |ui| {
            controls::chip_menu(ui, pal, &label, 0, |ui| {
                let mut picked = None;
                egui::ScrollArea::vertical().max_height(MENU_FOLDERS).show(ui, |ui| {
                    for (scope, name, count) in &rows {
                        let icon = (*scope == lib.query.scope).then_some(lucide::CHECK);
                        if controls::menu_item(ui, pal, icon, &format!("{name} ({count})"), None, true, false).clicked() {
                            picked = Some(KhoAction::Scope(*scope));
                        }
                    }
                });
                ui.separator();
                if controls::menu_item(ui, pal, Some(lucide::PLUS), "Thư mục mới", None, true, false).clicked() {
                    picked = Some(KhoAction::NameDialog(NameTarget::New(Vec::new())));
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
        self.acct.cloud_library.data.refresh_shown(chrono::Local::now().date_naive());
        let lib = &self.acct.cloud_library.data;
        let Some(view) = lib.shown() else {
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
        let is_grid = lib.is_grid();
        let textures = &self.sticker_textures;
        let failed = &self.failed_stickers;
        let (videos, uin) = (&self.acct.dialogs.videos, self.user_uin.as_str());
        let loading = &mut self.loading_stickers;
        // A new filter starts at the top.
        let scroll_id = ("kho_list", format!("{:?}", lib.query));
        egui::ScrollArea::vertical().id_salt(scroll_id).auto_shrink([false, false]).show_viewport(ui, |ui, viewport| {
            if view.items.is_empty() {
                let (title, hint) = lib.empty_text();
                controls::empty_state(ui, pal, lucide::FOLDER_OPEN, title, hint);
                ui.add_space(12.0);
                kho_footer(ui, pal, older, actions);
                return;
            }
            let width = ui.available_width();
            let origin = ui.max_rect().min;
            let (cols, cell_width) = grid(width);
            let list_height = if is_grid { view.items.len().div_ceil(cols) as f32 * (CELL_HEIGHT + CELL_GAP) } else { view.height };
            ui.set_height(list_height + FOOTER_HEIGHT);
            let mut cx = RowContext { lib, pal, textures, loading, failed, narrow, videos, uin, actions };
            if is_grid {
                let first = (viewport.top() / (CELL_HEIGHT + CELL_GAP)).floor().max(0.0) as usize * cols;
                for (slot, &index) in view.items.iter().enumerate().skip(first) {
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
        let lib = &self.acct.cloud_library.data;
        let mut picked = None;
        let mut pick_folder_for = None;
        egui::Popup::new(popup_id, ui.ctx().clone(), menu.at, ui.layer_id())
            .open_memory(None)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .layout(Layout::top_down_justified(Align::LEFT))
            .width(MENU_WIDTH)
            .show(|ui| {
                ui.set_min_width(MENU_WIDTH);
                ui.spacing_mut().item_spacing.y = 2.0;
                match &menu.kind {
                    MenuKind::Folder(folder) => picked = folder_menu_items(ui, pal, folder),
                    MenuKind::Pick(items) => picked = pick_menu(lib, ui, pal, items),
                    MenuKind::Item(item) => {
                        let Some(item) = lib.find(item) else {
                            return;
                        };
                        let entry = |ui: &mut egui::Ui, icon, text| controls::menu_item(ui, pal, Some(icon), text, None, true, false).clicked();
                        if item.open != OpenTarget::Message && entry(ui, lucide::EXTERNAL_LINK, "Mở") {
                            picked = Some(KhoAction::Open(item.item.clone()));
                        }
                        if entry(ui, lucide::MESSAGE_SQUARE, "Xem trong tin nhắn") {
                            picked = Some(KhoAction::ShowInChat(item.item.clone()));
                        }
                        ui.separator();
                        if entry(ui, lucide::FOLDER, "Chuyển vào thư mục…") {
                            pick_folder_for = Some(vec![item.item.clone()]);
                        }
                        if lib.folder_of(&item.item).is_some() && entry(ui, lucide::X, "Bỏ khỏi thư mục") {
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
        self.acct.cloud_library.data.close_dialogs();
    }

    pub(super) fn cloud_folder_dialog_open(&self) -> bool {
        self.acct.cloud_library.data.is_asking()
    }

    fn kho_dialogs(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        if let Some((title, body)) = self.acct.cloud_library.data.delete_question() {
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
                let change = self.acct.cloud_library.data.delete_confirmed().filter(|_| confirmed);
                self.change_cloud_folders(change);
            }
        }
        let CloudLibraryState { data, name_focused, .. } = &mut self.acct.cloud_library;
        let Some(dialog) = data.name_dialog.as_mut() else {
            return;
        };
        let (title, button) = dialog.texts();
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
            if !std::mem::replace(name_focused, true) {
                edit.request_focus();
            }
            if edit.changed() {
                dialog.error.clear();
            }
            if !dialog.error.is_empty() {
                ui.label(RichText::new(&dialog.error).role(TextRole::Label).color(pal.danger_text));
            }
            let ready = dialog.is_ready();
            save = ready && edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                save |= controls::primary_button(ui, pal, button, ready).clicked();
                cancel = controls::secondary_button(ui, pal, "Hủy", true).clicked();
            });
        });
        if cancel || shown.backdrop_response.clicked() {
            data.name_dialog = None;
        } else if save {
            let change = data.save_name();
            self.change_cloud_folders(change);
        }
    }

    fn run_kho_action(&mut self, ctx: &egui::Context, thread_id: &str, action: KhoAction) {
        let lib = &mut self.acct.cloud_library.data;
        match action {
            KhoAction::Open(item) => {
                if let Some(item) = lib.find(&item).cloned() {
                    self.open_kho_item(thread_id, item);
                }
            }
            KhoAction::ShowInChat(item) => {
                if let Some(id) = lib.find(&item).map(|i| i.message_id.clone()) {
                    self.show_kho_item_in_chat(thread_id, id);
                }
            }
            KhoAction::Toggle(item) => lib.toggle(&item),
            KhoAction::Menu(at, kind) => {
                self.acct.cloud_library.menu = Some(OpenMenu { at, kind });
                egui::Popup::open_id(ctx, Id::unique("kho_menu"));
                ctx.request_repaint();
            }
            KhoAction::Move(items, folder) => {
                let change = lib.move_items(items, folder);
                self.change_cloud_folders(Some(change));
            }
            KhoAction::NameDialog(target) => {
                lib.ask_name(target);
                self.acct.cloud_library.name_focused = false;
            }
            KhoAction::DeleteFolder(id) => {
                let change = lib.delete_folder(id);
                self.change_cloud_folders(change);
            }
            KhoAction::Scope(scope) => lib.query.scope = scope,
            KhoAction::ClearSelection => lib.deselect(),
            KhoAction::Reload => lib.retry(),
            KhoAction::LoadOlder => {
                self.load_older_page(thread_id, false);
                if !self.reads_stored_history() && self.acct.thread_data.hydrating_threads.contains(thread_id) {
                    self.show_toast(model::LOADING_OLDER);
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
                    placing: Placing::default(),
                    gallery: Vec::new(),
                    gallery_index: 0,
                });
            }
            OpenTarget::Video { url } => {
                self.click_video(&url);
            }
            OpenTarget::File { url, name } => self.download_chat_file(url, name),
        }
    }
}

fn pick_menu(lib: &CloudLibrary, ui: &mut egui::Ui, pal: &ThemePalette, items: &[ItemRef]) -> Option<KhoAction> {
    let mut picked = None;
    let shared = lib.shared_folder(items);
    egui::ScrollArea::vertical().max_height(MENU_FOLDERS).show(ui, |ui| {
        for folder in &lib.folders.folders {
            let icon = if shared == Some(folder.id) { lucide::CHECK } else { lucide::FOLDER };
            if ui.push_id(folder.id, |ui| controls::menu_item(ui, pal, Some(icon), &folder.name, None, true, false)).inner.clicked() {
                picked = Some(KhoAction::Move(items.to_vec(), Some(folder.id)));
            }
        }
    });
    if !lib.folders.folders.is_empty() {
        ui.separator();
    }
    if controls::menu_item(ui, pal, Some(lucide::ARCHIVE), "Chưa xếp", None, true, false).clicked() {
        picked = Some(KhoAction::Move(items.to_vec(), None));
    }
    if controls::menu_item(ui, pal, Some(lucide::PLUS), "Thư mục mới", None, true, false).clicked() {
        picked = Some(KhoAction::NameDialog(NameTarget::New(items.to_vec())));
    }
    picked
}

fn folder_menu_items(ui: &mut egui::Ui, pal: &ThemePalette, folder: &Folder) -> Option<KhoAction> {
    let mut picked = None;
    if controls::menu_item(ui, pal, Some(lucide::PENCIL), "Đổi tên", None, true, false).clicked() {
        picked = Some(KhoAction::NameDialog(NameTarget::Rename(folder.id)));
    }
    if controls::menu_item(ui, pal, Some(lucide::TRASH_2), "Xóa thư mục (giữ lại các mục)", None, true, true).clicked() {
        picked = Some(KhoAction::DeleteFolder(folder.id));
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
    lib: &'a CloudLibrary,
    pal: &'a ThemePalette,
    textures: &'a HashMap<String, TextureHandle>,
    loading: &'a mut HashSet<String>,
    failed: &'a HashMap<String, (u8, std::time::Instant)>,
    narrow: bool,
    videos: &'a Videos,
    uin: &'a str,
    actions: &'a mut Vec<KhoAction>,
}

impl RowContext<'_> {
    /// Row or cell behaviour: open, select, drag, right click. Returns the hover state.
    fn body(&mut self, ui: &egui::Ui, rect: Rect, index: usize) -> bool {
        let item = &self.lib.items[index];
        let selected = self.lib.is_selected(&item.item);
        let resp = ui.interact(rect, ui.scope_id().with(("kho_item", &item.item)), Sense::click_and_drag());
        let name = format!("{}, {}, {}", item.title, item.source, item.time);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &name));
        if resp.clicked() {
            self.actions.push(if self.lib.selected_count() == 0 {
                KhoAction::Open(item.item.clone())
            } else {
                KhoAction::Toggle(item.item.clone())
            });
        }
        if resp.secondary_clicked() {
            let at = resp.interact_pointer_pos().unwrap_or_else(|| rect.center());
            self.actions.push(KhoAction::Menu(at, MenuKind::Item(item.item.clone())));
        }
        if resp.drag_started() {
            resp.dnd_set_drag_payload(DraggedItems(self.lib.dragged(&item.item)));
        }
        let hovered = resp.contains_pointer();
        resp.on_hover_cursor(CursorIcon::PointingHand);
        hovered
    }

    fn check(&mut self, ui: &egui::Ui, center: Pos2, index: usize) {
        let item = &self.lib.items[index];
        let on = self.lib.is_selected(&item.item);
        let hit = Rect::from_center_size(center, Vec2::splat(30.0));
        let resp = ui.interact(hit, ui.scope_id().with(("kho_check", &item.item)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, format!("Chọn {}", item.title)));
        paint_check(ui, self.pal, Rect::from_center_size(center, Vec2::splat(CHECK)), on, resp.hovered());
        if resp.clicked() {
            self.actions.push(KhoAction::Toggle(item.item.clone()));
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
            self.actions.push(KhoAction::Menu(rect.left_bottom(), MenuKind::Item(item.item.clone())));
        }
        resp.on_hover_cursor(CursorIcon::PointingHand);
    }

    /// How far a video is, or a film.
    fn video_mark(&self, ui: &egui::Ui, at: Pos2, item: &CloudItem) {
        let state = match &item.open {
            OpenTarget::Video { url } => {
                let is_here = || playback::is_fetched(&playback::video_file(self.uin, url));
                self.videos.state(url, is_here)
            }
            _ => VideoState::Idle,
        };
        match state {
            VideoState::Idle => draw_lucide_icon(ui.painter(), at, lucide::FILM, 14.0, Color32::WHITE),
            VideoState::Here => draw_icon_play(ui.painter(), at + Vec2::new(1.0, 0.0), 13.0, Color32::WHITE),
            VideoState::Failed => draw_lucide_icon(ui.painter(), at, lucide::REFRESH, 14.0, Color32::WHITE),
            VideoState::Coming(percent) => messages::paint_video_ring(ui, at, 13.0, percent),
        }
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
                    self.video_mark(ui, rect.center(), item);
                }
                return;
            }
        }
        let mark = tile_mark(item.tile);
        let color = mark.color.map_or(self.pal.primary, rgb);
        ui.painter().rect_filled(rect, rounding, color);
        if item.tile == Tile::Video {
            self.video_mark(ui, rect.center(), item);
        } else if mark.is_icon {
            draw_lucide_icon(ui.painter(), rect.center(), mark.text, 18.0, Color32::WHITE);
        } else {
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, mark.text, role_font_weighted(TextRole::Label, Weight::SemiBold), Color32::WHITE);
        }
    }

    fn row(&mut self, ui: &egui::Ui, rect: Rect, index: usize) {
        let pal = self.pal;
        let item = &self.lib.items[index];
        let selected = self.lib.is_selected(&item.item);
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
            let name = self.lib.folder_of(&item.item).map(|f| f.name.as_str());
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
        if self.lib.is_selected(&item.item) {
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
