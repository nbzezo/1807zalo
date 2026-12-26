//! Rules of the windows that manage labels and chat folders.

use rusqlite::Connection;
use zalo_rust::app_core::model::folders::{self, FolderRule};
use zalo_rust::app_core::model::labels::{
    keep_known, moved, next_color, picked_for_thread, LabelChange, LabelManager, LabelRow, StoredLabels,
};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::labels::{self, Label, LabelTarget, Labels, DEFAULT_LABELS};

fn database() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    labels::ensure_schema(&conn).unwrap();
    let store = Labels::new(&conn, "1").unwrap();
    for name in ["A", "B", "C"] {
        store.create(name, [1, 2, 3]).unwrap();
    }
    conn
}

fn change(conn: &Connection, change: &LabelChange) -> Result<StoredLabels, String> {
    let store = Labels::new(conn, "1").unwrap();
    change.run(&store).map_err(|error| error.to_string())?;
    Ok(StoredLabels::read(&store).unwrap())
}

fn catalog(conn: &Connection) -> Vec<Label> {
    Labels::new(conn, "1").unwrap().list().unwrap()
}

fn names(catalog: &[Label]) -> String {
    catalog.iter().map(|label| label.name.as_str()).collect::<Vec<_>>().join(" ")
}

#[test]
fn a_label_moves_to_the_place_it_is_put_at() {
    let conn = database();
    let before = catalog(&conn);
    let (a, c) = (before[0].id, before[2].id);
    assert_eq!(moved(&before, a, 0), None, "it is there already");
    assert_eq!(moved(&before, a, 3), None, "there is no such place");
    assert_eq!(moved(&before, 999, 0), None);
    let stored = change(&conn, &moved(&before, a, 2).unwrap()).unwrap();
    assert_eq!(names(&stored.set.catalog), "B C A");
    let stored = change(&conn, &moved(&stored.set.catalog, c, 0).unwrap()).unwrap();
    assert_eq!(names(&stored.set.catalog), "C B A");
}

#[test]
fn a_label_is_added_edited_and_deleted_through_the_form() {
    let conn = database();
    let mut form = LabelManager::default();
    form.add(3);
    assert_eq!((form.row(), form.color, form.save_text()), (Some(LabelRow::New), next_color(3), "Thêm"));
    assert_eq!(form.typed(), None, "it needs a name");
    form.name = "  ".into();
    assert!(!form.is_ready());
    form.name = "D".into();
    let add = form.typed().unwrap();
    let stored = change(&conn, &add).unwrap();
    form.saved(&add);
    assert_eq!((names(&stored.set.catalog).as_str(), form.row(), form.name.as_str()), ("A B C D", None, ""));

    form.edit(&stored.set.catalog[3]);
    assert_eq!((form.name.as_str(), form.save_text()), ("D", "Lưu"));
    form.name = "a".into();
    assert!(change(&conn, &form.typed().unwrap()).is_err(), "another label has the name");
    assert!(form.row().is_some(), "the row stays for another try");
    form.name = "E".into();
    let edit = form.typed().unwrap();
    let stored = change(&conn, &edit).unwrap();
    form.saved(&edit);
    assert_eq!((names(&stored.set.catalog).as_str(), form.row()), ("A B C E", None));

    let gone = stored.set.catalog[0].id;
    let mut picked = vec![gone, stored.set.catalog[1].id];
    let link = LabelChange::Link { target: LabelTarget::Thread, id: "t".into(), label: gone, on: true };
    form.usage = change(&conn, &link).unwrap().usage;
    form.ask_to_delete(gone);
    let (title, about) = form.question(&stored.set.catalog).unwrap();
    assert!(title.contains("“A”") && about.contains("khỏi 1 mục"), "{title} {about}");
    assert!(form.keep());
    assert!(!form.keep(), "nothing is asked any more");
    form.ask_to_delete(gone);
    let stored = change(&conn, &LabelChange::Delete(gone)).unwrap();
    form.saved(&LabelChange::Delete(gone));
    assert_eq!((names(&stored.set.catalog).as_str(), form.deleting()), ("B C E", None));
    assert!(!stored.set.threads.contains_key("t"));
    keep_known(&mut picked, &stored.set.catalog);
    assert_eq!(picked, [stored.set.catalog[0].id]);
}

#[test]
fn deleting_another_label_keeps_what_is_typed() {
    let conn = database();
    let list = catalog(&conn);
    let mut form = LabelManager::default();
    form.edit(&list[1]);
    form.saved(&LabelChange::Delete(list[0].id));
    assert_eq!(form.row(), Some(LabelRow::Of(list[1].id)));
    form.saved(&LabelChange::Delete(list[1].id));
    assert_eq!(form.row(), None);
}

#[test]
fn a_click_on_a_label_in_the_menu_puts_it_on_and_takes_it_off() {
    let conn = database();
    let id = catalog(&conn)[0].id;
    let own = |stored: &StoredLabels| stored.set.threads.get("t").cloned().unwrap_or_default();
    let stored = change(&conn, &picked_for_thread("t", &[], Some(id))).unwrap();
    assert_eq!((own(&stored), stored.usage[&id]), (vec![id], 1));
    let stored = change(&conn, &picked_for_thread("t", &own(&stored), Some(id))).unwrap();
    assert!(own(&stored).is_empty());
    for label in catalog(&conn) {
        change(&conn, &picked_for_thread("t", &[], Some(label.id))).unwrap();
    }
    let stored = change(&conn, &picked_for_thread("t", &[id], None)).unwrap();
    assert!(own(&stored).is_empty());
}

#[test]
fn colors_offered_repeat_after_the_last() {
    assert_eq!(next_color(0), DEFAULT_LABELS[0].1);
    assert_eq!(next_color(DEFAULT_LABELS.len()), DEFAULT_LABELS[0].1);
}

#[test]
fn a_folder_needs_a_name_of_its_own() {
    let mut settings = AppSettings::default();
    assert!(!folders::add(&mut settings, "  "));
    assert!(folders::add(&mut settings, " Việc "));
    assert_eq!(settings.chat_folders[0].name, "Việc");
    assert!(!folders::add(&mut settings, "Việc"));
    assert!(folders::add(&mut settings, "Nhà"));
    assert_eq!(settings.chat_folders.len(), 2);
}

#[test]
fn rules_of_a_folder_turn_on_and_off_one_by_one() {
    let mut settings = AppSettings::default();
    assert!(folders::add(&mut settings, "Việc"));
    for rule in FolderRule::ALL {
        assert!(folders::set_rule(&mut settings, "Việc", rule, true));
        assert!(!folders::set_rule(&mut settings, "Việc", rule, true), "nothing changes");
        assert!(rule.of(&settings.chat_folders[0]));
        assert!(folders::set_rule(&mut settings, "Việc", rule, false));
        assert!(!FolderRule::ALL.iter().any(|rule| rule.of(&settings.chat_folders[0])));
    }
    assert!(!folders::set_rule(&mut settings, "Khác", FolderRule::Direct, true));
}

#[test]
fn deleting_the_open_folder_shows_every_conversation() {
    let mut settings = AppSettings::default();
    assert!(folders::add(&mut settings, "Việc") && folders::add(&mut settings, "Nhà"));
    settings.active_chat_folder = "Nhà".into();
    assert!(folders::remove(&mut settings, "Việc"));
    assert_eq!(settings.active_chat_folder, "Nhà", "another one stays open");
    assert!(folders::remove(&mut settings, "Nhà"));
    assert_eq!(settings.active_chat_folder, "");
    assert!(!folders::remove(&mut settings, "Nhà"));
}

#[test]
fn a_new_folder_does_not_get_the_labels_of_a_deleted_one() {
    let conn = database();
    let id = catalog(&conn)[0].id;
    let link = LabelChange::Link { target: LabelTarget::Folder, id: "Việc".into(), label: id, on: true };
    assert_eq!(change(&conn, &link).unwrap().set.folders["Việc"], [id]);
    assert!(!change(&conn, &folders::unlabel("Việc")).unwrap().set.folders.contains_key("Việc"));
}
