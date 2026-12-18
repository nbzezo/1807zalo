use rusqlite::Connection;
use std::collections::HashMap;
use zalo_rust::labels::{self, LabelTarget, Labels};

fn database() -> anyhow::Result<Connection> {
    let conn = Connection::open_in_memory()?;
    conn.pragma_update(None, "foreign_keys", true)?;
    labels::ensure_schema(&conn)?;
    Ok(conn)
}

#[test]
fn migration_preserves_defaults_custom_names_and_folder_filters() -> anyhow::Result<()> {
    let conn = database()?;
    let store = Labels::new(&conn, "1001")?;
    let legacy = HashMap::from([
        ("t1".into(), "  CÔNG VIỆC  ".into()),
        ("t2".into(), "Dự án riêng".into()),
    ]);
    store.migrate_legacy(
        &legacy,
        &[(
            "folder1".into(),
            vec!["Dự án riêng".into(), "Bạn bè".into()],
        )],
    )?;
    let list = store.list()?;
    assert_eq!(list.len(), 7);
    for (label, (name, color)) in list.iter().zip(labels::DEFAULT_LABELS) {
        assert_eq!((&*label.name, label.color), (name, color));
    }
    let threads = store.links(LabelTarget::Thread)?;
    let folders = store.links(LabelTarget::Folder)?;
    assert_eq!(threads["t1"], vec![list[2].id]);
    assert_eq!(threads["t2"], vec![list[6].id]);
    assert_eq!(folders["folder1"], vec![list[3].id, list[6].id]);
    assert!(labels::matches_any(&threads["t2"], &folders["folder1"]));
    Ok(())
}

#[test]
fn migration_failure_rolls_back_everything_and_retry_succeeds() -> anyhow::Result<()> {
    let conn = database()?;
    conn.execute_batch(
        "CREATE TRIGGER fail_migration BEFORE INSERT ON shared_label_links
        WHEN NEW.target_kind='folder'
        BEGIN SELECT RAISE(ABORT, 'injected write failure'); END;",
    )?;
    let store = Labels::new(&conn, "1001")?;
    let legacy = HashMap::from([("t1".into(), "Riêng".into())]);
    let folders = [("f1".into(), vec!["Nhãn thư mục".into()])];
    assert!(store.migrate_legacy(&legacy, &folders).is_err());
    assert!(store.list()?.is_empty());
    assert!(store.links(LabelTarget::Thread)?.is_empty());
    let markers: i64 = conn.query_row("SELECT count(*) FROM shared_label_migrations", [], |r| {
        r.get(0)
    })?;
    assert_eq!(markers, 0);
    conn.execute_batch("DROP TRIGGER fail_migration")?;
    store.migrate_legacy(&legacy, &folders)?;
    assert_eq!(store.list()?.len(), 8);
    assert_eq!(store.links(LabelTarget::Thread)?["t1"].len(), 1);
    assert_eq!(store.links(LabelTarget::Folder)?["f1"].len(), 1);
    Ok(())
}

#[test]
fn repeated_migration_and_reopening_do_not_resurrect_deleted_labels() -> anyhow::Result<()> {
    let conn = database()?;
    let legacy = HashMap::from([("t1".into(), "Riêng".into())]);
    let store = Labels::new(&conn, "1001")?;
    store.migrate_legacy(&legacy, &[])?;
    let original = store.list()?;
    store.delete(original[0].id)?;
    store.delete(original[6].id)?;
    labels::ensure_schema(&conn)?;
    let reopened = Labels::new(&conn, "1001")?;
    reopened.migrate_legacy(&legacy, &[])?;
    assert_eq!(reopened.list()?, original[1..6]);
    assert!(reopened.links(LabelTarget::Thread)?.is_empty());
    Ok(())
}

#[test]
fn accounts_and_target_kinds_are_independent() -> anyhow::Result<()> {
    let conn = database()?;
    let a = Labels::new(&conn, "1001")?;
    let b = Labels::new(&conn, "1002")?;
    a.migrate_legacy(&HashMap::from([("same".into(), "Riêng A".into())]), &[])?;
    b.migrate_legacy(&HashMap::new(), &[])?;
    let a_id = a.list()?[6].id;
    let b_id = b.list()?[0].id;
    assert!(b.set_link(LabelTarget::Thread, "same", a_id, true).is_err());
    assert!(b.edit(a_id, "Sai tài khoản", [1, 2, 3]).is_err());
    assert!(b.delete(a_id).is_err());
    b.set_link(LabelTarget::Note, "same", b_id, true)?;
    assert!(b.links(LabelTarget::Thread)?.is_empty());
    assert!(a.links(LabelTarget::Note)?.is_empty());
    assert_eq!(a.links(LabelTarget::Thread)?["same"], vec![a_id]);
    assert!(Labels::new(&conn, "").is_err());
    Ok(())
}

#[test]
fn multiple_labels_or_filters_and_clear_affect_only_one_target() -> anyhow::Result<()> {
    let conn = database()?;
    let store = Labels::new(&conn, "1001")?;
    let a = store.create("A", [1, 2, 3])?;
    let b = store.create("B", [4, 5, 6])?;
    for id in [a, b, a] {
        store.set_link(LabelTarget::Thread, "t1", id, true)?;
    }
    store.set_link(LabelTarget::Note, "t1", a, true)?;
    let links = store.links(LabelTarget::Thread)?;
    assert_eq!(links["t1"], vec![a, b]);
    assert!(labels::matches_any(&links["t1"], &[b, 9999]));
    assert!(!labels::matches_any(&links["t1"], &[9999]));
    assert!(labels::matches_any(&[], &[]));
    assert!(!labels::matches_any(&[], &[a]));
    store.set_link(LabelTarget::Thread, "t1", a, false)?;
    assert_eq!(store.links(LabelTarget::Thread)?["t1"], vec![b]);
    store.clear_links(LabelTarget::Thread, "t1")?;
    assert!(store.links(LabelTarget::Thread)?.is_empty());
    assert_eq!(store.links(LabelTarget::Note)?["t1"], vec![a]);
    Ok(())
}

#[test]
fn rename_color_reorder_delete_preserve_other_links_and_content() -> anyhow::Result<()> {
    let conn = database()?;
    conn.execute_batch(
        "CREATE TABLE content(id TEXT PRIMARY KEY, text TEXT);
        INSERT INTO content VALUES('one','Nội dung giữ lại');",
    )?;
    let store = Labels::new(&conn, "1001")?;
    let a = store.create("A", [1, 2, 3])?;
    let b = store.create("B", [4, 5, 6])?;
    for kind in [
        LabelTarget::Thread,
        LabelTarget::Note,
        LabelTarget::Task,
        LabelTarget::Folder,
    ] {
        store.set_link(kind, "one", a, true)?;
        store.set_link(kind, "one", b, true)?;
    }
    store.edit(a, "Tên mới", [250, 120, 1])?;
    store.reorder(&[b, a])?;
    assert!(store.reorder(&[a, a]).is_err());
    assert!(store.reorder(&[a]).is_err());
    let reopened = Labels::new(&conn, "1001")?;
    let list = reopened.list()?;
    assert_eq!(list[0].id, b);
    assert_eq!(
        (list[1].id, list[1].name.as_str(), list[1].color),
        (a, "Tên mới", [250, 120, 1])
    );
    for kind in [
        LabelTarget::Thread,
        LabelTarget::Note,
        LabelTarget::Task,
        LabelTarget::Folder,
    ] {
        assert_eq!(reopened.links(kind)?["one"], vec![b, a]);
    }
    reopened.delete(a)?;
    for kind in [
        LabelTarget::Thread,
        LabelTarget::Note,
        LabelTarget::Task,
        LabelTarget::Folder,
    ] {
        assert_eq!(reopened.links(kind)?["one"], vec![b]);
    }
    assert_eq!(
        conn.query_row("SELECT text FROM content", [], |r| r.get::<_, String>(0))?,
        "Nội dung giữ lại"
    );
    assert!(reopened
        .set_link(LabelTarget::Note, "one", a, true)
        .is_err());
    Ok(())
}

#[test]
fn validation_trims_and_compares_unicode_case_insensitively() -> anyhow::Result<()> {
    let conn = database()?;
    let store = Labels::new(&conn, "1001")?;
    let id = store.create("  ĐỒNG NGHIỆP  ", [1, 2, 3])?;
    assert!(store.create("đồng nghiệp", [3, 2, 1]).is_err());
    assert!(store.create(" \n\t", [0, 0, 0]).is_err());
    let b = store.create("Khác", [0, 0, 0])?;
    assert!(store.edit(b, " Đồng nghiệp ", [0, 0, 0]).is_err());
    store.edit(id, " Đồng nghiệp ", [1, 2, 3])?;
    assert_eq!(store.list()?[0].name, "Đồng nghiệp");
    Ok(())
}

#[test]
fn delete_failure_rolls_back_associations() -> anyhow::Result<()> {
    let conn = database()?;
    let store = Labels::new(&conn, "1001")?;
    let id = store.create("A", [0, 0, 0])?;
    store.set_link(LabelTarget::Note, "one", id, true)?;
    conn.execute_batch(
        "CREATE TRIGGER fail_delete BEFORE DELETE ON shared_labels
        BEGIN SELECT RAISE(ABORT, 'injected delete failure'); END;",
    )?;
    assert!(store.delete(id).is_err());
    assert_eq!(store.links(LabelTarget::Note)?["one"], vec![id]);
    assert_eq!(store.list()?.len(), 1);
    Ok(())
}

#[test]
fn usage_counts_links_per_label_for_this_account_only() -> anyhow::Result<()> {
    let conn = database()?;
    let store = Labels::new(&conn, "1001")?;
    let other = Labels::new(&conn, "1002")?;
    let first = store.create("Khách hàng", [1, 2, 3])?;
    let second = store.create("Trả lời sau", [4, 5, 6])?;
    let foreign = other.create("Khách hàng", [1, 2, 3])?;
    store.set_link(LabelTarget::Thread, "t1", first, true)?;
    store.set_link(LabelTarget::Folder, "f1", first, true)?;
    store.set_link(LabelTarget::Thread, "t2", second, true)?;
    other.set_link(LabelTarget::Thread, "t1", foreign, true)?;
    let usage = store.usage()?;
    assert_eq!(usage.get(&first), Some(&2));
    assert_eq!(usage.get(&second), Some(&1));
    assert_eq!(usage.get(&foreign), None);
    store.delete(first)?;
    assert_eq!(store.usage()?.get(&first), None);
    Ok(())
}
