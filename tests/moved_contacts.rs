//! Names the user gave to people, and what goes along when Zalo lists a person under a new id.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use zalo_rust::app_core::model::composer::{self, Drafts, PendingAttachment, Waiting};
use zalo_rust::app_core::model::delivery::{Delivery, Merged, Reader};
use zalo_rust::app_core::model::moved_contacts::{follow, Held, Moved};
use zalo_rust::app_core::model::own_names;
use zalo_rust::app_core::model::planned::Planned;
use zalo_rust::app_core::model::saved::SavedBox;
use zalo_rust::app_core::model::stored_list::apply_settings;
use zalo_rust::app_core::model::thread_info::{Renaming, ThreadInfo};
use zalo_rust::app_core::model::thread_scripts::ThreadScripts;
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::chat::Thread;
use zalo_rust::contact_move::move_rows;
use zalo_rust::store::{MessageStore, SavedItem};
use zalo_rust::thread_draft::DraftChangeLog;

const UIN: &str = "1000000000001";

/// A friend as the contact list of the server has them.
fn friend(id: &str, name: &str, avatar: &str) -> Thread {
    let avatar = Some(format!("https://s120-ava-talk.zadn.vn/{avatar}-0123456789ab.jpg"));
    let mut thread = Thread { id: id.into(), name: name.into(), avatar, ..Thread::default() };
    thread.presentation.contact_name = true;
    thread
}

#[derive(Default)]
struct World {
    data: ThreadDataState,
    settings: AppSettings,
    unlocked: HashSet<String>,
    composer: composer::Composer<()>,
    drafts: Drafts,
    changes: DraftChangeLog,
    labels: HashMap<String, Vec<i64>>,
    planned: Planned,
    saved: SavedBox,
    scripts: ThreadScripts,
    info: ThreadInfo,
    shown: (String, usize),
}

impl World {
    /// "An" is open, "Bình" is not.
    fn new() -> Self {
        let threads = vec![friend("1", "An", "an"), friend("2", "Bình", "binh")];
        let data = ThreadDataState { threads, ..Default::default() };
        Self { data, shown: ("1".into(), 150), ..Self::default() }
    }

    fn merge(&mut self, updates: Vec<Thread>) -> Merged {
        let reader = Reader {
            uin: UIN,
            settings: &self.settings,
            unlocked_hidden: &self.unlocked,
            reading: false,
            parked: false,
            masked: false,
        };
        self.data.merge_batch(updates, Delivery::default(), &reader, &mut self.shown, &mut |_, _| false)
    }

    /// The contact list came again, as a frontend handles it.
    fn refresh(&mut self, updates: Vec<Thread>) -> Vec<Moved> {
        let merged = self.merge(updates);
        for moved in &merged.moved {
            let held = Held {
                data: &self.data,
                settings: &mut self.settings,
                unlocked: &mut self.unlocked,
                composer: &mut self.composer,
                drafts: &mut self.drafts,
                changes: &mut self.changes,
                labels: Some(&mut self.labels),
                planned: &mut self.planned,
                saved: &mut self.saved,
                scripts: &mut self.scripts,
                info: &mut self.info,
            };
            follow(moved, UIN, held);
        }
        own_names::learn(&mut self.settings, UIN, merged.zalo_names);
        merged.moved
    }

    fn name(&mut self, index: usize, name: &str) {
        own_names::give(&mut self.settings, UIN, &mut self.data.threads[index], name);
    }

    fn names(&self) -> Vec<&str> {
        self.data.threads.iter().map(|thread| thread.name.as_str()).collect()
    }
}

fn waiting(path: &str) -> Waiting<()> {
    let file = PendingAttachment { path: PathBuf::from(path), dims: None, thumb: None };
    Waiting { files: vec![file], voice: None }
}

fn moved(from: &str, to: &str, was_open: bool) -> Moved {
    Moved { from: from.into(), to: to.into(), was_open }
}

#[test]
fn the_name_the_user_gave_wins_until_it_is_taken_back() {
    let mut world = World::new();
    world.name(0, "Anh An");
    world.refresh(vec![friend("1", "An", "an"), friend("2", "Bình mới", "binh")]);
    assert_eq!(world.names(), ["Anh An", "Bình mới"], "only the one with an own name keeps it");

    world.refresh(vec![friend("1", "An (cơ quan)", "an")]);
    assert_eq!(world.names()[0], "Anh An");
    assert_eq!(own_names::zalo_name(&world.settings, UIN, "1"), Some("An (cơ quan)"), "the newest one is known");
    world.refresh(vec![friend("1", "Anh An", "an"), friend("1", "Người dùng 1", "an")]);
    assert_eq!(own_names::zalo_name(&world.settings, UIN, "1"), Some("An (cơ quan)"), "neither is a name from Zalo");
    world.name(0, "Sếp An");
    assert_eq!(own_names::zalo_name(&world.settings, UIN, "1"), Some("An (cơ quan)"));

    let told = own_names::take_back(&mut world.settings, UIN, &mut world.data.threads[0]);
    assert_eq!(told.as_deref(), Some("Đã dùng lại tên từ Zalo: An (cơ quan)"));
    assert_eq!(own_names::take_back(&mut world.settings, UIN, &mut world.data.threads[0]), None);
    world.refresh(vec![friend("1", "An 2", "an")]);
    assert_eq!(world.names()[0], "An 2", "names from Zalo are taken again");
}

#[test]
fn a_group_keeps_its_own_name_and_other_accounts_do_not_see_it() {
    let group = |name: &str| Thread { is_group: true, ..friend("7", name, "nhom") };
    let mut world = World::new();
    world.data.threads.push(group("Nhóm A"));
    world.name(2, "Lớp tôi");
    world.refresh(vec![group("Nhóm B")]);
    assert_eq!(world.names()[2], "Lớp tôi");
    assert_eq!(own_names::zalo_name(&world.settings, "2000000000002", "7"), None);

    let kept = serde_json::to_string(&world.settings).unwrap();
    let settings: AppSettings = serde_json::from_str(&kept).unwrap();
    let mut stored = vec![group("Nhóm B"), friend("1", "An", "an")];
    apply_settings(&mut stored, &settings, UIN, 0);
    assert_eq!((stored[0].name.as_str(), stored[1].name.as_str()), ("Lớp tôi", "An"));
    let mut other = vec![group("Nhóm B")];
    apply_settings(&mut other, &settings, "2000000000002", 0);
    assert_eq!(other[0].name, "Nhóm B");
}

#[test]
fn a_list_read_before_the_change_does_not_undo_it() {
    let mut world = World::new();
    world.name(0, "Anh An");
    world.name(0, "Sếp An");
    world.refresh(vec![friend("1", "Anh An", "an")]);
    assert_eq!(world.names()[0], "Sếp An");
    assert_eq!(own_names::zalo_name(&world.settings, UIN, "1"), Some("An"), "the earlier own name is not from Zalo");

    own_names::take_back(&mut world.settings, UIN, &mut world.data.threads[0]).unwrap();
    world.refresh(vec![friend("1", "Sếp An", "an")]);
    assert_eq!(world.names()[0], "An");
    world.name(0, "Chị An");
    assert_eq!(own_names::zalo_name(&world.settings, UIN, "1"), Some("An"), "a name can be given again");
}

#[test]
fn the_name_of_a_stranger_goes_on_following_zalo_once_taken_back() {
    let stranger = |name: &str| {
        let mut thread = friend("8", name, "la");
        thread.presentation.contact_name = false;
        thread
    };
    let mut world = World::new();
    world.data.threads.push(stranger("Khách"));
    world.name(2, "Người giao hàng");
    world.refresh(vec![stranger("Khách mới")]);
    assert_eq!(world.names()[2], "Người giao hàng");
    let told = own_names::take_back(&mut world.settings, UIN, &mut world.data.threads[2]);
    assert_eq!(told.as_deref(), Some("Đã dùng lại tên từ Zalo: Khách mới"));
    assert!(!world.data.threads[2].presentation.contact_name);
    world.refresh(vec![friend("8", "Khách quen", "la")]);
    assert_eq!(world.names()[2], "Khách quen");
}

#[test]
fn a_person_whose_id_changes_back_is_found_under_any_name() {
    for renamed in [true, false] {
        let mut world = World::new();
        world.name(1, "Thợ điện");
        world.refresh(vec![friend("22", "Bình", "binh")]);
        if renamed {
            world.name(1, "Thợ nước");
        } else {
            own_names::take_back(&mut world.settings, UIN, &mut world.data.threads[1]).unwrap();
        }
        assert_eq!(world.refresh(vec![friend("2", "Bình", "binh")]), [moved("22", "2", false)]);
        let name = if renamed { "Thợ nước" } else { "Bình" };
        assert_eq!(world.names(), ["An", name]);
        world.refresh(vec![friend("2", "Bình", "binh")]);
        assert_eq!(world.names(), ["An", name], "nor does the name of long ago come back");
        assert_eq!(world.data.id_now("22"), "2");
    }
}

#[test]
fn a_list_with_both_ids_keeps_both_conversations_with_what_is_theirs() {
    let mut world = World::new();
    world.drafts.keep("2", "nháp", "");
    assert!(world.refresh(vec![friend("2", "Bình", "binh"), friend("22", "Bình", "binh")]).is_empty());
    assert_eq!(world.data.threads.len(), 3);
    assert_eq!(world.drafts.of("2").0, "nháp");
}

#[test]
fn a_placeholder_is_no_name_to_go_back_to() {
    let mut world = World::new();
    world.data.threads[0].name = "Người dùng 1".into();
    world.name(0, "Thợ điện");
    assert_eq!(own_names::zalo_name(&world.settings, UIN, "1"), None);
    assert_eq!(own_names::take_back(&mut world.settings, UIN, &mut world.data.threads[0]), None);
    assert_eq!(world.names()[0], "Thợ điện");
}

#[test]
fn everything_kept_for_a_person_goes_along_to_a_new_id() {
    let mut world = World::new();
    world.settings = serde_json::from_value(serde_json::json!({
        "pinned_threads": ["2", "1"], "muted_threads": { "2": -1 }, "hidden_threads": ["2"],
        "chat_folders": [{ "name": "Việc", "labels": [], "only_direct": false, "only_groups": false,
            "only_unread": false, "thread_ids": ["2", "1"] }],
    }))
    .unwrap();
    world.name(1, "Bình thợ điện");
    world.unlocked.insert("2".into());
    world.drafts.keep("2", "đang soạn", "m5");
    world.composer.waiting.insert("2".into(), waiting("/a.png"));
    world.data.unread_counts.insert("2".into(), 3);
    world.labels.insert("2".into(), vec![4, 5]);
    world.labels.insert("22".into(), vec![5]);
    world.saved.items.push(SavedItem { thread_id: "2".into(), ..Default::default() });

    let went = world.refresh(vec![friend("1", "An", "an"), friend("22", "Bình", "binh")]);
    assert_eq!(went, [moved("2", "22", false)]);
    assert_eq!(world.data.threads.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["1", "22"]);
    assert_eq!(world.names(), ["An", "Bình thợ điện"], "found although the user gave another name");
    assert_eq!(world.drafts.of("22"), ("đang soạn".to_owned(), Some("m5".to_owned())));
    assert_eq!(world.drafts.of("2"), Default::default());
    assert!(world.composer.waits_in("22") && !world.composer.waits_in("2"));
    assert!(world.changes.changed_since("2", 0) && world.changes.changed_since("22", 0));
    assert_eq!(world.data.unread_counts, HashMap::from([("22".to_owned(), 3)]));
    assert_eq!(world.labels, HashMap::from([("22".to_owned(), vec![5, 4])]));
    assert_eq!(world.saved.items[0].thread_id, "22");
    let settings = serde_json::to_value(&world.settings).unwrap();
    assert_eq!(settings["pinned_threads"], serde_json::json!(["22", "1"]));
    assert_eq!(settings["muted_threads"], serde_json::json!({ "22": -1 }));
    assert_eq!(settings["chat_folders"][0]["thread_ids"], serde_json::json!(["22", "1"]));
    let hidden = &world.settings.hidden_threads;
    assert!(hidden.contains("22") && hidden.contains("2"), "messages under the old id stay hidden as well");
    assert!(world.unlocked.contains("22"));
    world.refresh(vec![friend("22", "Bình", "binh")]);
    assert_eq!(world.names()[1], "Bình thợ điện");
}

#[test]
fn the_box_of_the_open_conversation_stays_as_it_is() {
    let mut world = World::new();
    world.info.renaming = Some(Renaming { thread_id: "1".into(), text: "An ơi".into(), ..Default::default() });
    world.composer.input_message = "đang gõ".into();
    world.drafts.keep("1", "chữ cũ đã mở ra", "");
    world.composer.pending_attachments = waiting("/dang-mo.png").files;
    let went = world.refresh(vec![friend("11", "An", "an"), friend("2", "Bình", "binh")]);
    assert_eq!(went, [moved("1", "11", true)]);
    assert_eq!(world.data.selected().unwrap().id, "11");
    assert_eq!((world.data.id_now("1").as_str(), world.data.id_now("2").as_str()), ("11", "2"));
    assert_eq!(world.info.renaming.as_ref().map(|r| (r.thread_id.as_str(), r.text.as_str())), Some(("11", "An ơi")));
    assert_eq!(world.shown, ("11".to_owned(), 150), "the messages shown stay");
    assert_eq!(world.composer.input_message, "đang gõ");
    assert_eq!(world.composer.pending_attachments.len(), 1);
    world.composer.switch(&mut world.data, &mut world.drafts, "11", "2").unwrap();
    assert_eq!(world.drafts.of("11").0, "đang gõ");
    assert!(world.composer.waits_in("11") && world.drafts.of("1").0.is_empty());
}

#[test]
fn two_conversations_of_one_person_lose_nothing_when_they_become_one() {
    for (open, was_open) in [(0, true), (1, false)] {
        let mut world = World::new();
        world.data.threads = vec![friend("1", "An", "an"), friend("11", "An", "an")];
        world.data.selected_thread_index = open;
        world.composer.input_message = "đang gõ".into();
        let other = if was_open { "11" } else { "1" };
        world.drafts.keep(other, "nháp kia", "");
        world.composer.waiting.insert(other.into(), waiting("/kia.png"));
        let went = moved("1", "11", was_open);
        world.data.threads.remove(0);
        world.data.selected_thread_index = 0;
        let held = Held {
            data: &world.data,
            settings: &mut world.settings,
            unlocked: &mut world.unlocked,
            composer: &mut world.composer,
            drafts: &mut world.drafts,
            changes: &mut world.changes,
            labels: None,
            planned: &mut world.planned,
            saved: &mut world.saved,
            scripts: &mut world.scripts,
            info: &mut world.info,
        };
        follow(&went, UIN, held);
        assert_eq!(world.composer.input_message, "đang gõ\nnháp kia", "open: {was_open}");
        assert_eq!(world.composer.pending_attachments.len(), 1);
        assert!(world.composer.waiting.is_empty());
    }
}

#[test]
fn a_group_or_somebody_else_never_takes_over() {
    let mut world = World::new();
    world.drafts.keep("2", "riêng của Bình", "");
    assert!(world.refresh(vec![friend("22", "Bình", "khac"), friend("23", "Khác", "binh")]).is_empty());
    assert_eq!(world.drafts.of("2").0, "riêng của Bình");
    assert_eq!(world.data.threads.len(), 4);
}

#[test]
fn stored_rows_go_along_and_moving_again_changes_nothing() {
    let mut store = MessageStore::open(":memory:").unwrap();
    store.set_draft("2", "nháp cũ", "m5", 10).unwrap();
    store.set_draft("22", "nháp mới", "", 20).unwrap();
    store
        .conn
        .execute_batch(
            "INSERT INTO saved_items (msg_id, thread_id) VALUES ('m1', '2'), ('m2', '3');
             INSERT INTO message_reminders (thread_id, msg_id, due_at) VALUES ('2', 'm1', 99);
             INSERT INTO thread_scripts (thread_id, name) VALUES ('2', 'trả lời');
             INSERT INTO thread_data (thread_id, key, value_json) VALUES ('2', 'a', '1'), ('2', 'b', '2'), ('22', 'a', '9');
             INSERT INTO messages (msg_id, thread_id, text, ts) VALUES ('m1', '2', 'chào', 5);
             INSERT INTO scheduled_messages (thread_id, is_group, text, deliver_at, created_at, status)
                 VALUES ('2', 0, 'chờ', 1, 1, 'pending'), ('2', 0, 'đang gửi', 1, 1, 'sending'), ('2', 1, 'nhóm', 1, 1, 'pending');
             INSERT INTO shared_labels (id, account_id, name, name_key, color, position)
                 VALUES (4, '1000000000001', 'Khách', 'khách', 0, 0);
             INSERT INTO shared_label_links (account_id, target_kind, target_id, label_id)
                 VALUES ('1000000000001', 'thread', '2', 4), ('1000000000001', 'note', '2', 4);",
        )
        .unwrap();
    for _ in 0..2 {
        move_rows(&mut store.conn, UIN, "2", "22").unwrap();
        let draft = store.get_draft("22").unwrap();
        assert_eq!((draft.text.as_str(), draft.reply_ref.as_str(), draft.updated_at), ("nháp mới\nnháp cũ", "m5", 20));
        let rows = |sql: &str| -> Vec<String> {
            let mut read = store.conn.prepare(sql).unwrap();
            let rows = read.query_map([], |row| row.get::<_, String>(0)).unwrap();
            rows.map(|row| row.unwrap()).collect()
        };
        assert_eq!(rows("SELECT thread_id FROM saved_items ORDER BY msg_id"), ["22", "3"]);
        assert_eq!(rows("SELECT thread_id FROM message_reminders"), ["22"]);
        assert_eq!(rows("SELECT thread_id FROM thread_scripts"), ["22"]);
        assert_eq!(rows("SELECT thread_id || key || value_json FROM thread_data ORDER BY key"), ["22a9", "22b2"]);
        assert_eq!(rows("SELECT thread_id FROM scheduled_messages ORDER BY id"), ["22", "2", "2"]);
        assert_eq!(rows("SELECT target_kind || target_id FROM shared_label_links ORDER BY 1"), ["note2", "thread22"]);
        assert_eq!(rows("SELECT thread_id FROM messages"), ["2"], "messages keep the id they came with");
    }
    move_rows(&mut store.conn, UIN, "22", "22").unwrap();
    move_rows(&mut store.conn, UIN, "22", "").unwrap();
    assert!(store.get_draft("22").is_some());
}
