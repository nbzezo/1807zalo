//! The state of "Kho" that both frontends share: when it is read, what an answer of the store
//! changes, and what the folder dialogs ask.

use zalo_rust::app_core::cloud_items::{CloudItem, CloudLibraryEvent, ItemKind};
use zalo_rust::app_core::model::cloud_library::{
    collect_items, is_own_cloud, is_shown, CloudLibrary, FolderChange, Follow, Line, NameTarget, Scope, Told,
};
use zalo_rust::app_core::model::threads::QuoteJump;
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::chat::ChatMessage;
use zalo_rust::cloud_library::{CloudFolders, FolderState, ItemRef, DUPLICATE_NAME};
use zalo_rust::store::MessageStore;

const ME: &str = "111";
const CLOUD: &str = "555";
const DAY: i64 = 86_400_000;

fn item(id: &str) -> ItemRef {
    ItemRef::new(id, "")
}

/// Texts with the ids "1", "2" and so on, one more each day.
fn items(count: i64) -> Vec<CloudItem> {
    let text = |day: i64| ChatMessage {
        id: day.to_string(),
        text: format!("Ghi chú {day}"),
        ts: 1_760_000_000_000 + day * DAY,
        is_outgoing: true,
        ..Default::default()
    };
    collect_items(&(1..=count).map(text).collect::<Vec<_>>(), &[])
}

/// A library that shows `items(count)`.
fn loaded(count: i64, folders: FolderState) -> CloudLibrary {
    let mut library = CloudLibrary::default();
    assert_eq!(library.follow(CLOUD, 1, 0.0), Follow::Read);
    assert_eq!(library.came(CloudLibraryEvent::Loaded(Ok((items(count), folders)))), Told::Nothing);
    library
}

/// Do `change` in `store` and hand the answer to `library`.
fn apply(library: &mut CloudLibrary, store: &MessageStore, change: &FolderChange) -> Told {
    let folders = CloudFolders::new(&store.conn, ME).unwrap();
    let result = change.run(&folders).and_then(|()| folders.state());
    let result = result.map(|state| (state, change.told.clone())).map_err(|e| e.to_string());
    library.came(CloudLibraryEvent::Changed { result })
}

fn create(library: &mut CloudLibrary, store: &MessageStore, name: &str, with: Vec<ItemRef>) -> Told {
    library.ask_name(NameTarget::New(with));
    library.name_dialog.as_mut().unwrap().text = name.into();
    let change = library.save_name().unwrap();
    apply(library, store, &change)
}

#[test]
fn messages_are_read_when_they_change_and_once_more_when_saved() {
    let mut library = CloudLibrary::default();
    assert_eq!(library.follow(CLOUD, 1, 0.0), Follow::Read);
    assert_eq!(library.follow(CLOUD, 2, 0.1), Follow::Rest, "one read at a time");
    library.came(CloudLibraryEvent::Loaded(Ok((items(1), FolderState::default()))));
    assert_eq!(library.follow(CLOUD, 2, 0.5), Follow::Read, "it changed meanwhile");
    library.came(CloudLibraryEvent::Loaded(Ok((items(2), FolderState::default()))));
    assert!(matches!(library.follow(CLOUD, 2, 1.5), Follow::LookAfter(wait) if (wait - 1.0).abs() < 1e-6));
    assert_eq!(library.follow(CLOUD, 2, 2.6), Follow::Read);
    library.came(CloudLibraryEvent::Loaded(Ok((items(2), FolderState::default()))));
    assert_eq!(library.follow(CLOUD, 2, 9.0), Follow::Rest);
    library.outdated();
    assert_eq!(library.follow(CLOUD, 2, 9.0), Follow::Read, "an import changed the store alone");
}

#[test]
fn a_failed_read_is_tried_again_only_when_asked() {
    let mut library = CloudLibrary::default();
    library.follow(CLOUD, 1, 0.0);
    library.came(CloudLibraryEvent::Loaded(Err("đĩa".into())));
    assert!(library.failed && !library.loaded);
    library.retry();
    assert!(!library.failed);
    assert_eq!(library.follow(CLOUD, 1, 0.1), Follow::Read);
}

#[test]
fn a_deleted_message_leaves_the_selection() {
    let mut library = loaded(3, FolderState::default());
    library.toggle(&item("1"));
    library.toggle(&item("3"));
    assert_eq!(library.selection(), [item("3"), item("1")], "newest first");
    assert_eq!(library.dragged(&item("1")).len(), 2, "a picked item takes the others along");
    assert_eq!(library.dragged(&item("2")), [item("2")]);
    library.came(CloudLibraryEvent::Loaded(Ok((items(2), FolderState::default()))));
    assert_eq!(library.selection(), [item("1")]);
}

#[test]
fn a_refused_name_stays_in_the_dialog() {
    let store = MessageStore::open(":memory:").unwrap();
    let mut library = loaded(2, FolderState::default());
    assert_eq!(
        create(&mut library, &store, " Công   việc ", Vec::new()),
        Told::Done("Đã tạo thư mục Công việc".into())
    );
    assert!(!library.is_asking());
    assert_eq!(create(&mut library, &store, "công việc", vec![item("1")]), Told::NameRefused);
    let dialog = library.name_dialog.as_ref().unwrap();
    assert_eq!((dialog.error.as_str(), dialog.saving, dialog.text.as_str()), (DUPLICATE_NAME, false, "công việc"));
    library.name_dialog.as_mut().unwrap().text = "Nhà".into();
    let change = library.save_name().unwrap();
    assert!(library.save_name().is_none(), "one save at a time");
    assert_eq!(apply(&mut library, &store, &change), Told::Done("Đã chuyển 1 mục vào Nhà".into()));
    assert_eq!(library.folder_of(&item("1")).unwrap().name, "Nhà");
}

#[test]
fn only_a_folder_with_items_is_asked_about_before_it_goes() {
    let store = MessageStore::open(":memory:").unwrap();
    let mut library = loaded(2, FolderState::default());
    create(&mut library, &store, "Đầy", vec![item("1"), item("2")]);
    create(&mut library, &store, "Trống", Vec::new());
    let ids: Vec<i64> = library.folders.folders.iter().map(|folder| folder.id).collect();
    library.query.scope = Scope::Folder(ids[0]);
    assert!(library.delete_folder(ids[1]).is_some() && !library.is_asking());
    assert!(library.delete_folder(ids[0]).is_none());
    let (title, about) = library.delete_question().unwrap();
    assert_eq!(title, "Xóa thư mục Đầy?");
    assert!(about.starts_with("2 mục"));
    let change = library.delete_confirmed().unwrap();
    apply(&mut library, &store, &change);
    assert_eq!((library.query.scope, library.counts().unfiled), (Scope::All, 2), "the shown folder is gone");
}

#[test]
fn the_list_is_built_again_only_for_a_change() {
    let mut library = loaded(3, FolderState::default());
    let today = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    assert!(library.refresh_shown(today) && !library.refresh_shown(today));
    let lines = |library: &CloudLibrary| {
        let lines = &library.shown().unwrap().lines;
        (lines.iter().filter(|line| matches!(line.1, Line::Day(_))).count(), lines.len())
    };
    assert_eq!(lines(&library), (3, 6));
    library.query.text = "ghi chu 2".into();
    assert!(library.refresh_shown(today));
    assert_eq!(lines(&library), (1, 2));
    library.query.kind = Some(ItemKind::Media);
    assert!(library.refresh_shown(today) && library.is_grid());
    assert_eq!(library.empty_text().0, "Không tìm thấy mục nào");
    assert!(library.refresh_shown(today.succ_opt().unwrap()), "yesterday has another heading");
}

#[test]
fn a_jump_to_a_message_shows_the_messages() {
    let library: AppSettings = serde_json::from_value(serde_json::json!({ "cloud_library_view": true })).unwrap();
    let shown = |data: &ThreadDataState| is_shown(&mut library.clone(), data, CLOUD);
    let to = |id| ThreadDataState { quote_jump: Some(QuoteJump::new(id, "1".into(), 3)), ..Default::default() };
    assert!(shown(&to("777")), "of another conversation");
    assert!(!shown(&to(CLOUD)));
    assert!(is_own_cloud(CLOUD, CLOUD, false) && !is_own_cloud("", "", false) && !is_own_cloud(CLOUD, CLOUD, true));
}
