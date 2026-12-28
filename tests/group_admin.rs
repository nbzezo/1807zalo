//! Managing a group and finding shared groups: requests, answers and rules, with made-up payloads.

use serde_json::{json, Value};
use zalo_rust::app_core::model::group_admin::{
    self as model, member_acts, GroupDesk, GroupQuestion, MemberAct, Rosters,
};
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::chat::{SidebarMember, Thread};
use zalo_rust::group_admin::{
    picture_body, picture_file, read_link, read_people, GroupAct, GroupAdmin, Rank, Roster, Settings, Switch,
};

const IMEI: &str = "made-up-imei";

fn info() -> Value {
    json!({
        "creatorId": "1", "adminIds": ["2"], "name": "Kho hàng", "avt": "https://example.com/a.jpg", "totalMember": 3,
        "memVerList": ["1_0", "2_0", "3_5"],
        "setting": {"blockName": 1, "joinAppr": 0, "lockSendMsg": 1, "lockCreatePoll": 1, "signAdminMsg": 1},
    })
}

fn settings() -> Settings {
    GroupAdmin::of(&info()).settings.unwrap()
}

fn asked(act: GroupAct) -> (&'static str, bool, Value) {
    let ask = act.request("g700", IMEI).unwrap();
    (ask.path, ask.is_post, ask.body)
}

#[test]
fn each_change_has_its_request() {
    let of = |id: &str| json!({"grid": "700", "members": [id], "imei": IMEI});
    let bare = |id: &str| json!({"grid": "700", "members": [id]});
    let group = json!({"grid": "700", "imei": IMEI});
    let id = || "3".to_owned();
    assert_eq!(asked(GroupAct::Promote(id())), ("/api/group/admins/add", false, of("3")));
    assert_eq!(asked(GroupAct::Demote(id())), ("/api/group/admins/remove", false, of("3")));
    assert_eq!(asked(GroupAct::Remove(id())), ("/api/group/kickout", true, of("3")));
    assert_eq!(asked(GroupAct::Block(id())), ("/api/group/blockedmems/add", false, bare("3")));
    assert_eq!(asked(GroupAct::Unblock(id())), ("/api/group/blockedmems/remove", false, bare("3")));
    assert_eq!(asked(GroupAct::Disband), ("/api/group/disperse", true, group.clone()));
    assert_eq!(asked(GroupAct::NewLink), ("/api/group/link/new", false, group));
    assert_eq!(asked(GroupAct::EndLink), ("/api/group/link/disable", false, json!({"grid": "700"})));
    let owner = json!({"grid": "700", "newAdminId": "3", "imei": IMEI, "language": "vi"});
    assert_eq!(asked(GroupAct::GiveOwner(id())), ("/api/group/change-owner", false, owner));
    for (approve, code) in [(true, 1), (false, 0)] {
        let body = json!({"grid": "700", "members": ["3"], "isApprove": code});
        assert_eq!(asked(GroupAct::Review { id: id(), approve }), ("/api/group/pending-mems/review", false, body));
    }
    assert!(GroupAct::Disband.request("", IMEI).is_none(), "never without a group");
    assert!(GroupAct::Remove(" ".into()).request("700", IMEI).is_none(), "never without a person");
}

#[test]
fn one_setting_changes_and_the_others_go_back_as_they_were() {
    let (path, is_post, body) = asked(GroupAct::Set { switch: Switch::Approval, on: true, now: settings() });
    assert_eq!((path, is_post), ("/api/group/setting/update", false));
    let now = json!({
        "blockName": 1, "signAdminMsg": 1, "setTopicOnly": 0, "enableMsgHistory": 0, "joinAppr": 1,
        "lockCreatePost": 0, "lockCreatePoll": 1, "lockSendMsg": 1, "lockViewMember": 0, "bannFeature": 0,
        "dirtyMedia": 0, "banDuration": 0, "blocked_members": [], "grid": "700", "imei": IMEI,
    });
    assert_eq!(body, now);
}

#[test]
fn a_person_can_be_refused_in_an_answer_that_says_ok() {
    let remove = GroupAct::Remove("3".into());
    assert!(!remove.is_refused(&json!({"data": {"errorMembers": []}})));
    assert!(remove.is_refused(&json!({"data": {"errorMembers": ["3"]}})));
    assert!(remove.is_refused(&json!({"error_data": {"166": ["3"]}})));
    let review = |approve| GroupAct::Review { id: "3".into(), approve };
    assert!(!review(true).is_refused(&json!({"data": {"3": 0}})));
    assert!(!review(true).is_refused(&json!({"data": {"3": 178}})), "is in the group already");
    assert!(review(false).is_refused(&json!({"data": {"3": 178}})));
    assert!(review(true).is_refused(&json!({"3": 166})));
}

#[test]
fn the_state_of_a_group_is_read() {
    let group = GroupAdmin::of(&info());
    let ranks = ["1", "2", "3", ""].map(|id| group.rank(id));
    assert_eq!(ranks, [Rank::Owner, Rank::Deputy, Rank::Member, Rank::Member]);
    assert_eq!(group.avatar.as_deref(), Some("https://example.com/a.jpg"));
    let on = Switch::ALL.map(|switch| settings().is_on(switch));
    assert_eq!(on, [false, true, true, false, false]);
    assert!(GroupAdmin::of(&json!({"creatorId": ""})).rank("") == Rank::Member, "nobody owns it");

    assert_eq!(read_link(&json!({"data": {"link": "https://zalo.me/g/abc", "enabled": 1}})), "https://zalo.me/g/abc");
    assert_eq!(read_link(&json!({"link": "https://zalo.me/g/abc", "enabled": 0})), "");
    let waiting = read_people(&json!({"data": {"users": [{"uid": "5", "dpn": "Hà"}, {"dpn": "?"}]}}), "users");
    assert_eq!(waiting.iter().map(|p| (p.id.as_str(), p.name.as_str())).collect::<Vec<_>>(), [("5", "Hà")]);
    let blocked = json!({"blocked_members": [{"id": "6", "dName": "", "zaloName": "Vy", "avatar": "u"}]});
    let blocked = read_people(&blocked, "blocked_members");
    assert_eq!((blocked[0].name.as_str(), blocked[0].avatar.as_deref()), ("Vy", Some("u")));
}

#[test]
fn a_picture_is_made_small_and_sent_with_its_size() {
    let path = std::env::temp_dir().join(format!("group-picture-{}.png", std::process::id()));
    image::RgbaImage::from_pixel(1920, 1080, image::Rgba([9, 99, 199, 255])).save(&path).unwrap();
    let (jpeg, size) = picture_file(&path).unwrap();
    std::fs::write(&path, "not a picture").unwrap();
    assert!(picture_file(&path).is_err());
    std::fs::remove_file(&path).unwrap();
    assert_eq!(size, (960, 540));
    assert_eq!(image::guess_format(&jpeg).unwrap(), image::ImageFormat::Jpeg);
    let body = picture_body("700", IMEI, size, "09:30 28/12/2026").unwrap();
    assert_eq!(body["clientId"], "g70009:30 28/12/2026");
    assert_eq!(
        (&body["originWidth"], &body["originHeight"], &body["avatarSize"]),
        (&json!(960), &json!(540), &json!(120))
    );
    assert!(picture_body("", IMEI, size, "").is_none());
}

fn member(role: &str) -> SidebarMember {
    SidebarMember { id: "3".into(), name: "Lâm".into(), role: role.into(), ..Default::default() }
}

#[test]
fn the_menu_offers_only_what_the_user_may_do() {
    use MemberAct::{Block, Demote, GiveOwner, Promote, Remove};
    assert_eq!(member_acts(Rank::Owner, &member("member")), [Promote, GiveOwner, Remove, Block]);
    assert_eq!(member_acts(Rank::Owner, &member("admin")), [Demote, GiveOwner, Remove, Block]);
    assert_eq!(member_acts(Rank::Deputy, &member("member")), [Remove, Block]);
    for (own, role) in [(Rank::Deputy, "admin"), (Rank::Deputy, "creator"), (Rank::Member, "member")] {
        assert!(member_acts(own, &member(role)).is_empty(), "{own:?} {role}");
    }
}

#[test]
fn what_is_hard_to_take_back_is_asked_first() {
    let before = |act| GroupQuestion::before(&act, "700", "Kho hàng", "Lâm", 21);
    let id = || "3".to_owned();
    for act in [GroupAct::Remove(id()), GroupAct::Block(id()), GroupAct::GiveOwner(id())] {
        let asked = before(act).unwrap();
        assert!(asked.about.contains("Lâm") && asked.about.contains("Kho hàng") && asked.is_ready(""));
    }
    assert!(before(GroupAct::Promote(id())).is_none() && before(GroupAct::NewLink).is_none());
    assert_eq!(GroupQuestion::before_new_link("700").act, GroupAct::NewLink);

    let asked = before(GroupAct::Disband).unwrap();
    assert_eq!(asked.about, "Cả 21 thành viên sẽ mất nhóm “Kho hàng”. Việc này không hoàn tác được.");
    assert!(!asked.is_ready("") && !asked.is_ready("Kho") && !asked.is_ready("kho hàng"));
    assert!(asked.is_ready("Kho hàng") && asked.is_ready(" Kho  ha\u{300}ng "), "however the accents are typed");
}

#[test]
fn a_change_is_asked_once_and_shows_at_once() {
    let mut desk = GroupDesk::default();
    assert!(desk.start_reading("700") && !desk.start_reading("700"));
    assert_eq!(desk.read("700", Ok(GroupAdmin::of(&info()))), None);
    let set = |switch, on| GroupAct::Set { switch, on, now: settings() };
    let act = set(Switch::Approval, true);
    assert!(!desk.shows_on("700", Switch::Approval));
    desk.asked("700", act.clone());
    assert!(desk.shows_on("700", Switch::Approval));
    assert!(!desk.can_ask("700", &set(Switch::HideMembers, true)), "all settings go at once");
    assert!(desk.can_ask("701", &act) && desk.can_ask("700", &GroupAct::NewLink));
    desk.answered("700", &act, false);
    assert!(!desk.shows_on("700", Switch::Approval), "Zalo refused");

    desk.asked("700", act.clone());
    desk.answered("700", &act, true);
    assert!(desk.shows_on("700", Switch::Approval));
    let told = desk.read("700", Ok(GroupAdmin::of(&info())));
    assert_eq!(told.as_deref(), Some(model::NOT_TAKEN), "it did not stay");
    assert_eq!(desk.read("700", Ok(GroupAdmin::of(&info()))), None, "told once");

    let person = |approve| GroupAct::Review { id: "5".into(), approve };
    desk.asked("700", person(true));
    assert!(!desk.can_ask("700", &person(false)));
    assert!(desk.read("700", Err("mất mạng".into())).is_some_and(|told| told.contains("mất mạng")));
    assert!(desk.could_not_read("700") && desk.get("700").is_some(), "what was known stays");
    desk.forget("700");
    assert!(desk.get("700").is_none() && desk.can_ask("700", &person(false)));
}

#[test]
fn shared_groups_are_found_by_who_is_in_them() {
    let group = |id: &str| Thread { id: id.into(), is_group: true, ..Default::default() };
    let threads = vec![group("700"), group("701"), Thread { id: "3".into(), ..Default::default() }];
    let data = ThreadDataState { threads, ..Default::default() };
    let mut rosters = Rosters::default();
    assert_eq!(rosters.wanted(&data, 1_000), Some(vec!["700".to_owned(), "701".to_owned()]));
    assert_eq!(rosters.wanted(&data, 1_001), None, "it is on its way");
    let other = json!({"creatorId": "9", "name": "Khác", "memVerList": ["9_0"]});
    rosters.came(Ok(vec![Roster::of("700", &info()), Roster::of("701", &other)]));
    let shared = |rosters: &Rosters, id: &str| -> Vec<(String, usize)> {
        rosters.shared_with(id, |_| false).iter().map(|group| (group.name.clone(), group.members)).collect()
    };
    assert_eq!(shared(&rosters, "3"), [("Kho hàng".to_owned(), 3)]);
    assert!(shared(&rosters, "4").is_empty() && shared(&rosters, "").is_empty());
    assert!(rosters.shared_with("3", |id| id == "700").is_empty(), "a hidden one is not told of");
    assert_eq!(rosters.wanted(&data, 1_300), None);
    assert!(rosters.wanted(&data, 1_700).is_some(), "it got old");
    rosters.came(Err("mất mạng".into()));
    assert!(rosters.failed && !shared(&rosters, "3").is_empty());
    rosters.outdated();
    assert!(rosters.wanted(&data, 1_701).is_some());
}
