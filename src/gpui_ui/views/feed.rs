//! Page of the friends' posts, the photos of the account and the profile of one person.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, img, list, px, size, AnyElement, App, AppContext, ClipboardItem, Context, Div, Entity, HitboxBehavior,
    InteractiveElement, IntoElement, ListAlignment, ListState, ObjectFit, ParentElement, RenderImage, SharedString,
    Styled, StyledImage, Subscription, Window,
};
use gpui_component::input::{Input, InputState};
use gpui_component::{v_virtual_list, ActiveTheme, VirtualListScrollHandle};

use super::selected_text::{MessageTexts, SelectsText};
use super::workspace::{Columns, Workspace, WorkspaceEvent};
use crate::account_manager::account_epoch;
use crate::app_core::events::GuiEvent;
use crate::app_core::model::feed::{
    cover, profile_details, Feed, FeedTab, FriendRow, PostRow, Reader, LOADING, PACKET_COPIED, PHOTOS_FAILED,
    POSTS_FAILED, PROFILE_FAILED,
};
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::crypto::md5_hex;
use crate::feed::{FeedMedia, SocialUserProfile};
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::tab_bar::TabBar;
use crate::gpui_ui::fonts;
use crate::gpui_ui::pictures::{has_content, picture, pixels, Shown};
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{icon, sign, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, sheet, through, view_size, white};
use crate::text_norm::truncate_chars;
use crate::ui_core::feed::{
    column_margin, is_narrow_column, photo_columns, photo_tile, single_photo_size, COLUMN_WIDTH, COVER_HEIGHT,
    FRIENDS_WIDTH, MAX_PHOTOS, PHOTO_GAP, PHOTO_HEIGHT, TILE,
};
use crate::ui_core::lucide;
use crate::ui_core::navigation::Page;
use crate::ui_core::photo_viewer::GalleryPhoto;
use crate::ui_core::type_scale::{self, TextRole};
use crate::ui_core::workspace_layout::{list_pane_for_width, reading_column_width, ListPane};

const HEADER: f32 = 54.0;
/// Letters shown of the name of a friend, and of the text below.
const NAME_CHARS: usize = 22;
const ABOUT_CHARS: usize = 24;
/// Height of a friend, with the space below.
const FRIEND: f32 = 55.0;
/// Space between the cards of the column.
const CARD_GAP: f32 = 20.0;
const CARD_PAD: f32 = 18.0;
/// Height assumed for a post not drawn yet.
const USUAL_POST: f32 = 420.0;
const FRIENDS_HINT: &str = "Danh sách bạn bè trên Tường nhà";
const FIND_HINT: &str = "Tìm kiếm bạn bè trên Nhật ký…";
const EVERYONE: &str = "Nhật ký tất cả mọi người";

/// One piece of the scrolled column.
#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Profile,
    Summary,
    Failed(&'static str),
    Loading,
    Post(PostRow),
    Nothing,
    Photos,
    Packet,
}

pub(super) struct FeedPage {
    feed: Feed,
    /// The list of friends is open in a window without room for both.
    side_open: bool,
    friends: Vec<FriendRow>,
    /// Friends and posts there are, whatever is searched for.
    counts: (usize, usize),
    /// The feed was dropped, and the texts in the fields have to go too.
    clear_fields: bool,
    pieces: Vec<Piece>,
    query: Entity<InputState>,
    /// Account ids of the request shown as bytes: whose posts, and who reads them.
    packet: [Entity<InputState>; 2],
    friends_scroll: VirtualListScrollHandle,
    column: ListState,
    _subscriptions: [Subscription; 3],
}

impl FeedPage {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(FIND_HINT));
        let typed = cx.observe(&query, |view, field, cx| {
            let typed = field.read(cx).value().to_string();
            if view.feed.feed.query != typed {
                view.feed.feed.query = typed;
                view.list_feed(cx);
                view.feed.column.reset(view.feed.pieces.len());
            }
        });
        let packet = [(); 2].map(|()| cx.new(|cx| InputState::new(window, cx)));
        let owner = cx.observe(&packet[0], |view, field, cx| {
            view.feed.feed.packet_owner = field.read(cx).value().to_string();
            cx.notify();
        });
        let viewer = cx.observe(&packet[1], |view, field, cx| {
            view.feed.feed.packet_viewer = field.read(cx).value().to_string();
            cx.notify();
        });
        Self {
            feed: Feed::default(),
            side_open: false,
            friends: Vec::new(),
            counts: (0, 0),
            clear_fields: false,
            pieces: Vec::new(),
            query,
            packet,
            friends_scroll: VirtualListScrollHandle::new(),
            column: ListState::new(0, ListAlignment::Top, px(400.0)),
            _subscriptions: [typed, owner, viewer],
        }
    }
}

fn line(role: TextRole) -> f32 {
    type_scale::size(role) * fonts::line_ratio()
}

/// Card in the column of posts.
fn card(radius: f32, pad: (f32, f32), cx: &App) -> Div {
    let pal = palette(cx);
    let card = div().w_full().px(pt(pad.0 - 1.0)).py(pt(pad.1 - 1.0)).rounded(pt(radius));
    card.bg(pal.bg_elevated).border(pt(1.0)).border_color(pal.border)
}

fn feed_key(prefix: &str, url: &str) -> String {
    format!("{prefix}_{}", md5_hex(url))
}

/// Picture of the feed at `url`, unless the server has none.
fn feed_picture(prefix: &str, url: &str, cx: &mut App) -> Option<Arc<RenderImage>> {
    match picture(feed_key(prefix, url), url, cx) {
        Shown::Ready(image) => Some(image).filter(|image| has_content(image)),
        Shown::Waiting | Shown::Missing => None,
    }
}

impl Workspace {
    /// Work with the feed as the account on screen.
    fn with_feed<R>(&mut self, act: impl FnOnce(&mut Feed, &Reader) -> R, cx: &App) -> R {
        let mut feed = std::mem::take(&mut self.feed.feed);
        let done = act(&mut feed, &self.reader(cx));
        self.feed.feed = feed;
        done
    }

    fn reader<'a>(&'a self, cx: &'a App) -> Reader<'a> {
        Reader {
            uin: &self.account.uin,
            epoch: account_epoch(),
            settings: self.settings.read(cx),
            unlocked: &self.unlocked,
            name: &self.account.name,
            avatar: self.account.avatar.as_deref(),
            threads: &self.data.threads,
            members: &self.data.group_members_map,
        }
    }

    /// Do the same and send what has to be asked for.
    fn ask_feed<C: IntoIterator<Item = WorkerCmd>>(
        &mut self,
        act: impl FnOnce(&mut Feed, &Reader) -> C,
        cx: &mut Context<Self>,
    ) {
        let place = (self.feed.feed.tab, self.feed.feed.target().to_owned());
        let commands = self.with_feed(act, cx);
        for command in commands {
            match WORKER_TX.get().filter(|_| !self.stored_only) {
                Some(tx) => {
                    let _ = tx.send(command);
                }
                None => self.feed.feed.unsent(&command),
            }
        }
        self.list_feed(cx);
        if place != (self.feed.feed.tab, self.feed.feed.target().to_owned()) {
            self.feed.column.reset(self.feed.pieces.len());
        }
    }

    pub(super) fn load_posts(&mut self, cx: &mut Context<Self>) {
        self.ask_feed(Feed::request_posts, cx);
    }

    fn load_photos(&mut self, cx: &mut Context<Self>) {
        self.ask_feed(Feed::request_photos, cx);
    }

    fn show_feed_tab(&mut self, tab: FeedTab, cx: &mut Context<Self>) {
        self.ask_feed(|feed, reader| feed.show_tab(tab, reader), cx);
    }

    fn show_everyone(&mut self, cx: &mut Context<Self>) {
        self.feed.side_open = false;
        let show = |feed: &mut Feed, _: &Reader| {
            feed.show_everyone();
            None
        };
        self.ask_feed(show, cx);
    }

    fn pick_person(&mut self, uid: &str, name: &str, avatar: &str, cx: &mut Context<Self>) {
        self.feed.side_open = false;
        self.ask_feed(|feed, reader| feed.pick(uid, name, avatar, reader), cx);
    }

    /// Show the page with the profile and the posts of `uid`. Returns `false` while the page is
    /// switched off.
    pub fn open_profile(&mut self, uid: &str, cx: &mut Context<Self>) -> bool {
        if uid.is_empty() || !self.shows_feed(cx) {
            return false;
        }
        self.feed.side_open = false;
        self.ask_feed(|feed, reader| feed.show_profile(uid, reader), cx);
        self.open_page(Page::Feed, cx);
        true
    }

    /// The same for a person the page may not know, called `name` until their profile came.
    pub(super) fn open_profile_of(&mut self, uid: &str, name: &str, avatar: &str, cx: &mut Context<Self>) -> bool {
        if uid.is_empty() || !self.shows_feed(cx) {
            return false;
        }
        self.feed.side_open = false;
        self.ask_feed(|feed, reader| feed.show_person(uid, name, avatar, reader), cx);
        self.open_page(Page::Feed, cx);
        true
    }

    /// Friends the page knows.
    pub(super) fn known_friends(&self) -> &[SocialUserProfile] {
        &self.feed.feed.friends
    }

    /// Drop the posts and the requests under way, and leave the page.
    pub(super) fn clear_feed(&mut self, cx: &mut Context<Self>) {
        self.feed.feed.clear();
        self.feed.side_open = false;
        self.feed.friends.clear();
        self.feed.clear_fields = true;
        self.feed.pieces.clear();
        self.feed.column.reset(0);
        if self.page() == Page::Feed {
            self.back_to_messages(cx);
        }
    }

    /// Something of the feed came from the worker.
    pub fn feed_came(&mut self, event: GuiEvent, cx: &mut Context<Self>) {
        let take = |feed: &mut Feed, reader: &Reader| match event {
            GuiEvent::SocialProfileLoaded(permit, uid, came) => feed.profile_came(&permit, &uid, came, reader),
            GuiEvent::SocialAvatarsLoaded(permit, came) => feed.photos_came(&permit, came, reader),
            GuiEvent::SocialTimelineLoaded(permit, came) => feed.posts_came(&permit, came, reader),
            _ => {}
        };
        self.with_feed(take, cx);
        self.list_feed(cx);
    }

    /// Work out what the page shows, if it is on screen.
    pub(super) fn list_feed(&mut self, cx: &mut Context<Self>) {
        if self.page() != Page::Feed {
            return;
        }
        let read = |feed: &mut Feed, reader: &Reader| {
            feed.leave_hidden(reader);
            (feed.friend_rows(reader), feed.post_rows(reader), feed.counts(reader))
        };
        let (friends, posts, counts) = self.with_feed(read, cx);
        let feed = &self.feed.feed;
        let mut pieces = Vec::new();
        match feed.tab {
            FeedTab::Posts => {
                pieces.extend(feed.profile.is_some().then_some(Piece::Profile));
                pieces.push(Piece::Summary);
                pieces.extend(feed.profile_failed.then_some(Piece::Failed(PROFILE_FAILED)));
                pieces.extend(feed.posts_failed.then_some(Piece::Failed(POSTS_FAILED)));
                if counts.1 == 0 {
                    pieces.extend(feed.loading_posts.then_some(Piece::Loading));
                } else if posts.is_empty() {
                    pieces.push(Piece::Nothing);
                }
                pieces.extend(posts.into_iter().map(Piece::Post));
            }
            FeedTab::Photos => pieces.push(Piece::Photos),
            FeedTab::Packet => pieces.push(Piece::Packet),
        }
        self.feed.friends = friends;
        self.feed.counts = counts;
        if pieces != self.feed.pieces {
            let top = self.feed.column.logical_scroll_top();
            let guess = px(USUAL_POST);
            self.feed.column.reset_with_uniform_height(pieces.len(), guess);
            self.feed.column.scroll_to(top);
            self.feed.pieces = pieces;
        }
        cx.notify();
    }

    /// The authors of the posts on the page, as listed.
    pub fn listed_posts(&self) -> Vec<&str> {
        let posts = self.feed.pieces.iter().filter_map(|piece| match piece {
            Piece::Post(row) => Some(row.name.as_str()),
            _ => None,
        });
        posts.collect()
    }

    /// The friends beside the posts, as listed.
    pub fn listed_friends(&self) -> Vec<&str> {
        self.feed.friends.iter().map(|friend| friend.name.as_str()).collect()
    }

    /// Whose profile is above the posts.
    pub fn shown_profile(&self) -> Option<&str> {
        self.feed.feed.profile.as_ref().map(|profile| profile.display_name.as_str())
    }

    pub fn feed_query(&self) -> &Entity<InputState> {
        &self.feed.query
    }

    pub(super) fn render_feed(&mut self, columns: Columns, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if std::mem::take(&mut self.feed.clear_fields) {
            for field in [&self.feed.query, &self.feed.packet[0], &self.feed.packet[1]] {
                field.clone().update(cx, |field, cx| field.set_value("", window, cx));
            }
        }
        let width = view_size(window).0 - columns.nav_width - columns.gap;
        let pane = list_pane_for_width(width, FRIENDS_WIDTH);
        let collapsed = pane == ListPane::Collapsed;
        self.feed.side_open &= collapsed;
        let side = match pane {
            ListPane::Docked(width) => Some(width),
            ListPane::Collapsed => self.feed.side_open.then_some(width),
        };
        let area = div().flex().flex_1().min_w_0().h_full();
        let area = area.children(side.map(|width| self.feed_side(width, window, cx)));
        if self.feed.side_open {
            return area.into_any_element();
        }
        let width = width - side.unwrap_or_default();
        let pal = palette(cx);
        let main = div().flex().flex_col().flex_1().min_w_0().h_full().bg(through(&pal, pal.bg_chat_canvas));
        let header = self.feed_header(collapsed, width, cx);
        let main = main.child(header).child(self.feed_column(width, window, cx));
        area.child(sheet(main, columns.gap, &pal)).into_any_element()
    }

    fn feed_header(&self, collapsed: bool, width: f32, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let pad = if width < 520.0 { 12.0 } else { 24.0 };
        let view = cx.entity();
        let friends = collapsed.then(|| {
            FormButton::raised("feed-friends", "")
                .glyph(lucide::USERS)
                .tooltip(FRIENDS_HINT)
                .width(40.0)
                .height(34.0)
                .on_click(move |_, _, cx| {
                    view.update(cx, |view, cx| {
                        view.feed.side_open = true;
                        cx.notify();
                    });
                })
        });
        let room = width - 2.0 * pad - if collapsed { 48.0 } else { 0.0 };
        let active = FeedTab::ALL.iter().position(|tab| *tab == self.feed.feed.tab).unwrap_or(0);
        let view = cx.entity();
        let tabs = FeedTab::ALL.map(|tab| (tab.icon(), tab.title()));
        let tabs = TabBar::new("feed-tab", tabs, active, room, move |index, _, cx| {
            if let Some(tab) = FeedTab::ALL.get(index) {
                view.update(cx, |view, cx| view.show_feed_tab(*tab, cx));
            }
        });
        let header = div().flex().flex_none().items_center().gap(pt(8.0)).h(pt(HEADER)).px(pt(pad));
        let header = header.bg(through(&pal, pal.bg_sidebar)).border_b(pt(1.0)).border_color(pal.border);
        header.children(friends).child(tabs)
    }

    fn feed_side(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let view = cx.entity();
        let refresh = FormButton::raised("feed-refresh", "Làm mới")
            .letter(lucide::REFRESH)
            .role(TextRole::Label)
            .height(28.0)
            .enabled(!self.feed.feed.loading_posts)
            .on_click(move |_, _, cx| view.update(cx, |view, cx| view.load_posts(cx)));
        let title = div().flex_1().min_w_0().mt(pt(-7.0)).truncate().role_text(TextRole::Heading).child("Tường nhà");
        let head = div().flex().items_center().text_color(pal.text_primary).child(title).child(refresh);
        let view = cx.entity();
        let show_all = move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| view.show_everyone(cx));
        };
        let everyone = if self.feed.feed.target().is_empty() {
            FormButton::solid("feed-everyone", EVERYONE, pal.primary).ink(pal.primary_fg).edge(pal.primary)
        } else {
            FormButton::raised("feed-everyone", EVERYONE)
        };
        let everyone = everyone
            .glyph(lucide::GLOBE)
            .role(TextRole::Label)
            .height(34.0)
            .full_width()
            .align_left()
            .on_click(show_all);
        let rule = div().my(pt(2.5)).h(pt(1.0)).bg(pal.border);
        let count = format!("BẠN BÈ TRÊN TƯỜNG NHÀ ({})", self.feed.counts.0);
        let count = div().role_text(TextRole::Caption).text_color(pal.text_muted).child(count);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .w(pt(width))
            .p(pt(13.0))
            .bg(through(&pal, pal.bg_sidebar))
            .border(pt(1.0))
            .border_color(through(&pal, pal.border))
            .child(head)
            .child(div().mt(pt(16.0)).child(self.feed_search(cx)))
            .child(div().mt(pt(16.0)).child(everyone))
            .child(div().mt(pt(16.0)).child(rule))
            .child(count.mt(pt(12.0)))
            .child(self.feed_friends(window, cx))
    }

    fn feed_search(&self, cx: &App) -> Div {
        let pal = palette(cx);
        let filled = !self.feed.feed.query.is_empty();
        let input = Input::new(&self.feed.query).appearance(false).aria_label("Tìm kiếm trên Nhật ký");
        let input = Styled::h(input, pt(line(TextRole::Body))).p(pt(0.0)).role_text(TextRole::Body);
        div()
            .flex()
            .items_center()
            .h(pt(34.0))
            .pl(pt(15.0 - 6.5 - 1.0))
            .pr(pt(7.0))
            .gap(pt(9.5))
            .bg(pal.bg_input)
            .border(pt(1.0))
            .border_color(if filled { pal.primary.opacity(0.65) } else { pal.border })
            .rounded(pt(8.0))
            .text_color(pal.text_primary)
            .child(icon(lucide::SEARCH, 13.0).text_color(if filled { pal.primary_hover } else { pal.text_muted }))
            .child(div().flex_1().min_w_0().child(input))
    }

    fn feed_friends(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let row = size(px(0.0), pt_px(FRIEND, window));
        let sizes = vec![row; self.feed.friends.len()];
        let total = row.height * sizes.len() as f32;
        let scroll = self.feed.friends_scroll.clone();
        let viewport = scroll.bounds().size.height;
        let overflows = viewport > px(0.0) && total > viewport;
        let bar = overflows.then(|| scrolling::bar(&scroll, window, cx));
        let rows = v_virtual_list(cx.entity(), "feed-friend-rows", Rc::new(sizes), move |view, range, window, cx| {
            let shown = view.feed.friends.get(range).unwrap_or_default().to_vec();
            let draw = |friend| view.feed_friend(friend, overflows, window, cx).into_any_element();
            shown.into_iter().map(draw).collect::<Vec<AnyElement>>()
        });
        div().relative().flex_1().min_h_0().mt(pt(12.0)).child(rows.track_scroll(&scroll)).children(bar)
    }

    fn feed_friend(
        &self,
        friend: FriendRow,
        beside_bar: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pal = palette(cx);
        let FriendRow { uid, name, avatar, about, selected } = friend;
        let on_dark = selected && pal.is_dark;
        let face = photo(&name, false, Some(&avatar).filter(|url| !url.is_empty()).map(String::as_str), 36.0, cx);
        let id = SharedString::from(format!("feed-friend-{uid}"));
        let shown = name.clone();
        let pick = Self::on_click(cx, move |view, _, cx| view.pick_person(&uid, &name, &avatar, cx));
        let title = div().truncate().role_text(TextRole::Body);
        let title = title
            .text_color(if on_dark { white() } else { pal.text_primary })
            .child(truncate_chars(&shown, NAME_CHARS).into_owned());
        let about_ink = if on_dark { pal.text_on_selected_muted } else { pal.text_secondary };
        let about = div()
            .truncate()
            .role_text(TextRole::Caption)
            .text_color(about_ink)
            .child(truncate_chars(&about, ABOUT_CHARS).into_owned());
        let words = div().flex().flex_col().flex_1().min_w_0().ml(pt(8.0)).gap(pt(2.0)).child(title).child(about);
        let row = Press::new(id, shown)
            .radius(8.0)
            .on_click(Some(pick))
            .render(window, cx)
            .w_full()
            .h(pt(FRIEND - 3.0))
            .pl(pt(7.0))
            .pr(pt(8.0))
            .border(pt(1.0))
            .map(|el| {
                if selected {
                    el.bg(pal.bg_selected).border_color(pal.primary.opacity(0.55))
                } else {
                    el.border_color(pal.border.opacity(0.0)).hover(|style| style.bg(pal.bg_hover))
                }
            })
            .child(face)
            .child(words);
        div().h(pt(FRIEND)).when(beside_bar, |el| el.pr(pt(BAR_ROOM))).child(row)
    }

    fn feed_column(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let state = self.feed.column.clone();
        let overflows = state.max_offset_for_scrollbar().y > px(0.0);
        let room = if overflows { width - BAR_ROOM } else { width };
        let column = reading_column_width(room, column_margin(room), COLUMN_WIDTH);
        let side = ((room - column) * 0.5).max(0.0);
        let view = cx.weak_entity();
        let watch = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, texts, window, cx| {
                let _ = view.update(cx, |view, cx| view.watch_texts(&texts, window, cx));
            },
        );
        let draw = cx.processor(move |view: &mut Self, place: usize, window, cx| {
            let last = view.feed.pieces.len() == place + 1;
            let Some(piece) = view.feed.pieces.get(place).cloned() else { return div().into_any_element() };
            let item = div().pl(pt(side)).w(pt(side + column));
            let item = item.pt(pt(if place == 0 { 14.0 } else { 0.0 })).pb(pt(if last { 38.0 } else { CARD_GAP }));
            item.child(view.feed_piece(piece, column, window, cx)).into_any_element()
        });
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .mt(pt(6.0))
            .child(watch.absolute().size_full())
            .child(list(state.clone(), draw).size_full())
            .children(overflows.then(|| scrolling::bar(&state, window, cx)))
    }

    fn feed_piece(&self, piece: Piece, width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let words = |place: &str| self.chat.texts.named(format!("feed-{place}"), cx);
        let note = |text: &'static str| words(text).written(text).role_text(TextRole::Body);
        match piece {
            Piece::Profile => self.feed_profile(width, window, cx).into_any_element(),
            Piece::Summary => self.feed_summary(width, cx).into_any_element(),
            Piece::Failed(text) => note(text).text_color(pal.danger_text).into_any_element(),
            Piece::Loading => note(LOADING).text_color(pal.text_secondary).into_any_element(),
            Piece::Post(row) => self.feed_post(&row, width, window, cx).into_any_element(),
            Piece::Nothing => self.feed_nothing(cx).into_any_element(),
            Piece::Photos => self.feed_photos(window, cx).into_any_element(),
            Piece::Packet => self.feed_packet(cx).into_any_element(),
        }
    }

    fn feed_profile(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let Some(profile) = self.feed.feed.profile.clone() else { return div() };
        let (name, avatar) = self.feed_identity(&profile, cx);
        let banner = cover(&profile).and_then(|url| feed_picture("cov", url, cx)).map(|image| {
            let title = format!("Ảnh bìa của {name}");
            let view = Self::shows_picture("cov", [cover(&profile).unwrap_or_default(); 2], &title, &name, cx);
            let press = Press::new("feed-cover", title).radius(10.0).on_click(Some(view));
            let image = img(image).size_full().rounded(pt(10.0)).object_fit(ObjectFit::Cover);
            press.render(window, cx).w_full().h(pt(COVER_HEIGHT)).mb(pt(18.0)).child(image)
        });
        let face = photo(&name, false, Some(avatar.as_str()).filter(|url| !url.is_empty()), 56.0, cx);
        let words = self.chat.texts.named(format!("feed-profile-{}", profile.uid), cx);
        let title = words.written(name).role_text(TextRole::Title).text_color(pal.text_primary);
        let status = (!profile.status.is_empty())
            .then(|| words.written(profile.status.clone()).role_text(TextRole::Body).text_color(pal.text_secondary));
        let details = words.written(profile_details(&profile)).role_text(TextRole::Caption);
        let details = details.text_color(pal.text_muted);
        let text = div().flex().flex_col().flex_1().min_w_0().gap(pt(6.0)).child(title).children(status).child(details);
        let everyone = Self::everyone_button(width, cx);
        let row = div()
            .flex()
            .gap(pt(8.0))
            .child(div().mr(pt(6.0)).child(face))
            .child(text)
            .child(div().flex().items_center().child(everyone));
        card(14.0, (CARD_PAD, CARD_PAD), cx).children(banner).child(row)
    }

    /// Opens the picture whose small copy is kept as [`feed_picture`] does.
    fn shows_picture(
        prefix: &str,
        [thumb, full]: [&str; 2],
        title: &str,
        sender: &str,
        cx: &Context<Self>,
    ) -> ClickHandler {
        let photo = GalleryPhoto {
            tex_key: feed_key(prefix, thumb),
            thumb_url: thumb.to_owned(),
            full_url: full.to_owned(),
            title: title.to_owned(),
            sender: sender.to_owned(),
            time: String::new(),
        };
        Self::on_click(cx, move |view, _, cx| view.look_at(photo.clone(), cx))
    }

    fn feed_identity(&self, profile: &SocialUserProfile, cx: &App) -> (String, String) {
        self.feed.feed.profile_identity(profile, &self.reader(cx))
    }

    fn everyone_button(width: f32, cx: &mut Context<Self>) -> FormButton {
        let view = cx.entity();
        let button = if is_narrow_column(width) {
            FormButton::plain("feed-back", "").glyph(lucide::GLOBE).tooltip("Xem tất cả mọi người").width(32.0)
        } else {
            FormButton::plain("feed-back", "Xem tất cả mọi người")
        };
        let button = button.role(TextRole::Label).height(32.0);
        button.on_click(move |_, _, cx| view.update(cx, |view, cx| view.show_everyone(cx)))
    }

    fn feed_summary(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let text = format!("Dòng thời gian Nhật ký ({} bài đăng)", self.feed.counts.1);
        let view = cx.entity();
        let button = if is_narrow_column(width) {
            FormButton::plain("feed-photos", "").width(32.0)
        } else {
            FormButton::plain("feed-photos", "Kho ảnh cá nhân")
        };
        let button = button.glyph(lucide::IMAGE).role(TextRole::Label).height(28.0).tooltip("Kho ảnh cá nhân");
        let button =
            button.on_click(move |_, _, cx| view.update(cx, |view, cx| view.show_feed_tab(FeedTab::Photos, cx)));
        let words = self.chat.texts.named("feed-summary".to_owned(), cx);
        let title = div().flex().flex_1().min_w_0().items_center().gap(pt(8.0)).role_text(TextRole::Body);
        let title = title.text_color(palette(cx).text_primary).child(icon(lucide::GLOBE, 13.5));
        let title = title.mt(pt(-8.0)).child(words.written(text).min_w_0());
        card(12.0, (16.0, 12.0), cx).flex().items_center().child(title).child(button)
    }

    fn feed_nothing(&self, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let view = cx.entity();
        let everyone = (!self.feed.feed.target().is_empty()).then(|| {
            FormButton::solid("feed-back-all", "Xem Nhật ký tất cả mọi người", pal.primary)
                .ink(pal.primary_fg)
                .role(TextRole::Label)
                .height(34.0)
                .on_click(move |_, _, cx| view.update(cx, |view, cx| view.show_everyone(cx)))
        });
        let text = self.feed.feed.nothing_shown();
        let words = self.chat.texts.named("feed-nothing".to_owned(), cx).written(text);
        let words = words.role_text(TextRole::Title).text_color(pal.text_secondary);
        let card = card(14.0, (24.0, 28.0), cx).mt(pt(28.0));
        card.flex().flex_col().items_center().gap(pt(16.0)).child(words).children(everyone)
    }

    fn feed_post(&self, row: &PostRow, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let Some(item) = self.feed.feed.items.get(row.index).cloned() else { return div() };
        let words = self.chat.texts.named(format!("feed-post-{}", item.feed_id), cx);
        let inner = width - 2.0 * CARD_PAD;
        let content = (!item.content.trim().is_empty()).then(|| {
            words.written(item.content.clone()).mt(pt(18.0)).role_text(TextRole::Body).text_color(pal.text_primary)
        });
        let photos: Vec<_> = item.media_list.iter().take(MAX_PHOTOS).cloned().collect();
        let about = (item.content.as_str(), row.name.as_str());
        let photos = match photos.as_slice() {
            [] => None,
            [only] => Some(self.only_photo((row.index, only), about, inner, window, cx)),
            several => Some(Self::photo_grid((row.index, several), about, inner, window, cx)),
        };
        let pill = |glyph: Div, text: String| {
            let text = words.written(text).role_text(TextRole::Label).text_color(pal.text_secondary);
            let pill = div().flex().flex_none().items_center().px(pt(11.0)).py(pt(4.0)).rounded(pt(16.0));
            pill.bg(pal.bg_input).border(pt(1.0)).border_color(pal.border).child(glyph).child(text)
        };
        let likes = pill(
            sign("♥", 13.5).text_color(pal.danger_text).mr(pt(5.0)),
            format!("{} lượt thích", item.reaction.like_count),
        );
        let comments = pill(
            icon(lucide::MESSAGE_SQUARE, 12.5).text_color(pal.primary_hover).mr(pt(6.0)),
            format!("{} bình luận", item.reaction.comment_count),
        );
        card(14.0, (CARD_PAD, CARD_PAD), cx)
            .child(Self::post_head(row, item.status_badge.as_deref(), &words, window, cx))
            .children(content)
            .children(photos.map(|photos| photos.mt(pt(18.0))))
            .child(div().mt(pt(20.5)).h(pt(1.0)).bg(pal.border))
            .child(div().flex().mt(pt(20.5)).gap(pt(10.0)).child(likes).child(comments))
    }

    fn post_head(
        row: &PostRow,
        badge: Option<&str>,
        words: &MessageTexts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pal = palette(cx);
        let pick = || {
            let row = row.clone();
            Self::on_click(cx, move |view, _, cx| view.pick_person(&row.uid, &row.name, &row.avatar, cx))
        };
        let (on_face, on_name) = (pick(), pick());
        let id = |part: &str| SharedString::from(format!("feed-{part}-{}", row.index));
        let face = photo(&row.name, false, Some(row.avatar.as_str()).filter(|url| !url.is_empty()), 42.0, cx);
        let press = Press::new(id("face"), row.name.clone()).radius(21.0).on_click(Some(on_face));
        let face = press.render(window, cx).child(face);
        let press = Press::new(id("name"), row.name.clone()).radius(4.0).on_click(Some(on_name));
        let name = words.passed(row.name.clone()).truncate().role_text(TextRole::Title).text_color(pal.primary_hover);
        let name = press.render(window, cx).flex_shrink_1().min_w_0().child(name);
        let badge = badge.map(|badge| {
            let badge = words.written(format!("· {badge}")).flex_none();
            badge.role_text(TextRole::Caption).text_color(pal.text_muted)
        });
        let date = words.written(row.date.clone()).role_text(TextRole::Caption).text_color(pal.text_muted);
        let first = div().flex().items_center().gap(pt(8.0)).child(name).children(badge);
        let text = div().flex().flex_col().flex_1().min_w_0().gap(pt(6.0)).child(first).child(date);
        div().flex().gap(pt(12.0)).child(face).child(text)
    }

    fn only_photo(
        &self,
        (post, media): (usize, &FeedMedia),
        (title, sender): (&str, &str),
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pal = palette(cx);
        let image = feed_picture("fmed", &media.thumbnail, cx);
        let loaded = image.as_ref().map(|image| pixels(image).map(|side| side as f32));
        let size = single_photo_size(loaded, [media.width, media.height], [width, PHOTO_HEIGHT]);
        let view = Self::shows_picture("fmed", [&media.thumbnail, &media.url], title, sender, cx);
        let tile = Self::feed_photo((format!("feed-photo-{post}"), view), image, size, 10.0, 24.0, window, cx);
        let edge = div().absolute().inset_0().rounded(pt(10.0)).border(pt(1.0)).border_color(pal.border);
        let edge = edge.group_hover("feed-photo", |style| style.border(pt(1.5)).border_color(pal.primary));
        div().flex().justify_center().child(tile.when(loaded.is_some(), |tile| tile.child(edge)))
    }

    fn photo_grid(
        (post, photos): (usize, &[FeedMedia]),
        (title, sender): (&str, &str),
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pal = palette(cx);
        let size = photo_tile(photos.len(), width);
        let mut rows = div().flex().flex_col().gap(pt(PHOTO_GAP));
        for (place, line) in photos.chunks(photo_columns(photos.len())).enumerate() {
            let tiles = line.iter().enumerate().map(|(column, media)| {
                let image = feed_picture("fmed", &media.thumbnail, cx);
                let loaded = image.is_some();
                let view = Self::shows_picture("fmed", [&media.thumbnail, &media.url], title, sender, cx);
                let id = format!("feed-photo-{post}-{place}-{column}");
                let edge = div().absolute().inset(pt(-0.75)).rounded(pt(8.75)).border(pt(1.5));
                let edge = edge.border_color(pal.primary).invisible();
                let edge = edge.group_hover("feed-photo", |style| style.visible());
                Self::feed_photo((id, view), image, size, 8.0, 20.0, window, cx).when(loaded, |tile| tile.child(edge))
            });
            let tiles: Vec<_> = tiles.collect();
            rows = rows.child(div().flex().gap(pt(PHOTO_GAP)).children(tiles));
        }
        rows
    }

    /// Photo that opens larger, or a box until it is loaded.
    fn feed_photo(
        (id, view): (String, ClickHandler),
        image: Option<Arc<RenderImage>>,
        [width, height]: [f32; 2],
        radius: f32,
        glyph: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let pal = palette(cx);
        let press = Press::new(SharedString::from(id), "Phóng to ảnh").radius(radius).on_click(Some(view));
        let tile = press.render(window, cx).group("feed-photo").justify_center().w(pt(width)).h(pt(height));
        match image {
            Some(image) => tile.child(img(image).size_full().rounded(pt(radius)).object_fit(ObjectFit::Cover)),
            None => tile.bg(pal.bg_input).child(icon(lucide::IMAGE, glyph).text_color(pal.text_muted)),
        }
    }

    fn feed_photos(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let feed = &self.feed.feed;
        let view = cx.entity();
        let refresh = FormButton::filled("feed-photos-refresh", "Làm mới")
            .role(TextRole::Label)
            .enabled(!feed.loading_photos)
            .on_click(move |_, _, cx| view.update(cx, |view, cx| view.load_photos(cx)));
        let words = self.chat.texts.named("feed-photos".to_owned(), cx);
        let title = words.written(format!("Kho ảnh Nhật ký cá nhân ({} ảnh)", feed.photos.len()));
        let title = title.role_text(TextRole::Title).text_color(pal.text_primary);
        let head = div().flex().items_center().gap(pt(8.0)).child(title).child(refresh);
        let failed = feed
            .photos_failed
            .then(|| words.written(PHOTOS_FAILED).mt(pt(16.0)).role_text(TextRole::Body).text_color(pal.danger_text));
        let tiles = feed.photos.iter().enumerate().map(|(place, media)| {
            let image = feed_picture("fava", &media.thumbnail, cx);
            let title = format!("Ảnh Nhật ký ({})", media.photo_id);
            let view = Self::shows_picture("fava", [&media.thumbnail, &media.url], &title, &self.account.name, cx);
            Self::feed_photo((format!("feed-own-{place}"), view), image, [TILE; 2], 8.0, 20.0, window, cx)
        });
        let tiles: Vec<_> = tiles.collect();
        let grid = div().flex().flex_wrap().mt(pt(16.0)).gap_x(pt(8.0)).gap_y(pt(6.0)).children(tiles);
        card(14.0, (16.0, 16.0), cx).child(head).children(failed).child(grid)
    }

    fn feed_packet(&self, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let field = |state: &Entity<InputState>, label: &'static str| {
            let input = Input::new(state).appearance(false).aria_label(label);
            let input = Styled::h(input, pt(line(TextRole::Body))).p(pt(0.0)).role_text(TextRole::Body);
            let frame = div().flex().items_center().w(pt(140.0)).h(pt(26.0)).px(pt(4.0)).rounded(pt(8.0));
            let frame = frame.bg(pal.bg_input).border(pt(1.0)).border_color(pal.border).child(input);
            div().flex().items_center().gap(pt(8.0)).role_text(TextRole::Body).child(label).child(frame)
        };
        let [owner, viewer] = &self.feed.packet;
        let fields = div().flex().flex_wrap().gap(pt(8.0)).text_color(pal.text_primary);
        let fields = fields.child(field(owner, "Owner UID:")).child(field(viewer, "Viewer UID:"));
        let hex = self.feed.feed.packet_hex();
        let words = self.chat.texts.named("feed-packet".to_owned(), cx);
        let code = words.written(hex.clone()).mt(pt(12.0)).role_text(TextRole::Label);
        let code = code.font_family(cx.theme().mono_font_family.clone()).text_color(pal.text_primary).bg(pal.bg_input);
        let view = cx.entity();
        let copy = FormButton::filled("feed-packet-copy", "Sao chép Hex Packet").letter(lucide::COPY).on_click(
            move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(hex.clone()));
                view.update(cx, |_, cx| cx.emit(WorkspaceEvent::Told(PACKET_COPIED.to_owned())));
            },
        );
        let copy = div().flex().mt(pt(6.0)).child(copy);
        card(14.0, (16.0, 16.0), cx).child(fields).child(code).child(copy)
    }
}
