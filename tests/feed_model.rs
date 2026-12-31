//! What the feed page asks for and which answers it takes, for both interfaces.

use std::collections::{HashMap, HashSet};

use zalo_rust::app_core::feed_lifecycle::FeedPermit;
use zalo_rust::app_core::model::feed::{Feed, FeedTab, Reader};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::chat::{ChatMessage, SidebarMember, Thread};
use zalo_rust::feed::{FeedItem, SocialUserProfile};
use zalo_rust::ui_core::feed::{photo_columns, photo_tile, single_photo_size, PHOTO_GAP};

const UIN: &str = "1000";

#[derive(Default)]
struct World {
    settings: AppSettings,
    unlocked: HashSet<String>,
    threads: Vec<Thread>,
    members: HashMap<String, Vec<SidebarMember>>,
}

impl World {
    fn reader(&self) -> Reader<'_> {
        Reader {
            uin: UIN,
            epoch: 1,
            settings: &self.settings,
            unlocked: &self.unlocked,
            name: "Tôi",
            avatar: None,
            threads: &self.threads,
            members: &self.members,
        }
    }
}

fn person(uid: &str, name: &str) -> SocialUserProfile {
    SocialUserProfile::from_json(uid, &serde_json::json!({ "displayName": name })).expect("a profile")
}

fn post(id: &str, uid: &str, name: &str, content: &str) -> FeedItem {
    let author = serde_json::json!({ "uid": uid, "display_name": name, "avatar_url": "" });
    let reaction = serde_json::json!({ "like_count": 0, "comment_count": 0, "is_liked": false, "top_reactions": [] });
    serde_json::from_value(serde_json::json!({
        "feed_id": id, "author": author, "date_str": "", "content": content, "status_badge": null,
        "media_list": [], "reaction": reaction, "comments": [], "timestamp_ms": 0,
    }))
    .expect("a post")
}

fn permit(command: Option<WorkerCmd>) -> FeedPermit {
    match command {
        Some(WorkerCmd::FetchTimelineFeed { permit, .. })
        | Some(WorkerCmd::FetchSocialProfile { permit, .. })
        | Some(WorkerCmd::FetchMySocialAvatars { permit, .. }) => permit,
        _ => panic!("nothing was asked for"),
    }
}

fn names(feed: &Feed, world: &World) -> Vec<String> {
    feed.post_rows(&world.reader()).into_iter().map(|row| row.name).collect()
}

fn filled(world: &World) -> (Feed, FeedPermit) {
    let mut feed = Feed::default();
    let permit = permit(feed.request_posts(&world.reader()));
    let posts = vec![post("1", "501", "Hạnh", "Đi cà phê"), post("2", "502", "Bình", "Ở nhà")];
    feed.posts_came(&permit, Ok((vec![person("501", "Hạnh"), person("502", "Bình")], posts)), &world.reader());
    (feed, permit)
}

#[test]
fn nothing_is_asked_for_while_the_feed_is_off() {
    let settings = serde_json::from_value(serde_json::json!({ "feed_enabled_by_uin": { UIN: false } })).unwrap();
    let world = World { settings, ..World::default() };
    let mut feed = Feed::default();
    assert!(feed.request_posts(&world.reader()).is_none());
    assert!(feed.show_tab(FeedTab::Photos, &world.reader()).is_none());
    assert!(feed.show_profile("501", &world.reader()).is_empty());
    assert!(!feed.loading_posts && !feed.loading_photos);
}

#[test]
fn posts_are_asked_for_once_and_again_after_a_failure() {
    let world = World::default();
    let mut feed = Feed::default();
    let first = permit(feed.request_posts(&world.reader()));
    assert!(feed.request_posts(&world.reader()).is_none(), "they are on their way");
    feed.posts_came(&first, Err("mạng".into()), &world.reader());
    assert!(feed.posts_failed && !feed.loading_posts);
    assert!(feed.request_posts(&world.reader()).is_some());
    assert!(!feed.posts_failed);
}

/// Answers for another account turn never come, so they must not keep the page waiting.
#[test]
fn another_account_turn_asks_anew_and_drops_late_answers() {
    let world = World::default();
    let mut feed = Feed::default();
    let old = permit(feed.request_posts(&world.reader()));
    let later = Reader { epoch: 2, ..world.reader() };
    assert!(feed.request_posts(&later).is_some());
    feed.posts_came(&old, Ok((vec![person("501", "Hạnh")], Vec::new())), &later);
    assert!(feed.friends.is_empty() && feed.loading_posts);
}

#[test]
fn a_dropped_page_cancels_its_requests() {
    let world = World::default();
    let (feed, permit) = filled(&world);
    assert!(!permit.is_cancelled());
    drop(feed);
    assert!(permit.is_cancelled());
}

#[test]
fn a_person_the_page_does_not_know_is_named_until_the_profile_came() {
    let world = World::default();
    let (mut feed, permit) = filled(&world);
    let shown = |feed: &Feed| feed.profile.as_ref().map(|p| (p.display_name.clone(), p.avatar_url.clone())).unwrap();
    assert_eq!(feed.show_person("900", "Hoà", "https://a", &world.reader()).len(), 2);
    assert_eq!(shown(&feed), ("Hoà".to_owned(), "https://a".to_owned()));
    feed.profile_came(&permit, "900", Ok(person("900", "Hoà Trần")), &world.reader());
    assert_eq!(shown(&feed).0, "Hoà Trần");
    feed.show_person("501", "Tên trên danh thiếp", "", &world.reader());
    assert_eq!(shown(&feed).0, "Hạnh", "a friend keeps the known name");
}

#[test]
fn a_profile_is_shown_only_for_the_person_on_screen() {
    let world = World::default();
    let (mut feed, permit) = filled(&world);
    assert_eq!(feed.show_profile("900", &world.reader()).len(), 2);
    assert!(feed.profile.is_none(), "nobody else is shown meanwhile");
    assert!(!feed.show_profile("901", &world.reader()).is_empty());
    feed.profile_came(&permit, "900", Ok(person("900", "Người trước")), &world.reader());
    assert!(feed.profile.is_none());
    feed.profile_came(&permit, "901", Err("mạng".into()), &world.reader());
    assert!(feed.profile_failed);
    feed.profile_came(&permit, "901", Ok(person("901", "Người này")), &world.reader());
    assert_eq!(feed.profile.as_ref().map(|p| p.display_name.as_str()), Some("Người này"));
    feed.show_everyone();
    feed.profile_came(&permit, "901", Ok(person("901", "Người này")), &world.reader());
    assert!(feed.profile.is_none());
}

#[test]
fn a_picked_friend_narrows_the_posts() {
    let world = World::default();
    let (mut feed, _) = filled(&world);
    assert_eq!(names(&feed, &world), ["Hạnh", "Bình"]);
    assert!(feed.pick("502_0", "Bình", "", &world.reader()).is_none(), "the profile is known");
    assert_eq!(names(&feed, &world), ["Bình"]);
    let selected: Vec<bool> = feed.friend_rows(&world.reader()).iter().map(|row| row.selected).collect();
    assert_eq!(selected, [false, true]);
    assert!(feed.pick("777", "Lạ", "", &world.reader()).is_some(), "a stranger's profile is asked for");
    assert_eq!(feed.nothing_shown(), "Người dùng này chưa có bài viết nào trên Nhật ký");
}

#[test]
fn the_search_ignores_accents_and_says_when_nothing_matches() {
    let world = World::default();
    let (mut feed, _) = filled(&world);
    feed.query = "ca phe".into();
    assert_eq!(names(&feed, &world), ["Hạnh"]);
    feed.query = "binh".into();
    assert_eq!(names(&feed, &world), ["Bình"]);
    assert_eq!(feed.friend_rows(&world.reader()).len(), 1);
    feed.query = "không có".into();
    assert!(names(&feed, &world).is_empty());
    assert_eq!(feed.nothing_shown(), "Không có bài viết nào khớp với từ khóa");
}

#[test]
fn someone_behind_a_pin_stays_out_of_the_page() {
    let mut world = World::default();
    let photo = ChatMessage {
        id: "7".into(),
        kind: zalo_rust::message_model::MessageKind::Photo,
        text: "[Hình ảnh]".into(),
        link_url: Some("https://f1-zpc.zdn.vn/a/photo.jpg".into()),
        ts: 1_700_000_000_000,
        ..Default::default()
    };
    let mut thread = Thread { id: "501".into(), name: "Hạnh".into(), messages: vec![photo], ..Default::default() };
    thread.presentation.is_friend = Some(true);
    world.threads.push(thread);
    let shared = |world: &World| match Feed::default().request_posts(&world.reader()) {
        Some(WorkerCmd::FetchTimelineFeed { friend_uids, shared_media_by_uid, .. }) => {
            (friend_uids.contains(&"501".to_owned()), shared_media_by_uid.contains_key("501"))
        }
        _ => panic!("the posts are asked for"),
    };
    assert_eq!(shared(&world), (true, true));
    world.threads[0].presentation.hidden = true;
    assert!(!shared(&world).1, "photos of a hidden conversation");
    let (mut feed, _) = filled(&world);
    assert_eq!(feed.friend_rows(&world.reader()).len(), 1);
    assert_eq!(names(&feed, &world), ["Bình"]);
    assert_eq!(feed.counts(&world.reader()), (1, 1));
    world.unlocked.insert("501".into());
    assert!(shared(&world).1);
    assert_eq!(names(&feed, &world), ["Hạnh", "Bình"]);
    feed.pick("501", "Hạnh", "", &world.reader());
    feed.leave_hidden(&world.reader());
    assert!(feed.profile.is_some(), "the PIN was given");
    world.unlocked.clear();
    feed.leave_hidden(&world.reader());
    assert!(feed.profile.is_none() && feed.target().is_empty());
}

#[test]
fn requests_that_cannot_be_sent_count_as_failed() {
    let world = World::default();
    let mut feed = Feed::default();
    let mut commands = feed.show_profile("501", &world.reader());
    commands.extend(feed.show_tab(FeedTab::Photos, &world.reader()));
    assert_eq!(commands.len(), 3);
    commands.iter().for_each(|command| feed.unsent(command));
    assert!(feed.posts_failed && feed.photos_failed && feed.profile_failed);
    assert!(!feed.loading_posts && !feed.loading_photos);
}

#[test]
fn photos_fit_their_column() {
    let [width, height] = single_photo_size(Some([800.0, 400.0]), [0, 0], [400.0, 420.0]);
    assert!((width - 400.0).abs() < 0.5 && (height - 200.0).abs() < 0.5);
    for count in 2..=6 {
        let columns = photo_columns(count) as f32;
        let [tile, _] = photo_tile(count, 400.0);
        assert!(tile * columns + PHOTO_GAP * (columns - 1.0) <= 400.5, "{count} photos");
    }
}
