//! Panel with the details of the open conversation, beside the chat or over it, and the choice of
//! how long its messages stay.

use std::collections::HashSet;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    deferred, div, img, uniform_list, AnyElement, App, AppContext, ClipboardItem, Context, Div, ElementId, Entity,
    Hsla, InteractiveElement, IntoElement, ObjectFit, ParentElement, ScrollHandle, SharedString, Stateful,
    StatefulInteractiveElement, Styled, StyledImage, Subscription, UniformListScrollHandle, Window,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::ActiveTheme;

use super::chat::send;
use super::composer::hand_over;
use super::incoming::Changed;
use super::message_media::play_triangle;
use super::message_ops::MessageAsk;
use super::rich_text::opens;
use super::workspace::{Columns, Slide, Workspace, WorkspaceEvent};
use crate::account_manager::account_epoch;
use crate::app_core::model::inbox::{is_hidden_locked, is_pinned, locked_threads};
use crate::app_core::model::own_names;
use crate::app_core::model::thread_info::{
    self as info, FileBadge, GroupName, Section, Shared, SharedFile, SharedLink, ThreadInfo,
};
use crate::app_core::worker::WorkerCmd;
use crate::chat::{
    canonical_group_id, is_cloud_thread, is_oa_or_system_thread, SidebarMember, Thread, VANISH_DURATIONS,
};
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::button::TextButton;
use crate::gpui_ui::components::context_menu::{context_menu, MenuRow};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::paint::{pencil_icon, spinner, SPINNER};
use crate::gpui_ui::components::popup::{Close, MENU_PRIORITY};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::segmented::Segmented;
use crate::gpui_ui::components::toggle::Toggle;
use crate::gpui_ui::files::FileAsk;
use crate::gpui_ui::pictures::{self, Shown};
use crate::gpui_ui::scrolling;
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{
    drawer_shadow, palette, pt, shade, sheet_color, soft_stroke, soft_tint, solid, through, transparent, view_size,
    white, Palette,
};
use crate::login::unix_now;
use crate::text_norm::{nfc, truncate_chars};
use crate::ui_core::chat_header::Peer;
use crate::ui_core::lucide;
use crate::ui_core::navigation::Page;
use crate::ui_core::photo_viewer::GalleryPhoto;
use crate::ui_core::type_scale::{self, TextRole};
use crate::ui_core::workspace_layout::{drawer_docks, info_drawer_width, SHEET_RADIUS};
use crate::unread::is_thread_muted;

const SLIDE_SECS: f32 = 0.16;
/// Room at the left and right of a section.
const SIDE: f32 = 16.0;
/// Room above and below what is in a section.
const SECTION_PAD: f32 = 14.0;
/// Between the title of a section and what it holds.
const BELOW_HEAD: f32 = 8.0;
/// Height of a row that takes a click.
const ROW: f32 = 26.0;
/// Height of a row with an icon, and the width of that icon.
const TALL_ROW: f32 = 36.0;
const LEAD: f32 = 32.0;
const LEAD_GAP: f32 = 12.0;
const MEMBER_ROW: f32 = 44.0;
/// Height of the bar at the top. With the edge of the panel it ends in one line with the header of
/// the chat.
const HEAD_HEIGHT: f32 = 61.0;
const MENU_WIDTH: f32 = 180.0;

/// State of the panel that only this frontend has.
pub(super) struct InfoPanel {
    pub model: ThreadInfo,
    slide: Slide,
    scroll: ScrollHandle,
    member_scroll: UniformListScrollHandle,
    member_search: Entity<InputState>,
    new_name: Entity<InputState>,
    /// The choice of how long messages stay is open.
    pub picks_vanish: bool,
    /// The workspace of the group comes into view when it is drawn next.
    reveals_workspace: bool,
    /// What the messages hold: conversation, version of its messages, and the lists.
    shared: (String, u64, Rc<Shared>),
    _subscriptions: [Subscription; 2],
}

impl InfoPanel {
    pub fn new(open: bool, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let member_search = cx.new(|cx| InputState::new(window, cx).placeholder("Tìm thành viên…"));
        let new_name = cx.new(|cx| InputState::new(window, cx));
        let searched = cx.observe(&member_search, |view, field, cx| {
            let query = field.read(cx).value();
            if view.info.model.member_query != query.as_ref() {
                view.info.model.member_query = query.to_string();
                cx.notify();
            }
        });
        let entered = cx.subscribe(&new_name, |view, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                view.rename_open(cx);
            }
        });
        Self {
            model: ThreadInfo::new(open),
            slide: Slide::default(),
            scroll: ScrollHandle::new(),
            member_scroll: UniformListScrollHandle::new(),
            member_search,
            new_name,
            picks_vanish: false,
            reveals_workspace: false,
            shared: Default::default(),
            _subscriptions: [searched, entered],
        }
    }
}

/// The panel in the frame being drawn.
#[derive(Clone, Copy)]
pub(super) struct Placed {
    width: f32,
    overlay: bool,
    /// How far it is open, from 0 to 1.
    slide: f32,
}

impl Placed {
    /// Width it takes from the chat.
    pub fn taken(self) -> f32 {
        if self.overlay {
            0.0
        } else {
            self.width
        }
    }
}

fn plain(role: TextRole, ink: Hsla, text: impl Into<SharedString>) -> Div {
    div().role_text(role).text_color(ink).whitespace_nowrap().child(written(text))
}

/// The first `most` characters of `text`.
fn short(text: &str, most: usize) -> String {
    truncate_chars(text, most).into_owned()
}

/// Bar between two sections.
fn gap(pal: &Palette) -> Div {
    div().flex_none().w_full().h(pt(6.0)).bg(pal.bg_app)
}

fn section() -> Div {
    div().flex().flex_col().flex_none().w_full().px(pt(SIDE)).py(pt(SECTION_PAD))
}

/// Round button with two lines under it.
struct Round {
    id: &'static str,
    glyph: &'static str,
    lines: [&'static str; 2],
    on: bool,
    width: f32,
    act: ClickHandler,
}

/// Small button at the end of the row of a member.
fn member_tool(
    (id, member): (&str, &str),
    hint: &'static str,
    (glyph, size): (&'static str, f32),
    act: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let pal = palette(cx);
    let button = Press::new(SharedString::from(format!("{id}-{member}")), hint).tooltip(Some(hint.into()));
    let button = button.on_click(Some(act)).render(window, cx).size(pt(size + 8.0)).justify_center();
    let button = button.text_color(pal.text_secondary).hover(|style| style.text_color(pal.text_primary));
    button.child(icon(glyph, size))
}

const MEMBERS_AGAIN: &str = "Tải lại danh sách thành viên";

/// Bar at the top of the panel.
fn head_bar(pal: &Palette) -> Div {
    let height = if pal.is_deep { HEAD_HEIGHT - 1.0 } else { HEAD_HEIGHT };
    let head = div().flex().flex_none().items_center().w_full().h(pt(height)).px(pt(14.0));
    head.border_b(pt(1.0)).border_color(pal.border)
}

/// Small button in a bar or beside the title of a section.
fn head_tool(
    id: &'static str,
    name: &'static str,
    (glyph, size): (&'static str, f32),
    act: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let pal = palette(cx);
    let button = Press::new(id, name).radius(6.0).tooltip(Some(name.into())).on_click(Some(act));
    let button = button.render(window, cx).size(pt(24.0)).justify_center().text_color(pal.text_secondary);
    button.hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary)).child(icon(glyph, size))
}

/// Icon at the start of a row, as wide as the squares of the other rows.
fn lead(glyph: &'static str) -> Div {
    div().flex().flex_none().justify_center().w(pt(LEAD)).child(icon(glyph, 15.0))
}

impl Workspace {
    /// Whether the panel with the details is open.
    pub fn shows_info(&self) -> bool {
        self.info.model.open
    }

    pub fn thread_info(&self) -> &ThreadInfo {
        &self.info.model
    }

    /// The field with the new name of the conversation.
    pub fn new_name_field(&self) -> &Entity<InputState> {
        &self.info.new_name
    }

    /// Whether it lies over the chat on screen, which keeps the page.
    pub fn info_covers_chat(&self, cx: &App) -> bool {
        let chat = matches!(self.page(), Page::Messages | Page::Cloud);
        chat && self.info.model.covers_chat() && self.shows_thread(cx)
    }

    /// Open or close the details of the conversation. The place beside the chat is kept for the next start.
    pub fn show_info(&mut self, open: bool, cx: &mut Context<Self>) {
        if let Some(keep) = self.info.model.show(open) {
            self.settings.update(cx, |settings, _| {
                settings.info_drawer_open = keep;
                settings.save();
            });
        }
        cx.notify();
    }

    /// Escape closes the panel while it lies over the chat.
    pub fn escape_info(&mut self, cx: &mut Context<Self>) -> bool {
        let covers = self.info_covers_chat(cx);
        if covers && self.member_page().is_some() {
            self.info.model.show_members(None);
            cx.notify();
        } else if covers {
            self.show_info(false, cx);
        }
        covers
    }

    /// Where the panel goes in a window with these `columns`.
    pub(super) fn place_info(
        &mut self,
        columns: Columns,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Placed> {
        let screen = view_size(window).0;
        let overlay = !drawer_docks(screen, screen - columns.nav_width - columns.list_width - columns.gap);
        let settings = self.settings.read(cx);
        self.info.model.place(overlay, settings.info_drawer_open);
        let lasts = if settings.animations_enabled { SLIDE_SECS / settings.normalized_animation_speed() } else { 0.0 };
        let (open, now) = (self.info.model.open, cx.background_executor().now());
        let slide = self.info.slide.progress(open && overlay, lasts, now);
        if slide != if open && overlay { 1.0 } else { 0.0 } {
            window.request_animation_frame();
        }
        let shown = open || overlay && slide > 0.01;
        (shown && self.shows_thread(cx)).then(|| Placed { width: info_drawer_width(screen), overlay, slide })
    }

    /// What the open conversation holds for the panel.
    fn shared(&mut self) -> Rc<Shared> {
        let Some(thread) = self.data.selected() else { return Rc::default() };
        let version = self.chat_search.version();
        let (id, read, shared) = &self.info.shared;
        let stale = self.chat.is_stale();
        if *id == thread.id && *read == version && !stale {
            return shared.clone();
        }
        let shared = Rc::new(Shared::of(&thread.messages));
        self.info.shared = (if stale { String::new() } else { thread.id.clone() }, version, shared.clone());
        shared
    }

    /// The panel, and under one that lies over the chat the veil that closes it. In a sheet the list
    /// ends above the round corner, which would not cut it off.
    pub(super) fn render_info(
        &mut self,
        placed: Placed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(thread) = self.data.selected() else { return Vec::new() };
        let (id, pal) = (thread.id.clone(), palette(cx));
        let (head, body) = if self.member_page().is_some() {
            (self.member_page_head(&id, window, cx), self.member_page_body(window, cx))
        } else {
            let shared = self.shared();
            let head = self.info_head(window, cx);
            let content = self.info_content(&id, &shared, placed.width, window, cx);
            let scroll = &self.info.scroll;
            let body = div()
                .id("info-body")
                .flex()
                .flex_col()
                .size_full()
                .pr(pt(scrolling::BAR_ROOM))
                .overflow_y_scroll()
                .track_scroll(scroll)
                .children(content);
            let bar = scrolling::bar(scroll, window, cx);
            (head, div().relative().flex_1().min_h_0().w_full().child(body).child(bar))
        };
        let in_sheet = pal.is_deep && !placed.overlay;
        let fill = match (pal.is_deep, in_sheet) {
            (true, true) => pal.bg_sidebar.opacity(0.4),
            (true, false) => sheet_color(&pal).blend(pal.bg_sidebar.opacity(0.4)),
            (false, _) => pal.bg_sidebar,
        };
        let panel = div().flex().flex_col().flex_none().h_full().w(pt(placed.width)).bg(fill).border(pt(1.0));
        let panel = panel.border_color(if in_sheet { transparent() } else { pal.border }).child(head).child(body);
        if in_sheet {
            let line = div().absolute().left(pt(-1.0)).top_0().bottom_0().w(pt(1.0)).bg(pal.border);
            let panel = panel.relative().rounded_r(pt(SHEET_RADIUS)).pb(pt(SHEET_RADIUS)).child(line);
            return vec![panel.into_any_element()];
        }
        if !placed.overlay {
            return vec![panel.into_any_element()];
        }
        let away = (placed.width + 12.0) * (1.0 - placed.slide);
        let close = cx.listener(|view, _, _, cx| view.show_info(false, cx));
        let veil = div().id("info-veil").absolute().inset_0().occlude().bg(shade((110.0 * placed.slide).round() as u8));
        let panel = panel.absolute().top_0().right(pt(-away)).shadow(drawer_shadow(window)).occlude();
        vec![veil.on_click(close).into_any_element(), panel.into_any_element()]
    }

    /// Whether the open conversation shows its messages, and is not locked away.
    fn shows_thread(&self, cx: &App) -> bool {
        self.data.selected().is_some_and(|thread| {
            !is_hidden_locked(self.settings.read(cx), &self.unlocked, &thread.id, thread.presentation.hidden)
        })
    }

    fn info_head(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let group = self.data.selected().is_some_and(|thread| thread.is_group);
        let title = if group { "Thông tin nhóm" } else { "Thông tin hội thoại" };
        let close = Self::on_click(cx, |view, _, cx| view.show_info(false, cx));
        let close = head_tool("info-close", "Đóng", (lucide::X, 13.0), close, window, cx);
        let title = plain(TextRole::Title, pal.text_primary, title).flex_1().text_center().ml(pt(24.0));
        head_bar(&pal).child(title).child(close)
    }

    /// The group whose members fill the panel.
    fn member_page(&self) -> Option<&Thread> {
        self.data.selected().filter(|thread| thread.is_group && self.info.model.shows_members(&thread.id))
    }

    fn member_page_head(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let count = self.data.selected().map_or(0, |thread| info::members(&self.data, thread).len());
        let back = Self::on_click(cx, |view, _, cx| {
            view.info.model.show_members(None);
            cx.notify();
        });
        let back = head_tool("info-members-back", "Quay lại", (lucide::CHEVRON_LEFT, 17.0), back, window, cx);
        let of = id.to_owned();
        let again = Self::on_click(cx, move |view, _, cx| view.read_members_again(&of, cx));
        let again = head_tool("info-members-again", MEMBERS_AGAIN, (lucide::REFRESH, 13.0), again, window, cx);
        let title = plain(TextRole::Title, pal.text_primary, format!("Thành viên · {count}")).flex_1().text_center();
        head_bar(&pal).child(back).child(title).child(again)
    }

    /// All members of the group, with the field that finds them.
    fn member_page_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let found = self.found_members(&self.info.model.member_query);
        let field = TextField::new(&self.info.member_search, "Tìm thành viên nhóm").search();
        let field = div().flex_none().px(pt(SIDE)).pt(pt(SECTION_PAD)).pb(pt(BELOW_HEAD)).child(field);
        let body = div().flex().flex_col().flex_1().min_h_0().w_full().child(field);
        if found.is_empty() {
            let none = plain(TextRole::Label, palette(cx).text_muted, "Không tìm thấy thành viên");
            return body.child(none.px(pt(SIDE)).pt(pt(BELOW_HEAD)));
        }
        let count = found.len();
        let rows = cx.processor(move |view, range: std::ops::Range<usize>, window, cx| {
            let shown = found.get(range).unwrap_or_default().iter();
            shown.map(|member| view.info_member(member, window, cx).px(pt(SIDE))).collect::<Vec<_>>()
        });
        let scroll = &self.info.member_scroll;
        let rows = uniform_list("info-member-page", count, rows).track_scroll(scroll).size_full();
        let bar = scrolling::bar(scroll, window, cx);
        body.child(div().relative().flex_1().min_h_0().w_full().child(rows).child(bar))
    }

    /// Members of the open group under the names the user knows them by, the leaders first.
    /// `query` fits those names and the ones from Zalo.
    fn found_members(&self, query: &str) -> Vec<SidebarMember> {
        let members = self.data.selected().map(|thread| info::members(&self.data, thread)).unwrap_or_default();
        let saved = |member: &SidebarMember| {
            let name = self.chat.members.saved(&member.id).unwrap_or(&member.name).to_owned();
            SidebarMember { name, ..member.clone() }
        };
        let mut known: Vec<SidebarMember> = members.iter().map(saved).collect();
        if !query.trim().is_empty() {
            let found: HashSet<String> =
                [members, &known].iter().flat_map(|all| info::matching(all, query)).map(|m| m.id.clone()).collect();
            known.retain(|member| found.contains(&member.id));
        }
        info::leaders_first(&mut known);
        known
    }

    /// Fill the panel with all members of the group `id`.
    fn show_all_members(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.info.model.show_members(Some(id));
        self.info.member_search.update(cx, |field, cx| field.set_value("", window, cx));
        self.info.member_scroll = UniformListScrollHandle::new();
        cx.notify();
    }

    /// Everything below the title.
    fn info_content(
        &mut self,
        id: &str,
        shared: &Shared,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let pal = palette(cx);
        let group = self.data.selected().is_some_and(|thread| thread.is_group);
        let inner = width - 2.0 * SIDE - scrolling::BAR_ROOM;
        let mut parts = vec![self.info_identity(width, window, cx).into_any_element(), gap(&pal).into_any_element()];
        if group {
            parts.push(self.info_members(id, window, cx).into_any_element());
            parts.push(gap(&pal).into_any_element());
        }
        parts.push(self.info_board(id, group, shared, window, cx).into_any_element());
        parts.push(gap(&pal).into_any_element());
        if group && self.info.model.shows_workspace(id) {
            if std::mem::take(&mut self.info.reveals_workspace) {
                // From the board on, so that the row that opened it stays in view.
                self.info.scroll.scroll_to_top_of_item(parts.len() - 2);
            }
            let work = self.group_workspace_section(id, inner + 10.0, window, cx);
            let work = div().flex_none().w_full().pl(pt(SIDE)).py(pt(14.0)).child(work);
            parts.push(work.into_any_element());
            parts.push(gap(&pal).into_any_element());
        }
        let lists = [
            Some(self.info_photos(id, shared, width, window, cx)),
            Some(self.info_files(id, shared, window, cx)),
            Some(self.info_links(id, shared, window, cx)),
            self.info_drive(id, window, cx),
            Some(self.info_security(id, window, cx)),
        ];
        for list in lists.into_iter().flatten() {
            parts.push(list.into_any_element());
            parts.push(gap(&pal).into_any_element());
        }
        let scripts = section().child(self.info_section_head(id, Section::Scripts, group, None, window, cx));
        let open = self.info.model.is_open(id, Section::Scripts);
        let scripts = scripts
            .when(open, |el| el.child(div().mt(pt(BELOW_HEAD)).child(self.scripts_section(id, inner, window, cx))));
        parts.push(scripts.into_any_element());
        parts.push(gap(&pal).into_any_element());
        parts.push(self.info_ways_out(id, group, window, cx).into_any_element());
        parts.push(self.info_foot(id, window, cx).into_any_element());
        parts
    }

    fn info_identity(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(thread) = self.data.selected() else { return div() };
        let pal = palette(cx);
        let (id, group) = (thread.id.clone(), thread.is_group);
        let friendship = self.data.friend_status_map.get(&id).copied();
        let peer = Peer::of(thread, &self.account.uin, friendship);
        let (about, tone) = info::about(peer, self.data.user_online_map.get(&id));
        let (muted, pinned) = {
            let settings = self.settings.read(cx);
            (is_thread_muted(&settings.muted_threads, thread, unix_now()), is_pinned(thread, &settings.pinned_threads))
        };
        let (shown, second) = self.shown_names(thread, cx);
        let face = photo(&nfc(&shown), group, thread.avatar.as_deref(), 64.0, cx);
        let name = short(&shown, 26);
        let content = width - 14.0 - 28.0;

        let hint = if group { "Đổi tên nhóm" } else { "Đổi tên gợi nhớ" };
        let pencil = Press::new("info-rename", hint)
            .radius(12.0)
            .tooltip(Some(hint.into()))
            .on_click(Some(Self::on_click(cx, Self::toggle_renaming)))
            .render(window, cx)
            .size(pt(24.0))
            .justify_center()
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .text_color(pal.text_secondary)
            .hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
            .child(pencil_icon(12.0));
        let title = plain(TextRole::Title, pal.text_primary, name).min_w_0().truncate();
        let title = div().flex().items_center().justify_center().w_full().px(pt(14.0)).gap(pt(6.0)).child(title);
        let renaming = self.info.model.renaming.as_ref().filter(|renaming| renaming.thread_id == id);
        let renaming = renaming.map(|renaming| (renaming.for_all, renaming.sending)).map(|(for_all, sending)| {
            let view = cx.weak_entity();
            let sides = group.then(|| {
                let sides = [(true, info::FOR_ALL), (false, info::FOR_ME)];
                let sides = Segmented::new("info-rename-for", for_all, sides, move |for_all, window, cx| {
                    let _ = view.update(cx, |view, cx| view.rename_for(for_all, window, cx));
                });
                div().flex().justify_center().mt(pt(8.0)).child(sides)
            });
            let about = group.then(|| {
                let about = if for_all { info::SEEN_BY_ALL } else { info::SEEN_BY_ME };
                plain(TextRole::Caption, pal.text_secondary, about)
            });
            let save = if sending { "Đang lưu…" } else { "Lưu" };
            let save = FormButton::primary("info-rename-save", save, !sending).role(TextRole::Label).radius(6.0);
            let save = save.on_click(cx.listener(|view, _, _, cx| view.rename_open(cx)));
            let field = TextField::new(&self.info.new_name, if for_all { "Tên nhóm" } else { "Tên gợi nhớ" }).tight();
            let field = div().flex_none().w(pt(width - if sending { 118.0 } else { 84.0 })).child(field);
            let row =
                div().flex().items_center().mt(pt(6.0)).pl(pt(SIDE)).w_full().gap(pt(8.0)).child(field).child(save);
            let own = own_names::zalo_name(self.settings.read(cx), &self.account.uin, &id);
            let back = own.filter(|_| !for_all).map(|_| {
                let back = TextButton::new("info-name-back", None, info::NAME_FROM_ZALO);
                back.on_click(cx.listener(|view, _, _, cx| view.take_name_back(cx)))
            });
            let form = div().flex().flex_col().items_center().w_full().gap(pt(4.0)).children(sides).child(row);
            form.children(about).children(back)
        });

        let columns = (content / 4.0).floor().max(52.0);
        let round = |id, glyph, lines, on, act| Round { id, glyph, lines, on, width: columns, act };
        let of = id.clone();
        let mute = round(
            "info-mute",
            lucide::BELL,
            if muted { ["Bật", "thông báo"] } else { ["Tắt thông", "báo"] },
            muted,
            Self::on_click(cx, move |view, _, cx| view.turn_mute(&of, !muted, cx)),
        );
        let of = id.clone();
        let pin = round(
            "info-pin",
            lucide::PIN,
            if pinned { ["Bỏ ghim", "hội thoại"] } else { ["Ghim hội", "thoại"] },
            pinned,
            Self::on_click(cx, move |view, _, cx| view.toggle_pin(&of, cx)),
        );
        let of = id.clone();
        let third = if group {
            let act = Self::on_click(cx, move |view, _, cx| view.invite_to_group(&of, cx));
            Some(round("info-invite", lucide::USER_PLUS, ["Thêm", "thành viên"], false, act))
        } else {
            let act = Self::on_click(cx, move |view, _, cx| {
                view.open_profile(&of, cx);
            });
            let feed = round("info-feed", lucide::NEWSPAPER, ["Xem hồ sơ", "& Nhật ký"], false, act);
            self.shows_feed(cx).then_some(feed)
        };
        let of = id.clone();
        let last = if group {
            let act = Self::on_click(cx, move |view, _, cx| {
                view.info.reveals_workspace = view.info.model.toggle_managed(&of);
                cx.notify();
            });
            round("info-manage", lucide::SETTINGS, ["Quản lý", "nhóm"], self.info.model.is_managed(&id), act)
        } else {
            let act = Self::on_click(cx, move |view, _, cx| view.sync_again(&of, info::SYNCING_ALL, cx));
            round("info-sync", lucide::SETTINGS, ["Đồng bộ", "lịch sử"], false, act)
        };
        let rounds = [Some(mute), Some(pin), third, Some(last)].into_iter().flatten();
        let rounds: Vec<_> = rounds.map(|round| self.round_action(round, window, cx)).collect();

        const PILL: f32 = 32.0;
        let pill_width = ((content - 12.0) / 3.0).floor().max(56.0);
        let pill = |id, text, hint| {
            let pill = FormButton::raised(id, text).role(TextRole::Label).height(PILL).width(pill_width);
            pill.tooltip(hint)
        };
        let starred = self.chat_search.starred_only();
        let sync = pill("info-pill-sync", "Đồng bộ", "Đồng bộ lại lịch sử hội thoại")
            .letter(lucide::REFRESH)
            .width(pill_width.max(84.0));
        let sync = sync.on_click(cx.listener(move |view, _, _, cx| view.sync_again(&id, info::SYNCING, cx)));
        const STARRED: &str = "Lọc tin nhắn đã đánh dấu trong hội thoại";
        let marked = if starred {
            let on = FormButton::primary("info-pill-star", "Tất cả", true).role(TextRole::Label);
            on.height(PILL).width(pill_width.max(84.0)).edge(pal.primary).tooltip(STARRED)
        } else {
            pill("info-pill-star", "Đánh dấu", STARRED).letter(lucide::BOOKMARK).width(pill_width.max(84.0))
        };
        let marked = marked.on_click(cx.listener(move |view, _, _, cx| view.only_starred(!starred, cx)));
        let saved = pill("info-pill-saved", "Đã lưu", "Xem danh sách tin đã lưu").letter(lucide::STAR);
        let saved = saved.on_click(cx.listener(|view, _, _, cx| view.open_saved(cx)));
        let pills = div().flex().gap(pt(6.0)).mt(pt(12.0)).mr(pt(11.0)).child(sync).child(marked).child(saved);
        let of = self.data.selected().map(|thread| thread.id.clone()).unwrap_or_default();
        let with = (!group && self.data.selected().is_some_and(|thread| self.can_start_group(thread))).then(|| {
            let text = format!("Tạo nhóm với {}", short(&shown, 22));
            let with = FormButton::raised("info-new-group", text).role(TextRole::Label).height(PILL);
            let with = with.letter(lucide::USERS).width(2.0 * pill_width.max(84.0) + pill_width + 12.0);
            let with = with.on_click(cx.listener(move |view, _, _, cx| view.new_group(Some(&of), cx)));
            div().flex().mt(pt(6.0)).mr(pt(11.0)).child(with)
        });

        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .w_full()
            .pt(pt(20.0))
            .pb(pt(18.0))
            .child(face)
            .child(title.mt(pt(12.0)).child(pencil))
            .children(second.map(|second| plain(TextRole::Label, pal.text_secondary, short(&second, 40)).mt(pt(6.0))))
            .children(renaming)
            .child(plain(TextRole::Label, tone.ink(&pal), about).mt(pt(4.0)))
            .child(div().flex().mt(pt(14.0)).children(rounds))
            .child(pills)
            .children(with)
    }

    fn round_action(&self, round: Round, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const GROUP: &str = "info-round";
        let pal = palette(cx);
        let (fill, line, ink, words) = if round.on {
            let tint = (soft_tint(&pal, pal.primary_hover), soft_stroke(&pal, pal.primary_hover));
            (tint.0, tint.1, pal.primary_hover, pal.text_primary)
        } else {
            (pal.bg_elevated, pal.border, pal.text_primary, pal.text_secondary)
        };
        let disc = div().absolute().top(pt(2.0)).size(pt(36.0)).rounded(pt(18.0)).bg(fill);
        let disc = disc.flex().items_center().justify_center().border(pt(1.0)).border_color(line).text_color(ink);
        let disc = disc.when(!round.on, |el| el.group_hover(GROUP, |style| style.bg(pal.bg_hover)));
        let caption = |line: &'static str, top: f32| {
            let caption = plain(TextRole::Caption, words, line).absolute().top(pt(top)).h(pt(14.0));
            caption.group_hover(GROUP, |style| style.text_color(pal.text_primary))
        };
        let [first, second] = round.lines;
        let button = Press::new(round.id, format!("{first} {second}"))
            .on_click(Some(round.act))
            .render(window, cx)
            .group(GROUP)
            .w(pt(round.width))
            .h(pt(72.0))
            .justify_center()
            .child(disc.child(icon(round.glyph, 15.0)))
            .child(caption(first, 40.5))
            .child(caption(second, 53.5));
        div().flex_none().child(button)
    }

    /// Row across a section, lit up under the pointer beyond its edges.
    fn info_row(
        &self,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        act: ClickHandler,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let row = Press::new(id, name);
        self.info_press(row, act, window, cx)
    }

    fn info_press(&self, row: Press, act: ClickHandler, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        const GROUP: &str = "info-row";
        let fill = palette(cx).bg_hover;
        let glow = div().absolute().left(pt(-6.0)).right(pt(-SIDE)).top(pt(-2.0)).bottom(pt(-2.0)).rounded(pt(6.0));
        let row = row.radius(6.0).on_click(Some(act)).render(window, cx);
        row.group(GROUP).w_full().min_h(pt(ROW)).child(glow.group_hover(GROUP, |style| style.bg(fill)))
    }

    /// Title of a section, which folds it. `note` follows the title.
    fn info_section_head(
        &self,
        id: &str,
        section: Section,
        group: bool,
        note: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pal = palette(cx);
        let (open, of) = (self.info.model.is_open(id, section), id.to_owned());
        let act = Self::on_click(cx, move |view, _, cx| {
            view.info.model.fold(&of, section);
            cx.notify();
        });
        let title = section.title(group);
        let arrow =
            icon(if open { lucide::CHEVRON_DOWN } else { lucide::CHEVRON_RIGHT }, type_scale::size(TextRole::Body));
        let note = note.map(|note| plain(TextRole::Label, pal.text_secondary, format!("· {note}")));
        let row = self.info_row(("info-section", section as usize), title, act, window, cx);
        let row = row
            .child(plain(TextRole::Body, pal.text_primary, title).strong().flex_none())
            .child(div().flex_1().min_w_0().px(pt(8.0)).children(note.map(|note| note.truncate())))
            .child(arrow.text_color(pal.text_secondary));
        div().flex_1().min_w_0().child(row)
    }

    fn info_members(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let members = self.data.selected().map(|thread| info::members(&self.data, thread).to_vec()).unwrap_or_default();
        let count = Some(members.len()).filter(|count| *count > 0).map(|count| count.to_string());
        let has_page = members.len() > info::MEMBERS_SHOWN;
        let again = (!has_page).then(|| {
            let of = id.to_owned();
            let act = Self::on_click(cx, move |view, _, cx| view.read_members_again(&of, cx));
            head_tool("info-members-again", MEMBERS_AGAIN, (lucide::REFRESH, 11.5), act, window, cx)
        });
        let head = self.info_section_head(id, Section::Members, true, count, window, cx);
        let head = div().flex().items_center().gap(pt(8.0)).child(head).children(again);
        let part = section().child(head);
        if !self.info.model.is_open(id, Section::Members) {
            return part;
        }
        let part = part.child(div().h(pt(4.0)));
        if members.is_empty() && self.data.fetching_group_members.contains(id) {
            let words = plain(TextRole::Caption, pal.text_muted, "Đang tải danh sách thành viên…");
            let turning = spinner("info-members-loading", SPINNER, pal.text_primary);
            return part.child(div().flex().items_center().gap(pt(8.0)).child(turning).child(words));
        }
        if members.is_empty() {
            let of = id.to_owned();
            let load = FormButton::tinted("info-members-load", "Tải danh sách thành viên", pal.primary);
            let load = load.ink(pal.primary_hover).role(TextRole::Label).radius(6.0).height(26.5);
            let load = load.on_click(cx.listener(move |view, _, _, cx| view.read_members_again(&of, cx)));
            return part.child(div().flex().child(load));
        }
        let first = self.found_members("");
        let rows: Vec<Div> =
            first.iter().take(info::MEMBERS_SHOWN).map(|member| self.info_member(member, window, cx)).collect();
        let all = has_page.then(|| {
            let words = format!("Xem tất cả {} thành viên", members.len());
            let of = id.to_owned();
            let act = Self::on_click(cx, move |view, window, cx| view.show_all_members(&of, window, cx));
            let button = Press::new("info-members-all", words.clone()).radius(8.0).on_click(Some(act));
            let button = button.render(window, cx).justify_center().w_full().h(pt(34.0)).mt(pt(6.0)).bg(pal.bg_hover);
            let button = button.border(pt(1.0)).border_color(pal.border).hover(|style| style.border_color(pal.primary));
            button.child(plain(TextRole::Label, pal.text_primary, words))
        });
        part.children(rows).children(all)
    }

    fn info_member(&self, member: &SidebarMember, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let name = nfc(&member.name).into_owned();
        let role = info::role_name(member)
            .map(|(role, owner)| plain(TextRole::Caption, if owner { pal.warning } else { pal.primary_hover }, role));
        let words = div().flex().flex_col().flex_1().min_w_0();
        let words = words.child(plain(TextRole::Body, pal.text_primary, name.clone()).truncate()).children(role);
        let of = member.clone();
        let write = Self::on_click(cx, move |view, _, cx| view.chat_with(&of, cx));
        let write = member_tool(("info-write", &member.id), "Nhắn tin riêng", (lucide::SEND, 14.0), write, window, cx);
        let of = member.id.clone();
        let feed = self.shows_feed(cx).then(|| {
            let act = Self::on_click(cx, move |view, _, cx| {
                view.open_profile(&of, cx);
            });
            member_tool(("info-profile", &member.id), "Xem trang cá nhân", (lucide::USER, 14.0), act, window, cx)
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(pt(MEMBER_ROW))
            .w_full()
            .child(photo(&name, false, member.avatar.as_deref(), LEAD, cx))
            .child(words.mx(pt(LEAD_GAP)))
            .children(feed)
            .child(write)
    }

    fn info_board(&self, id: &str, group: bool, shared: &Shared, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let part = section().child(self.info_section_head(id, Section::Board, group, None, window, cx));
        if !self.info.model.is_open(id, Section::Board) {
            return part;
        }
        const REMINDERS: &str = "Danh sách nhắc hẹn";
        let badge = |glyph| {
            let badge = div().flex().flex_none().items_center().justify_center().size(pt(LEAD)).rounded(pt(8.0));
            let badge = badge.bg(pal.bg_elevated).border(pt(1.0)).border_color(pal.border).mr(pt(LEAD_GAP));
            badge.text_color(pal.text_secondary).child(icon(glyph, 15.0))
        };
        let act = Self::on_click(cx, |view, _, cx| {
            view.read_reminders(cx);
            cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Reminders));
        });
        let reminders = self.info_row("info-reminders", REMINDERS, act, window, cx);
        let reminders = reminders.child(badge(lucide::CLOCK));
        let reminders = reminders.child(plain(TextRole::Body, pal.text_primary, REMINDERS));
        let of = id.to_owned();
        let act = Self::on_click(cx, move |view, _, cx| {
            view.info.model.toggle_notes(&of);
            cx.notify();
        });
        let words = shared.notes_row();
        let notes = self.info_row("info-notes", words.clone(), act, window, cx);
        let notes = notes.child(badge(lucide::FILE_TEXT)).child(plain(TextRole::Body, pal.text_primary, words));
        let pinned = shared.pinned.iter().take(info::PINNED_SHOWN).enumerate().map(|(place, pinned)| {
            let of = pinned.id.clone();
            let act = Self::on_click(cx, move |view, _, cx| view.open_message(&of, None, cx));
            let sender = short(&pinned.sender, 16);
            let first = format!("{sender} · {}", pinned.time);
            let line = pinned.text.split_whitespace().collect::<Vec<_>>().join(" ");
            const HINT: &str = "Nhảy tới tin nhắn đã ghim";
            Press::new(("info-pinned", place), first.clone())
                .radius(6.0)
                .tooltip(Some(HINT.into()))
                .on_click(Some(act))
                .render(window, cx)
                .w_full()
                .px(pt(10.0))
                .py(pt(6.0))
                .bg(pal.bg_elevated)
                .border(pt(1.0))
                .border_color(pal.border)
                .hover(|style| style.border_color(pal.primary))
                .role_text(TextRole::Label)
                .text_color(pal.text_secondary)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(pt(6.0))
                                .child(icon(lucide::PIN, 11.5))
                                .child(written(first)),
                        )
                        .child(plain(TextRole::Label, pal.text_primary, line).truncate()),
                )
        });
        let pinned: Vec<_> = pinned.collect();
        let cards = (!pinned.is_empty()).then(|| div().flex().flex_col().gap(pt(6.0)).mt(pt(8.0)).children(pinned));
        let rows = [reminders, notes].map(|row| row.min_h(pt(TALL_ROW)).mt(pt(BELOW_HEAD)));
        part.children(rows).children(cards)
    }

    /// Words beside the title of a list that show all of it.
    fn info_whole(&self, id: &str, section: Section, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let pal = palette(cx);
        let words = if self.info.model.is_whole(id, section) { "Thu gọn" } else { "Xem tất cả" };
        let of = id.to_owned();
        let act = Self::on_click(cx, move |view, _, cx| {
            view.info.model.show_whole(&of, section);
            cx.notify();
        });
        let button = Press::new(("info-whole", section as usize), words).radius(6.0).on_click(Some(act));
        let button = button.render(window, cx).h(pt(ROW)).px(pt(6.0)).occlude().hover(|style| style.bg(pal.bg_hover));
        button.child(plain(TextRole::Label, pal.link_text, words))
    }

    /// A section with a list: its title with the words for all of it, and `rows` or the words for
    /// nothing in it.
    fn info_list(
        &self,
        id: &str,
        section: Section,
        (rows, has_more): (Option<AnyElement>, bool),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let head = self.info_section_head(id, section, false, None, window, cx);
        if !self.info.model.is_open(id, section) {
            return self::section().child(head);
        }
        let whole = has_more.then(|| self.info_whole(id, section, window, cx).absolute().top_0().right(pt(22.0)));
        let part = self::section().child(div().relative().w_full().child(head).children(whole));
        let none = plain(TextRole::Caption, palette(cx).text_muted, section.empty()).into_any_element();
        part.child(div().h(pt(BELOW_HEAD))).child(rows.unwrap_or(none))
    }

    /// What happens to the files of the conversation, while they can go to Drive.
    fn info_drive(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let (chosen, body) = self.files_section(cx)?;
        let open = self.info.model.is_open(id, Section::Drive);
        let note = (!open).then(|| chosen.to_owned());
        let head = self.info_section_head(id, Section::Drive, false, note, window, cx);
        Some(section().child(head).when(open, |el| el.child(body.mt(pt(BELOW_HEAD)))))
    }

    /// `cell` of the message `msg_id` with a right-click menu that leads to it.
    fn with_way_to_message(
        cell: impl IntoElement,
        (section, place): (Section, usize),
        msg_id: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (view, of) = (cx.entity().downgrade(), msg_id.to_owned());
        let rows = move |close: &Close, _: &mut Window, _: &mut App| {
            let (view, of, close) = (view.clone(), of.clone(), close.clone());
            let go = MenuItem::context("info-to-message", info::TO_MESSAGE).icon(lucide::MESSAGE_SQUARE);
            let go = go.on_click(move |_, window: &mut Window, cx: &mut App| {
                close(window, cx);
                let _ = view.update(cx, |view, cx| view.show_shared_message(&of, cx));
            });
            vec![MenuRow::from(go)]
        };
        let key = SharedString::from(format!("info-menu-{}-{place}", section as usize));
        context_menu(key, MENU_WIDTH, cell, rows).into_any_element()
    }

    /// Scroll the conversation to the message of something the panel lists. A panel that lies over
    /// the conversation makes way.
    pub fn show_shared_message(&mut self, msg_id: &str, cx: &mut Context<Self>) {
        if self.info_covers_chat(cx) {
            self.show_info(false, cx);
        }
        self.open_message(msg_id, None, cx);
    }

    fn info_photos(&self, id: &str, shared: &Shared, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const GAP: f32 = 6.0;
        const GROUP: &str = "info-photo";
        const HINT: &str = "Xem ảnh phóng to";
        let pal = palette(cx);
        let open = self.info.model.is_open(id, Section::Media);
        let limit = if open { self.info.model.limit(id, Section::Media) } else { 0 };
        let sender = self.data.selected().map(|thread| thread.name.clone()).unwrap_or_default();
        let side = ((width - 2.0 * SIDE - scrolling::BAR_ROOM - 4.0 - 3.0 * GAP) / 4.0).floor().max(44.0);
        let cells = shared.photos.iter().take(limit).enumerate().map(|(place, photo)| {
            let shown = GalleryPhoto {
                tex_key: photo.key.clone(),
                thumb_url: photo.thumb.clone(),
                full_url: photo.full.clone(),
                title: photo.title.clone(),
                sender: sender.clone(),
                time: String::new(),
            };
            let act = Self::on_click(cx, move |_, _, cx| {
                cx.emit(WorkspaceEvent::ShowPhoto(Rc::new([shown.clone()]), 0));
            });
            let cell = Press::new((GROUP, place), HINT).radius(8.0).tooltip(Some(HINT.into())).on_click(Some(act));
            let cell = cell.render(window, cx).group(GROUP).size(pt(side)).justify_center().bg(pal.bg_elevated);
            let edge = div().absolute().inset_0().rounded(pt(8.0)).border(pt(1.0)).border_color(pal.border);
            let edge = edge.group_hover(GROUP, |style| style.border_color(pal.primary_hover));
            let cell = match pictures::filling(photo.key.clone(), &photo.thumb, side, window, cx) {
                Shown::Ready(image) => cell.child(img(image).size_full().rounded(pt(8.0)).object_fit(ObjectFit::Cover)),
                _ => cell.child(icon(lucide::IMAGE, 18.0).text_color(pal.text_muted)),
            };
            Self::with_way_to_message(cell.child(edge), (Section::Media, place), &photo.msg_id, cx)
        });
        let cells: Vec<_> = cells.collect();
        let rows = (!shared.photos.is_empty())
            .then(|| div().flex().flex_wrap().gap(pt(GAP)).children(cells).into_any_element());
        self.info_list(id, Section::Media, (rows, shared.has_more(Section::Media)), window, cx)
    }

    /// Row of a file or link: a square, a line of text, and below it `about` with the time at its end.
    fn info_entry(row: Stateful<Div>, square: Div, title: &str, about: Div, time: &str, pal: &Palette) -> Div {
        let title = plain(TextRole::Body, pal.text_primary, title.to_owned()).truncate();
        let time = plain(TextRole::Caption, pal.text_muted, time.to_owned());
        let below = div().flex().items_center().justify_between().gap(pt(8.0)).child(about).child(time);
        let words = div().flex().flex_col().flex_1().min_w_0().child(title).child(below);
        div().w_full().child(row.gap(pt(LEAD_GAP)).min_h(pt(TALL_ROW)).child(square).child(words))
    }

    fn info_files(&self, id: &str, shared: &Shared, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let open = self.info.model.is_open(id, Section::Files);
        let limit = if open { self.info.model.limit(id, Section::Files) } else { 0 };
        let rows = shared.files.iter().take(limit).enumerate().map(|(place, file)| {
            let SharedFile { msg_id, name, url, badge, about, time } = file;
            let square = square(solid(badge.color())).role_text(TextRole::Label).strong().text_color(white());
            let square = match badge.mark() {
                None => square.child(play_triangle(13.5, 0.0, white())),
                Some(glyph) if *badge == FileBadge::Other => {
                    square.child(icon(glyph, type_scale::size(TextRole::Label)))
                }
                Some(letters) => square.child(letters),
            };
            let ask = FileAsk::Download { url: url.clone(), file_name: name.clone() };
            let has_url = !url.is_empty();
            let act = Self::on_click(cx, move |view, _, cx| {
                if has_url {
                    view.file_asked(ask.clone(), cx);
                }
            });
            let hint = SharedString::from(format!("Tải tập tin: {name}"));
            let row = Press::new(("info-file", place), hint.clone()).tooltip(Some(hint));
            let row = self.info_press(row, act, window, cx);
            let clock = icon(lucide::CLOCK, 10.5).text_color(pal.text_muted);
            let about = plain(TextRole::Caption, pal.text_muted, about.clone());
            let about = div().flex().items_center().gap(pt(8.0)).child(about).child(clock);
            let Some((state, upload)) = self.shared_file_state(msg_id, name, window, cx) else {
                let row = Self::info_entry(row, square, name, about, time, &pal);
                return Self::with_way_to_message(row, (Section::Files, place), msg_id, cx);
            };
            let row = Self::info_entry(row, square, name, state, "", &pal);
            let row = row
                .relative()
                .pr(pt(if upload.is_some() { 40.0 } else { 0.0 }))
                .children(upload.map(|upload| upload.absolute().right_0().top(pt(2.0))));
            Self::with_way_to_message(row, (Section::Files, place), msg_id, cx)
        });
        let rows: Vec<_> = rows.collect();
        let rows =
            (!shared.files.is_empty()).then(|| div().flex().flex_col().gap(pt(8.0)).children(rows).into_any_element());
        self.info_list(id, Section::Files, (rows, shared.has_more(Section::Files)), window, cx)
    }

    fn info_links(&self, id: &str, shared: &Shared, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let open = self.info.model.is_open(id, Section::Links);
        let limit = if open { self.info.model.limit(id, Section::Links) } else { 0 };
        let rows = shared.links.iter().take(limit).enumerate().map(|(place, link)| {
            let SharedLink { msg_id, title, url, domain, time } = link;
            let square = square(pal.bg_elevated).border(pt(1.0)).border_color(pal.border);
            let square = square.text_color(pal.text_secondary).child(icon(lucide::LINK, 15.0));
            let hint = SharedString::from(url.clone());
            let row = Press::new(("info-link", place), hint.clone()).tooltip(Some(hint));
            let row = self.info_press(row, opens(url), window, cx);
            let about = plain(TextRole::Caption, pal.link_text, short(domain, 26));
            let row = Self::info_entry(row, square, title, about, time, &pal);
            Self::with_way_to_message(row, (Section::Links, place), msg_id, cx)
        });
        let rows: Vec<_> = rows.collect();
        let rows =
            (!shared.links.is_empty()).then(|| div().flex().flex_col().gap(pt(8.0)).children(rows).into_any_element());
        self.info_list(id, Section::Links, (rows, shared.has_more(Section::Links)), window, cx)
    }

    fn info_security(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const VANISH: &str = "Tin nhắn tự xóa";
        const HIDE: &str = "Ẩn trò chuyện";
        let pal = palette(cx);
        let part = section().child(self.info_section_head(id, Section::Security, false, None, window, cx));
        if !self.info.model.is_open(id, Section::Security) {
            return part;
        }
        let state = info::vanish_line(self.data.selected().and_then(|thread| thread.vanish.as_ref()));
        let act = Self::on_click(cx, |view, _, cx| view.toggle_vanish(cx));
        let words = div().flex().flex_col().child(plain(TextRole::Body, pal.text_primary, VANISH)).child(plain(
            TextRole::Caption,
            pal.text_muted,
            state,
        ));
        let vanish = self.info_row("info-vanish", VANISH, act, window, cx).gap(pt(LEAD_GAP)).min_h(pt(TALL_ROW));
        let vanish = vanish.child(lead(lucide::TIMER).text_color(pal.text_secondary)).child(words);
        let hidden = self.settings.read(cx).hidden_threads.contains(id);
        let (view, of) = (cx.entity(), id.to_owned());
        let switch = Toggle::switch("info-hide", HIDE, hidden, move |_, _, cx| {
            view.update(cx, |view, cx| view.toggle_hidden(&of, cx));
        });
        let hide = div().flex().items_center().w_full().gap(pt(LEAD_GAP)).min_h(pt(TALL_ROW)).mt(pt(6.0));
        let hide = hide.child(lead(lucide::EYE_OFF).text_color(pal.text_secondary));
        let hide = hide.child(plain(TextRole::Body, pal.text_primary, HIDE)).child(div().flex_1()).child(switch);
        part.child(vanish.mt(pt(BELOW_HEAD))).child(hide)
    }

    fn info_ways_out(&self, id: &str, group: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let glyph = |glyph| lead(glyph).into_any_element();
        type Run = fn(&mut Workspace, &str, &mut Context<Workspace>);
        let mut ways: Vec<(&'static str, &'static str, AnyElement, Hsla, Run)> =
            vec![("info-clear", "Xoá lịch sử trò chuyện", glyph(lucide::TRASH_2), pal.danger_text, Self::ask_to_clear)];
        if group {
            ways.push(("info-leave", "Rời nhóm", glyph(lucide::LOG_OUT), pal.danger_text, Self::ask_to_leave));
        }
        let rows = ways.into_iter().map(|(key, text, mark, ink, run)| {
            let of = id.to_owned();
            let act = Self::on_click(cx, move |view, _, cx| run(view, &of, cx));
            let row = self.info_row(key, text, act, window, cx).gap(pt(LEAD_GAP)).min_h(pt(TALL_ROW)).text_color(ink);
            row.child(mark).child(plain(TextRole::Body, ink, text))
        });
        let rows: Vec<_> = rows.collect();
        section().gap(pt(2.0)).children(rows)
    }

    fn info_foot(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let count = self.data.selected().map_or(0, |thread| thread.messages.len());
        let line = |words| {
            let words = plain(TextRole::Caption, pal.text_muted, words);
            div().flex().items_center().justify_between().w_full().child(words)
        };
        let of = id.to_owned();
        let copy = Self::on_click(cx, move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(of.clone()));
            cx.emit(WorkspaceEvent::Told(info::ID_COPIED.to_owned()));
        });
        let hint = format!("Sao chép ID: {id}");
        let copy = Press::new("info-copy-id", hint.clone())
            .radius(5.0)
            .tooltip(Some(hint.into()))
            .on_click(Some(copy))
            .render(window, cx)
            .w(pt(98.0))
            .h(pt(22.0))
            .pl(pt(7.0))
            .pr(pt(4.0))
            .justify_between()
            .bg(pal.bg_elevated)
            .hover(|style| style.bg(pal.bg_hover))
            .role_text(TextRole::Caption)
            .text_color(pal.text_secondary)
            .child(div().font_family(cx.theme().mono_font_family.clone()).child(info::short_id(id)))
            .child(icon(lucide::COPY, 11.5));
        let count = plain(TextRole::Label, pal.text_secondary, format!("{count} tin nhắn"));
        let foot = div().w_full().px(pt(SIDE)).py(pt(12.0)).pr(pt(14.0)).bg(through(&pal, pal.bg_app));
        let foot = foot.child(line("Tổng số tin nhắn:").h(pt(20.0)).child(count));
        let foot = foot.child(line("Mã định danh (ID):").h(pt(22.0)).mt(pt(10.0)).child(copy));
        let rule = div().w_full().h(pt(1.0)).mb(pt(6.0)).bg(pal.border);
        div().flex_none().w_full().pb(pt(14.0)).child(rule).child(foot)
    }

    pub fn toggle_renaming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = self.data.selected() else { return };
        let at_zalo = own_names::zalo_name(self.settings.read(cx), &self.account.uin, &thread.id);
        if let Some(name) = self.info.model.toggle_renaming(thread, at_zalo) {
            self.info.new_name.update(cx, |field, cx| field.set_value(name, window, cx));
        }
        cx.notify();
    }

    /// Choose whether the new name of the open group is for all its members.
    pub fn rename_for(&mut self, for_all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = self.data.selected() else { return };
        let at_zalo = own_names::zalo_name(self.settings.read(cx), &self.account.uin, &thread.id);
        let typed = self.info.new_name.read(cx).value();
        if let Some(name) = self.info.model.rename_for(for_all, thread, at_zalo, &typed) {
            self.info.new_name.update(cx, |field, cx| field.set_value(name, window, cx));
        }
        cx.notify();
    }

    /// Whether the person of `thread` can be asked into a new group.
    fn can_start_group(&self, thread: &Thread) -> bool {
        !thread.is_group
            && thread.id != self.account.uin
            && !is_cloud_thread(thread, &self.account.send2me_id)
            && !is_oa_or_system_thread(thread)
    }

    /// Ask Zalo to give the group `id` the typed name.
    fn rename_group(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.can_change_threads(cx) {
            return;
        }
        let at_zalo = own_names::zalo_name(self.settings.read(cx), &self.account.uin, id).map(str::to_owned);
        let now = at_zalo.or_else(|| self.thread(id).map(|thread| thread.name.clone())).unwrap_or_default();
        if let GroupName::Ask(group_id, name) = self.info.model.group_name(id, &now) {
            let uin = self.account.uin.clone();
            let ask = WorkerCmd::RenameGroup { uin, activation_gen: account_epoch(), group_id, name };
            if !hand_over(ask) {
                self.info.model.group_named(id, false);
                cx.emit(WorkspaceEvent::Failed(info::NOT_RENAMED.to_owned()));
            }
        }
        cx.notify();
    }

    /// Zalo gave the group `id` the name the user asked for, or not. A name the user gave it for
    /// themselves makes room for the new one.
    pub(super) fn group_renamed(
        &mut self,
        id: String,
        name: String,
        result: Result<(), String>,
        cx: &mut Context<Self>,
    ) -> Changed {
        self.info.model.group_named(&id, result.is_ok());
        cx.notify();
        if let Err(why) = result {
            cx.emit(WorkspaceEvent::Failed(format!("{}: {why}", info::NOT_RENAMED)));
            return Changed::Nothing;
        }
        self.groups_renamed(vec![(canonical_group_id(&id), name.clone())], cx);
        let uin = self.account.uin.clone();
        self.change_settings(cx, |settings, threads| {
            let thread = threads.iter_mut().find(|thread| thread.id == id)?;
            own_names::take_back(settings, &uin, thread)
        });
        self.refresh(cx);
        cx.emit(WorkspaceEvent::Told(format!("Đã đổi tên nhóm: {name}")));
        Changed::One(id)
    }

    /// Give the open conversation the typed name.
    pub(super) fn rename_open(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.data.selected().map(|thread| thread.id.clone()) else { return };
        let Some(text) = self.info.model.new_name(&id) else { return };
        *text = self.info.new_name.read(cx).value().to_string();
        if self.info.model.renaming.as_ref().is_some_and(|renaming| renaming.for_all) {
            return self.rename_group(&id, cx);
        }
        let uin = self.account.uin.clone();
        let mut info = std::mem::take(&mut self.info.model);
        let told = self.change_settings(cx, |settings, threads| info.rename(&id, threads, settings, &uin));
        self.info.model = info;
        self.named(id, told, cx);
    }

    /// Show the name from Zalo for the open conversation again.
    pub fn take_name_back(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.data.selected().map(|thread| thread.id.clone()) else { return };
        let uin = self.account.uin.clone();
        let mut info = std::mem::take(&mut self.info.model);
        let told = self.change_settings(cx, |settings, threads| info.take_name_back(&id, threads, settings, &uin));
        self.info.model = info;
        self.named(id, told, cx);
    }

    fn named(&mut self, id: String, told: Option<String>, cx: &mut Context<Self>) {
        if let Some(told) = told {
            self.save(Changed::One(id));
            self.refresh(cx);
            cx.emit(WorkspaceEvent::Told(told));
        }
        cx.notify();
    }

    fn sync_again(&mut self, id: &str, told: &str, cx: &mut Context<Self>) {
        if self.can_change_threads(cx) {
            info::sync_again(&mut self.data, id).into_iter().flatten().for_each(send);
            cx.emit(WorkspaceEvent::Told(told.to_owned()));
            cx.notify();
        }
    }

    fn read_members_again(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.can_change_threads(cx) {
            self.data.fetching_group_members.insert(id.to_owned());
            send(WorkerCmd::FetchGroupMembers { group_id: id.to_owned() });
            cx.notify();
        }
    }

    /// Conversations that no list offers until their PIN is entered.
    pub(super) fn locked_threads(&self, cx: &App) -> HashSet<String> {
        locked_threads(self.settings.read(cx), &self.unlocked, &self.data.threads)
    }

    /// Open or close the choice of how long messages stay.
    pub fn toggle_vanish(&mut self, cx: &mut Context<Self>) {
        self.info.picks_vanish = !self.info.picks_vanish;
        cx.notify();
    }

    pub fn picks_vanish(&self) -> bool {
        self.info.picks_vanish
    }

    /// Let messages of the open conversation go after `duration_sec`, or with 0 no longer.
    pub fn set_vanish(&mut self, duration_sec: i64, cx: &mut Context<Self>) {
        self.info.picks_vanish = false;
        cx.notify();
        if !self.can_change_threads(cx) {
            return;
        }
        let Some(thread_id) = self.data.selected().map(|thread| thread.id.clone()) else { return };
        self.data.choose_vanish(&thread_id, duration_sec);
        send(WorkerCmd::SetThreadVanish { origin: self.stamp(), thread_id, duration_sec });
    }

    /// The choice of how long messages stay, below a button of the header that is `side` points large.
    pub(super) fn vanish_picker(
        &self,
        thread: &Thread,
        side: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !self.info.picks_vanish {
            return None;
        }
        let pal = palette(cx);
        let lasts = thread.vanish.as_ref().map(|vanish| vanish.duration_sec).filter(|secs| *secs > 0);
        let off = lasts.map(|_| (0, "Tắt tự xoá"));
        let rows = VANISH_DURATIONS.into_iter().chain(off).map(|(secs, label)| {
            let on = secs > 0 && lasts == Some(secs);
            let text = if on { format!("⏳ {label}  ✓") } else { label.to_owned() };
            // Room of the hourglass.
            let indent = if on || secs == 0 { 0.0 } else { 22.0 };
            let act = Self::on_click(cx, move |view, _, cx| view.set_vanish(secs, cx));
            let row = Press::new(("vanish", secs as usize), label).on_click(Some(act)).render(window, cx);
            let ink = if secs == 0 { pal.danger_text } else { pal.text_primary };
            row.pl(pt(indent)).w(pt(180.0)).h(pt(28.0)).child(plain(TextRole::Body, ink, text))
        });
        let rows: Vec<_> = rows.collect();
        let card = div()
            .id("vanish-picker")
            .absolute()
            .top(pt(side + 6.0))
            .left(pt(-160.0))
            .w(pt(206.0))
            .flex()
            .flex_col()
            .px(pt(8.0))
            .py(pt(6.0))
            .gap(pt(6.0))
            .rounded(pt(8.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .occlude()
            .child(plain(TextRole::Label, pal.text_primary, "Tin nhắn tự xoá"))
            .child(plain(TextRole::Caption, pal.text_muted, "Chỉ ẩn phía bạn").mb(pt(4.0)))
            .children(rows);
        Some(deferred(card).with_priority(MENU_PRIORITY))
    }
}

/// Colored square at the start of a row.
fn square(fill: Hsla) -> Div {
    let square = div().flex().flex_none().items_center().justify_center().size(pt(36.0));
    square.rounded(pt(8.0)).bg(fill)
}
