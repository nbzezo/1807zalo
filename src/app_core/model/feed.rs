//! The feed page: posts of friends, photos of the account and the profile of one person.

use std::collections::{HashMap, HashSet};

use super::inbox::is_hidden;
use crate::app_core::feed_lifecycle::{request_permit, FeedPermit};
use crate::app_core::settings::AppSettings;
use crate::app_core::worker::WorkerCmd;
use crate::chat::{SidebarMember, Thread};
use crate::feed::{
    clean_feed_uid, format_vn_timestamp_ms, is_placeholder_author_name, normalize_social_media_url, packet, FeedItem,
    FeedMedia, SocialUserProfile,
};
use crate::message_model::MessageKind;
use crate::ui_core::lucide;
use crate::vn_search::{fold_vn_search, matches_vn_query};

/// Photos of the account asked for at once.
const PHOTOS: u32 = 20;
/// Posts per page in a request packet.
const PACKET_COUNT: u32 = 20;

/// How the ids of posts made of photos from a conversation begin.
const SHARED: &str = "shared_media_";

pub const LOADING: &str = "Đang đồng bộ Nhật ký & bài đăng của bạn bè…";
pub const POSTS_FAILED: &str = "Không tải được Nhật ký. Bấm \"Làm mới\" để thử lại.";
pub const PHOTOS_FAILED: &str = "Không tải được kho ảnh. Bấm \"Làm mới\" để thử lại.";
pub const PROFILE_FAILED: &str = "Không tải được hồ sơ của người này.";
pub const PACKET_COPIED: &str = "Đã sao chép gói tin Command 50001 vào clipboard";

/// A part of the feed page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FeedTab {
    #[default]
    Posts,
    Photos,
    /// The bytes of a feed request, for debugging.
    Packet,
}

impl FeedTab {
    pub const ALL: [Self; 3] = [Self::Posts, Self::Photos, Self::Packet];

    pub fn title(self) -> &'static str {
        match self {
            Self::Posts => "Nhật Ký",
            Self::Photos => "Kho Ảnh Cá Nhân",
            Self::Packet => "Dữ liệu kỹ thuật Nhật ký",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Posts => lucide::GLOBE,
            Self::Photos => lucide::IMAGE,
            Self::Packet => lucide::FILE_TEXT,
        }
    }
}

/// The account that reads the feed, and where names and pictures of people are looked up.
pub struct Reader<'a> {
    pub uin: &'a str,
    pub epoch: u64,
    pub settings: &'a AppSettings,
    /// Hidden conversations opened with the PIN in this session.
    pub unlocked: &'a HashSet<String>,
    pub name: &'a str,
    pub avatar: Option<&'a str>,
    pub threads: &'a [Thread],
    pub members: &'a HashMap<String, Vec<SidebarMember>>,
}

/// Whether the account `uin` uses the feed.
pub fn is_on(settings: &AppSettings, uin: &str) -> bool {
    settings.feed_enabled_by_uin.get(uin).copied().unwrap_or(true)
}

impl Reader<'_> {
    /// Whether the conversation must not be noticed: it is hidden and its PIN was not entered.
    fn hides(&self, thread: &Thread) -> bool {
        is_hidden(self.settings, &thread.id, thread.presentation.hidden) && !self.unlocked.contains(&thread.id)
    }

    fn hidden_people(&self) -> HashSet<String> {
        let hidden = self.threads.iter().filter(|thread| !thread.is_group && self.hides(thread));
        hidden.map(|thread| clean_feed_uid(&thread.id)).collect()
    }
}

/// A friend in the list beside the posts.
#[derive(Debug, Clone, PartialEq)]
pub struct FriendRow {
    pub uid: String,
    pub name: String,
    pub avatar: String,
    pub about: String,
    pub selected: bool,
}

/// A post to show: a place in [`Feed::items`] and what is known better than there.
#[derive(Debug, Clone, PartialEq)]
pub struct PostRow {
    pub index: usize,
    pub uid: String,
    pub name: String,
    pub avatar: String,
    pub date: String,
}

#[derive(Default)]
pub struct Feed {
    /// Allows the requests under way; replaced with the account.
    permit: Option<FeedPermit>,
    pub tab: FeedTab,
    /// Account whose posts are shown, or empty for everyone's.
    target: String,
    /// The profile shown above the posts of `target`.
    pub profile: Option<SocialUserProfile>,
    pub items: Vec<FeedItem>,
    pub friends: Vec<SocialUserProfile>,
    pub photos: Vec<FeedMedia>,
    pub loading_posts: bool,
    pub loading_photos: bool,
    pub posts_failed: bool,
    pub photos_failed: bool,
    pub profile_failed: bool,
    /// Narrows both the friends and the posts.
    pub query: String,
    pub packet_owner: String,
    pub packet_viewer: String,
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Feed {
    /// Drop everything, and the requests under way with it.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn cancel(&mut self) {
        if let Some(permit) = self.permit.take() {
            permit.cancel();
        }
    }

    /// Leave to ask for something. Answers to requests of another account never come, so they are
    /// not waited for any more.
    fn permit(&mut self, reader: &Reader) -> Option<FeedPermit> {
        if self.permit.as_ref().is_none_or(|old| !old.valid_for(reader.uin, reader.epoch)) {
            self.loading_posts = false;
            self.loading_photos = false;
        }
        request_permit(is_on(reader.settings, reader.uin), reader.uin, reader.epoch, &mut self.permit)
    }

    fn accepts(&self, permit: &FeedPermit, reader: &Reader) -> bool {
        is_on(reader.settings, reader.uin)
            && permit.valid_for(reader.uin, reader.epoch)
            && self.permit.as_ref().is_some_and(|current| permit.matches(current))
    }

    /// Ask for the posts, unless they are on their way.
    pub fn request_posts(&mut self, reader: &Reader) -> Option<WorkerCmd> {
        let permit = self.permit(reader)?;
        if std::mem::replace(&mut self.loading_posts, true) {
            return None;
        }
        self.posts_failed = false;
        let (friend_uids, shared_media_by_uid) = shared_photos(reader);
        Some(WorkerCmd::FetchTimelineFeed { permit, friend_uids, shared_media_by_uid })
    }

    /// Ask for the photos of the account, unless they are on their way.
    pub fn request_photos(&mut self, reader: &Reader) -> Option<WorkerCmd> {
        let permit = self.permit(reader)?;
        if std::mem::replace(&mut self.loading_photos, true) {
            return None;
        }
        self.photos_failed = false;
        Some(WorkerCmd::FetchMySocialAvatars { permit, page: 1, count: PHOTOS })
    }

    /// Show a part of the page. Returns what has to be asked for.
    pub fn show_tab(&mut self, tab: FeedTab, reader: &Reader) -> Option<WorkerCmd> {
        self.tab = tab;
        (tab == FeedTab::Photos && self.photos.is_empty()).then(|| self.request_photos(reader)).flatten()
    }

    fn request_profile(&mut self, reader: &Reader) -> Option<WorkerCmd> {
        let permit = self.permit(reader)?;
        let target_uid = if self.target == "0" { reader.uin.to_owned() } else { self.target.clone() };
        Some(WorkerCmd::FetchSocialProfile { permit, target_uid })
    }

    /// Account whose posts are shown, or empty for everyone's.
    pub fn target(&self) -> &str {
        &self.target
    }

    fn known(&self, uid: &str) -> Option<&SocialUserProfile> {
        self.friends.iter().find(|friend| clean_feed_uid(&friend.uid) == uid)
    }

    pub fn show_everyone(&mut self) {
        self.target.clear();
        self.profile = None;
        self.profile_failed = false;
    }

    /// Show the page with the profile and the posts of `uid`, both read anew.
    pub fn show_profile(&mut self, uid: &str, reader: &Reader) -> Vec<WorkerCmd> {
        self.tab = FeedTab::Posts;
        self.target = clean_feed_uid(uid);
        self.profile = self.known(&self.target).cloned();
        self.profile_failed = false;
        [self.request_posts(reader), self.request_profile(reader)].into_iter().flatten().collect()
    }

    /// The same for a person who is called `name` until the profile came.
    pub fn show_person(&mut self, uid: &str, name: &str, avatar: &str, reader: &Reader) -> Vec<WorkerCmd> {
        let asked = self.show_profile(uid, reader);
        if self.profile.is_none() {
            self.profile = Some(self.unread_profile(name, avatar));
        }
        asked
    }

    /// The profile of the chosen person as far as other places tell it.
    fn unread_profile(&self, name: &str, avatar: &str) -> SocialUserProfile {
        SocialUserProfile {
            uid: self.target.clone(),
            username: String::new(),
            display_name: name.to_owned(),
            zalo_name: String::new(),
            avatar_url: avatar.to_owned(),
            cover_url: String::new(),
            gender: 0,
            sdob: String::new(),
            status: String::new(),
            is_friend: true,
            last_action_time: None,
        }
    }

    /// Show the posts of a person on the page, who is shown there as `name` with `avatar`.
    pub fn pick(&mut self, uid: &str, name: &str, avatar: &str, reader: &Reader) -> Option<WorkerCmd> {
        self.target = clean_feed_uid(uid);
        self.profile_failed = false;
        let known = self.known(&self.target).cloned();
        let is_known = known.is_some();
        let mut profile = known.unwrap_or_else(|| self.unread_profile(name, avatar));
        if is_placeholder_author_name(&profile.display_name, &profile.uid) {
            profile.display_name = name.to_owned();
        }
        if profile.avatar_url.trim().is_empty() {
            profile.avatar_url = avatar.to_owned();
        }
        self.profile = Some(profile);
        if is_known {
            return None;
        }
        self.request_profile(reader)
    }

    /// The profile of `uid` came. It is dropped when somebody else is shown by now.
    pub fn profile_came(
        &mut self,
        permit: &FeedPermit,
        uid: &str,
        came: Result<SocialUserProfile, String>,
        reader: &Reader,
    ) {
        let uid = clean_feed_uid(uid);
        let wanted = uid == self.target || (self.target == "0" && uid == clean_feed_uid(reader.uin));
        if self.target.is_empty() || !wanted || !self.accepts(permit, reader) {
            return;
        }
        let Ok(mut profile) = came else {
            self.profile_failed = true;
            return;
        };
        if let Some(before) = &self.profile {
            if is_placeholder_author_name(&profile.display_name, &profile.uid) {
                profile.display_name.clone_from(&before.display_name);
            }
        }
        self.profile_failed = false;
        self.profile = Some(profile);
    }

    pub fn photos_came(&mut self, permit: &FeedPermit, came: Result<Vec<FeedMedia>, String>, reader: &Reader) {
        if !self.accepts(permit, reader) {
            return;
        }
        self.loading_photos = false;
        self.photos_failed = came.is_err();
        if let Ok(photos) = came {
            self.photos = photos;
        }
    }

    pub fn posts_came(
        &mut self,
        permit: &FeedPermit,
        came: Result<(Vec<SocialUserProfile>, Vec<FeedItem>), String>,
        reader: &Reader,
    ) {
        if !self.accepts(permit, reader) {
            return;
        }
        self.loading_posts = false;
        self.posts_failed = came.is_err();
        if let Ok((friends, items)) = came {
            self.friends = friends;
            self.items = items;
        }
    }

    /// `command` cannot be sent: there is no connection to the account.
    pub fn unsent(&mut self, command: &WorkerCmd) {
        match command {
            WorkerCmd::FetchTimelineFeed { .. } => {
                self.loading_posts = false;
                self.posts_failed = true;
            }
            WorkerCmd::FetchMySocialAvatars { .. } => {
                self.loading_photos = false;
                self.photos_failed = true;
            }
            WorkerCmd::FetchSocialProfile { .. } => self.profile_failed = true,
            _ => {}
        }
    }

    /// Leave the person on screen when the conversation with them was hidden meanwhile.
    pub fn leave_hidden(&mut self, reader: &Reader) {
        if !self.target.is_empty() && reader.hidden_people().contains(&self.target) {
            self.show_everyone();
        }
    }

    /// How many friends and posts there are, whatever is searched for and whoever is chosen.
    pub fn counts(&self, reader: &Reader) -> (usize, usize) {
        let hidden = reader.hidden_people();
        let friends = self.friends.iter().filter(|friend| !hidden.contains(&clean_feed_uid(&friend.uid)));
        let posts = self.items.iter().filter(|item| !hidden.contains(&clean_feed_uid(&item.author.uid)));
        (friends.count(), posts.count())
    }

    /// The friends that match the search.
    pub fn friend_rows(&self, reader: &Reader) -> Vec<FriendRow> {
        let (query, hidden) = (Query::new(&self.query), reader.hidden_people());
        let rows = self.friends.iter().filter_map(|friend| {
            let (name, avatar) = self.profile_identity(friend, reader);
            let is_match = query.matches(&name) || query.matches(&friend.status);
            if !is_match || hidden.contains(&clean_feed_uid(&friend.uid)) {
                return None;
            }
            let status = friend.status.replace('\n', " ");
            let about = match (status.trim(), friend.sdob.as_str()) {
                ("", "") => "Xem tường cá nhân".to_owned(),
                ("", birthday) => format!("Sinh nhật: {birthday}"),
                (status, _) => status.to_owned(),
            };
            let selected = !self.target.is_empty() && clean_feed_uid(&friend.uid) == self.target;
            Some(FriendRow { uid: friend.uid.clone(), name, avatar, about, selected })
        });
        rows.collect()
    }

    /// The posts of the chosen person, or everyone's, that match the search.
    pub fn post_rows(&self, reader: &Reader) -> Vec<PostRow> {
        let (query, hidden) = (Query::new(&self.query), reader.hidden_people());
        let same_name = |name: &str| {
            let profile = self.profile.as_ref().filter(|profile| clean_feed_uid(&profile.uid) == self.target);
            profile.is_some_and(|profile| {
                [&profile.display_name, &profile.zalo_name]
                    .iter()
                    .any(|known| known.trim().eq_ignore_ascii_case(name.trim()))
            })
        };
        let rows = self.items.iter().enumerate().filter_map(|(index, item)| {
            let uid = clean_feed_uid(&item.author.uid);
            let author = &item.author;
            let (name, avatar) = self.identity(&uid, [&author.display_name, ""], &author.avatar_url, reader);
            if hidden.contains(&uid) {
                return None;
            }
            if !self.target.is_empty() && uid != self.target && !same_name(&name) {
                return None;
            }
            if !query.matches(&name) && !query.matches(&item.content) {
                return None;
            }
            let date = shared_date(item, &uid, reader.threads);
            Some(PostRow { index, uid, name, avatar, date })
        });
        rows.collect()
    }

    /// What to say when there are posts but none of them is shown.
    pub fn nothing_shown(&self) -> &'static str {
        if self.query.trim().is_empty() {
            "Người dùng này chưa có bài viết nào trên Nhật ký"
        } else {
            "Không có bài viết nào khớp với từ khóa"
        }
    }

    /// Name and picture of a person in the feed.
    pub fn profile_identity(&self, profile: &SocialUserProfile, reader: &Reader) -> (String, String) {
        let names = [profile.display_name.as_str(), profile.zalo_name.as_str()];
        self.identity(&profile.uid, names, &profile.avatar_url, reader)
    }

    /// Name and picture of the person `uid`, whom the server calls one of `names`. Where it does
    /// not know them, they come from the other profiles, the conversations and the groups.
    fn identity(&self, uid: &str, names: [&str; 2], avatar: &str, reader: &Reader) -> (String, String) {
        let uid = clean_feed_uid(uid);
        let mut best = Identity { uid: &uid, name: String::new(), avatar: String::new() };
        names.into_iter().for_each(|name| best.take_name(name));
        best.take_avatar(avatar);
        let own_uin = clean_feed_uid(reader.uin);
        if uid == "0" || (!own_uin.is_empty() && uid == own_uin) {
            if !is_placeholder_author_name(reader.name, &own_uin) {
                best.take_name(reader.name);
            }
            best.take_avatar(reader.avatar.unwrap_or_default());
        }
        if !uid.is_empty() && !best.is_full() {
            if let Some(known) = self.known(&uid) {
                [&known.display_name, &known.zalo_name, &known.username].iter().for_each(|name| best.take_name(name));
                best.take_avatar(&known.avatar_url);
            }
        }
        if !uid.is_empty() && !best.is_full() {
            if let Some(thread) = reader.threads.iter().find(|t| !t.is_group && clean_feed_uid(&t.id) == uid) {
                if !thread.name.contains("Cloud của tôi") {
                    best.take_name(&thread.name);
                }
                best.take_avatar(thread.avatar.as_deref().unwrap_or_default());
            }
        }
        if !uid.is_empty() && !best.is_full() {
            let in_threads = reader.threads.iter().flat_map(|thread| thread.presentation.members.iter());
            let members = reader.members.values().flatten().chain(in_threads);
            for member in members.filter(|member| clean_feed_uid(&member.id) == uid) {
                best.take_name(&member.name);
                best.take_avatar(member.avatar.as_deref().unwrap_or_default());
                if best.is_full() {
                    break;
                }
            }
        }
        if best.name.is_empty() {
            best.name = "Người dùng Zalo".to_owned();
        }
        (best.name, best.avatar)
    }

    /// The request for the posts of the entered accounts, as hexadecimal bytes.
    pub fn packet_hex(&self) -> String {
        let id = |text: &str| text.trim().parse::<u64>().unwrap_or(0);
        let payload =
            packet::build_get_feed_payload(id(&self.packet_owner), id(&self.packet_viewer), 0, 1, PACKET_COUNT);
        let bytes = packet::build_request_packet(packet::CMD_FEED_TIMELINE, packet::SUBCMD_GET_FEED, &payload);
        bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ")
    }
}

/// Text above the posts of a chosen person.
pub fn profile_details(profile: &SocialUserProfile) -> String {
    let birthday = if profile.sdob.is_empty() { "Ẩn" } else { &profile.sdob };
    format!("UID: {}  ·  Ngày sinh: {birthday}", profile.uid)
}

/// Address of the picture above a profile, if it has one.
pub fn cover(profile: &SocialUserProfile) -> Option<&str> {
    Some(profile.cover_url.as_str()).filter(|url| !url.is_empty() && !url.ends_with("/default"))
}

struct Query {
    lower: String,
    folded: String,
}

impl Query {
    fn new(typed: &str) -> Self {
        let lower = typed.trim().to_lowercase();
        Self { folded: fold_vn_search(&lower), lower }
    }

    fn matches(&self, text: &str) -> bool {
        matches_vn_query(text, &self.lower, &self.folded)
    }
}

/// Name and picture found so far for a person; the first usable ones are kept.
struct Identity<'a> {
    uid: &'a str,
    name: String,
    avatar: String,
}

impl Identity<'_> {
    fn is_full(&self) -> bool {
        !self.name.is_empty() && !self.avatar.is_empty()
    }

    fn take_name(&mut self, name: &str) {
        if self.name.is_empty() && !is_placeholder_author_name(name, self.uid) {
            name.trim().clone_into(&mut self.name);
        }
    }

    fn take_avatar(&mut self, url: &str) {
        if self.avatar.is_empty() && is_usable_avatar(url) {
            self.avatar = normalize_social_media_url(url);
        }
    }
}

fn is_usable_avatar(url: &str) -> bool {
    let trimmed = url.trim();
    !trimmed.is_empty()
        && !trimmed.ends_with("/default")
        && !trimmed.contains("default_avatar")
        && !trimmed.contains("avatar_default")
        && (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
}

/// Date of a post. One made of photos from a conversation takes that of its newest message.
fn shared_date(item: &FeedItem, uid: &str, threads: &[Thread]) -> String {
    let newest = || {
        let thread = threads.iter().find(|thread| !thread.is_group && clean_feed_uid(&thread.id) == uid)?;
        let times = item.media_list.iter().filter_map(|media| {
            let message = thread.messages.iter().find(|message| message.id == media.photo_id)?;
            Some(crate::clock::normalize_ts_ms(message.ts))
        });
        times.max().filter(|time| *time > 0).map(format_vn_timestamp_ms).filter(|date| !date.is_empty())
    };
    let is_shared = item.feed_id.starts_with(SHARED);
    is_shared.then(newest).flatten().unwrap_or_else(|| item.date_str.clone())
}

/// The friends to ask about, and the newest photos each of them sent, which are shown as posts.
fn shared_photos(reader: &Reader) -> (Vec<String>, HashMap<String, Vec<FeedMedia>>) {
    let mut friend_uids = Vec::new();
    let mut shared_media_by_uid: HashMap<String, Vec<FeedMedia>> = HashMap::new();
    let clean_my_uin = clean_feed_uid(reader.uin);
    for t in reader.threads {
        let tid = clean_feed_uid(&t.id);
        let looks_like_group = tid.starts_with("group_")
            || (tid.starts_with('g') && tid.len() > 1 && tid[1..].chars().all(|c| c.is_ascii_digit()));
        if t.is_group
            || tid.is_empty()
            || tid == "0"
            || (!clean_my_uin.is_empty() && tid == clean_my_uin)
            || looks_like_group
            || t.name.contains("Cloud của tôi")
            || reader.hides(t)
        {
            continue;
        }
        friend_uids.push(tid.clone());
        let mut photos = Vec::new();
        for m in t.messages.iter().rev() {
            if m.is_outgoing || m.kind == MessageKind::Delete || m.sender.trim() == "Tôi" || m.sender.trim() == "Zalo"
            {
                continue;
            }
            let trimmed_text = m.text.trim();
            if trimmed_text == "[Tin nhắn đã thu hồi]" || trimmed_text.starts_with("[Đã thu hồi]") {
                continue;
            }
            let wire_sender = m
                .wire_ref
                .sender
                .as_ref()
                .and_then(|v| {
                    v.as_str()
                        .map(clean_feed_uid)
                        .or_else(|| v.as_u64().map(|n| n.to_string()))
                        .or_else(|| v.as_i64().map(|n| n.to_string()))
                })
                .unwrap_or_default();
            if wire_sender == "0" || (!clean_my_uin.is_empty() && wire_sender == clean_my_uin) {
                continue;
            }
            let is_photo = m.link_src.as_deref() == Some("Hình ảnh Zalo")
                || trimmed_text == "[Hình ảnh]"
                || trimmed_text.starts_with("[Hình ảnh] ");
            if !is_photo {
                continue;
            }
            if let Some(thumb) = m.link_thumb.as_deref().or(m.link_url.as_deref()).filter(|u| !u.is_empty()) {
                let full = m.link_url.as_deref().unwrap_or(thumb).to_string();
                photos.push(FeedMedia {
                    photo_id: m.id.clone(),
                    media_type: "image".to_string(),
                    url: full,
                    thumbnail: thumb.to_string(),
                    width: 0,
                    height: 0,
                });
                if photos.len() >= 6 {
                    break;
                }
            }
        }
        if !photos.is_empty() {
            shared_media_by_uid.insert(tid, photos);
        }
    }
    (friend_uids, shared_media_by_uid)
}
