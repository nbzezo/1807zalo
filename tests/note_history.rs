use anyhow::Result;
use zalo_rust::{
    chat::{ChatMessage, Thread},
    message_model::MessageKind,
    note_history::{LocalFileSearch, RESULT_LIMIT, SCAN_LIMIT},
    personal_notes::{PersonalNote, PersonalNotes},
    store::MessageStore,
};

fn insert(db: &MessageStore, id: &str, kind: &str, raw: &str, text: &str, ts: i64) -> Result<()> {
    db.conn.execute("INSERT INTO messages(msg_id,thread_id,sender_id,sender_name,text,msg_type,ts,is_outgoing,raw_json)
        VALUES(?1,'thread','sender','Người gửi',?2,?3,?4,0,?5)",
        rusqlite::params![id, text, kind, ts, raw])?;
    Ok(())
}

#[test]
fn searches_metadata_unicode_outside_ram_and_saves_only_reference() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    insert(
        &db,
        "file",
        "share.file",
        r#"{"link_title":"Báo cáo THÁNG.pdf","link_url":"https://example.invalid/secret"}"#,
        "private payload",
        9,
    )?;
    let search = LocalFileSearch::new("1001", 7, "thread", " tháng ")?;
    let page = search.page(&db, None)?;
    assert_eq!(page.files.len(), 1);
    assert_eq!(page.files[0].sender, "Người gửi");
    assert_eq!(page.files[0].timestamp, 9);
    assert!(page.next.is_none());
    let import = page.prepare(&db, "1001", 7, 0, &[])?;
    let mut note = PersonalNote::new("1001")?;
    note.body = "Giữ nội dung".into();
    note.archived = true;
    import.apply(&mut note)?;
    import.apply(&mut note)?;
    assert_eq!(note.attachments.len(), 1);
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let saved = notes.save(&note, 1)?;
    let loaded = notes
        .load(saved.id.ok_or_else(|| anyhow::anyhow!("missing ID"))?)?
        .ok_or_else(|| anyhow::anyhow!("missing note"))?;
    assert_eq!(loaded.body, note.body);
    assert!(loaded.archived);
    let encoded = serde_json::to_string(&loaded.attachments)?;
    assert!(!encoded.contains("secret"));
    assert!(!encoded.contains("payload"));
    Ok(())
}

#[test]
fn bounded_sparse_scan_and_tied_timestamp_pagination_never_skip() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    for index in 0..1100 {
        insert(&db, &format!("m{index:04}"), "text", "", "unrelated", 1)?;
    }
    insert(
        &db,
        "m0000-file",
        "share.file",
        r#"{"link_title":"needle"}"#,
        "",
        1,
    )?;
    let search = LocalFileSearch::new("1001", 7, "thread", "needle")?;
    let first = search.page(&db, None)?;
    assert_eq!(first.scanned, SCAN_LIMIT);
    assert!(first.files.is_empty());
    let second = search.page(&db, first.next.as_ref())?;
    assert_eq!(second.scanned, SCAN_LIMIT);
    let third = search.page(&db, second.next.as_ref())?;
    assert_eq!(third.files.len(), 1);
    assert!(third.next.is_none());
    assert_eq!(first.scanned + second.scanned + third.scanned, 1101);
    let changed = LocalFileSearch::new("1001", 8, "thread", "needle")?;
    assert!(changed.page(&db, first.next.as_ref()).is_err());
    let changed = LocalFileSearch::new("1001", 7, "thread", "other")?;
    assert!(changed.page(&db, first.next.as_ref()).is_err());
    Ok(())
}

#[test]
fn dense_pages_cap_results_and_distinguish_identical_names() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    for index in 0..105 {
        insert(
            &db,
            &format!("m{index:04}"),
            "chat.photo",
            r#"{"link_title":"Ảnh"}"#,
            "",
            1,
        )?;
    }
    let search = LocalFileSearch::new("1001", 7, "thread", "")?;
    let mut cursor = None;
    let mut ids = std::collections::HashSet::new();
    loop {
        let page = search.page(&db, cursor.as_ref())?;
        assert!(page.files.len() <= RESULT_LIMIT);
        for file in &page.files {
            assert!(ids.insert(file.source.message_id.clone()));
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(ids.len(), 105);
    Ok(())
}

#[test]
fn filters_tombstones_malformed_oversized_and_unverified_urls() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    for (id, kind, raw, text) in [
        ("recall", "chat.undo", "{}", ""),
        ("delete", "chat.delete", "{}", ""),
        (
            "vanish",
            "share.file",
            r#"{"vanished":true,"link_title":"old"}"#,
            "",
        ),
        ("bad-vanish", "share.file", r#"{"vanished":"true"}"#, ""),
        ("malformed", "share.file", "{", ""),
        ("array", "share.file", "[]", ""),
        (
            "url",
            "text",
            r#"{"link_url":"https://example.invalid/file.pdf"}"#,
            "",
        ),
        ("marker", "share.file", "{}", "[Tin nhắn đã thu hồi]"),
        ("voice", "chat.voice", "{}", ""),
        ("video", "chat.video.msg", "{}", ""),
        (
            "legacy",
            "text",
            r#"{"link_src":"Tập tin Zalo","link_title":"legacy"}"#,
            "",
        ),
    ] {
        insert(&db, id, kind, raw, text, 1)?;
    }
    insert(
        &db,
        "huge",
        "share.file",
        &format!("{{\"payload\":\"{}\"}}", "x".repeat(1024 * 1024)),
        "",
        1,
    )?;
    insert(
        &db,
        "huge-text",
        "share.file",
        "{}",
        &"x".repeat(1024 * 1024 + 1),
        1,
    )?;
    let page = LocalFileSearch::new("1001", 7, "thread", "")?.page(&db, None)?;
    let mut ids: Vec<_> = page
        .files
        .iter()
        .map(|file| file.source.message_id.as_str())
        .collect();
    ids.sort();
    assert_eq!(ids, ["legacy", "video", "voice"]);
    Ok(())
}

#[test]
fn selection_rereads_current_store_and_owner_nonce() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    insert(&db, "file", "share.file", r#"{"link_title":"old"}"#, "", 1)?;
    let page = LocalFileSearch::new("1001", 7, "thread", "")?.page(&db, None)?;
    assert!(page.prepare(&db, "1002", 7, 0, &[]).is_err());
    assert!(page.prepare(&db, "1001", 8, 0, &[]).is_err());
    assert!(page.prepare(&db, "1001", 7, 1, &[]).is_err());
    db.conn.execute(
        "UPDATE messages SET raw_json=?1 WHERE msg_id='file'",
        [r#"{"link_title":"new"}"#],
    )?;
    assert_eq!(
        page.prepare(&db, "1001", 7, 0, &[])?.source.display_name,
        "new"
    );
    db.conn.execute(
        "UPDATE messages SET msg_type='chat.undo' WHERE msg_id='file'",
        [],
    )?;
    assert!(page.prepare(&db, "1001", 7, 0, &[]).is_err());
    db.conn
        .execute("DELETE FROM messages WHERE msg_id='file'", [])?;
    assert!(page.prepare(&db, "1001", 7, 0, &[]).is_err());
    Ok(())
}

#[test]
fn live_state_vetoes_recall_type_changes_and_ambiguous_references() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    insert(
        &db,
        "file",
        "share.file",
        r#"{"link_title":"stored"}"#,
        "",
        1,
    )?;
    let page = LocalFileSearch::new("1001", 7, "thread", "")?.page(&db, None)?;
    let mut thread = Thread {
        id: "thread".into(),
        messages: vec![ChatMessage {
            id: "file".into(),
            kind: MessageKind::Recall,
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(page.prepare(&db, "1001", 7, 0, &[thread.clone()]).is_err());
    thread.messages[0].kind = MessageKind::Text;
    assert!(page.prepare(&db, "1001", 7, 0, &[thread.clone()]).is_err());
    thread.messages[0].kind = MessageKind::File;
    thread.messages[0].link_title = Some("live".into());
    assert_eq!(
        page.prepare(&db, "1001", 7, 0, &[thread.clone()])?
            .source
            .display_name,
        "live"
    );
    thread.messages.push(thread.messages[0].clone());
    assert!(page.prepare(&db, "1001", 7, 0, &[thread]).is_err());
    Ok(())
}

#[test]
fn thread_scope_literal_search_and_client_reference_are_preserved() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    insert(
        &db,
        "0000",
        "share.file",
        r#"{"link_title":"100%_exact.pdf"}"#,
        "",
        1,
    )?;
    db.conn.execute(
        "UPDATE messages SET cli_msg_id='client-ref' WHERE msg_id='0000'",
        [],
    )?;
    insert(
        &db,
        "foreign",
        "share.file",
        r#"{"link_title":"100%_exact.pdf"}"#,
        "",
        1,
    )?;
    db.conn.execute(
        "UPDATE messages SET thread_id='other' WHERE msg_id='foreign'",
        [],
    )?;
    let page = LocalFileSearch::new("1001", 7, "thread", "%_")?.page(&db, None)?;
    assert_eq!(page.files.len(), 1);
    assert_eq!(page.files[0].source.message_id, "client-ref");
    assert_eq!(
        page.prepare(&db, "1001", 7, 0, &[])?.source.message_id,
        "client-ref"
    );
    let empty = LocalFileSearch::new("1001", 7, "thread' OR 1=1 --", "")?.page(&db, None)?;
    assert!(empty.files.is_empty());
    assert!(LocalFileSearch::new("../1001", 7, "thread", "").is_err());
    assert!(LocalFileSearch::new("1001", 7, "", "").is_err());
    db.conn.execute(
        "UPDATE messages SET cli_msg_id='different' WHERE msg_id='0000'",
        [],
    )?;
    assert!(page.prepare(&db, "1001", 7, 0, &[]).is_err());
    db.conn.execute("DROP TABLE messages", [])?;
    assert!(LocalFileSearch::new("1001", 7, "thread", "")?
        .page(&db, None)
        .is_err());
    Ok(())
}

#[test]
fn worker_catalog_merges_persisted_threads_without_loading_messages() -> Result<()> {
    use zalo_rust::note_history::{HistoryJob, HistoryReply, HistoryWork};
    let db = MessageStore::open(":memory:")?;
    db.conn.execute("INSERT INTO threads(thread_id,name,last_ts) VALUES ('stored','Hội thoại cũ',1),('thread','Tên cũ',2)", [])?;
    insert(
        &db,
        "file",
        "share.file",
        r#"{"link_title":"Báo cáo.pdf"}"#,
        "",
        9,
    )?;
    let mut work = HistoryWork::default();
    let request = work.begin("1001", 7);
    let reply = HistoryJob::Catalog {
        loaded: vec![
            ("thread".into(), "Tên hiện tại".into()),
            ("thread".into(), "Trùng".into()),
        ],
        locked: Default::default(),
    }
    .execute(&db, &request)?;
    let HistoryReply::Catalog(threads) = reply else {
        anyhow::bail!("expected catalog");
    };
    assert_eq!(threads.len(), 2);
    assert!(threads.contains(&("stored".into(), "Hội thoại cũ".into())));
    assert!(threads.contains(&("thread".into(), "Tên hiện tại".into())));
    let loaded = vec![("thread".into(), "Tên hiện tại".into()), ("open".into(), "Đang mở".into())];
    let locked = ["thread".to_owned(), "stored".to_owned()].into();
    let reply = HistoryJob::Catalog { loaded, locked }.execute(&db, &request)?;
    let HistoryReply::Catalog(threads) = reply else {
        anyhow::bail!("expected catalog");
    };
    assert_eq!(threads, [("open".to_owned(), "Đang mở".to_owned())], "hidden ones stay out, stored ones too");
    let reply = HistoryJob::Files {
        search: LocalFileSearch::new("1001", 7, "thread", "BÁO CÁO")?,
        cursor: None,
    }
    .execute(&db, &request)?;
    let HistoryReply::Files(page) = reply else {
        anyhow::bail!("expected files");
    };
    assert_eq!(page.files.len(), 1);
    let reply = HistoryJob::Select { page, index: 0 }.execute(&db, &request)?;
    let HistoryReply::Selected(selection) = reply else {
        anyhow::bail!("expected selection");
    };
    let mut note = PersonalNote::new("1001")?;
    selection.validate_live("1001", 7, &[])?.apply(&mut note)?;
    assert_eq!(note.attachments.len(), 1);
    Ok(())
}

#[test]
fn reply_revalidates_live_source_after_blocking_read_and_preserves_draft_on_failure() -> Result<()>
{
    let db = MessageStore::open(":memory:")?;
    insert(
        &db,
        "file",
        "share.file",
        r#"{"link_title":"DB name"}"#,
        "",
        1,
    )?;
    let page = LocalFileSearch::new("1001", 7, "thread", "")?.page(&db, None)?;
    let selected = page.read_selection(&db, "1001", 7, 0)?;
    let mut thread = Thread {
        id: "thread".into(),
        messages: vec![ChatMessage {
            id: "file".into(),
            kind: MessageKind::Recall,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut note = PersonalNote::new("1001")?;
    note.body = "Giữ bản nháp".into();
    let before = note.clone();
    let applied = selected
        .validate_live("1001", 7, &[thread.clone()])
        .and_then(|import| import.apply(&mut note));
    assert!(applied.is_err());
    assert_eq!(note, before);
    let selected = page.read_selection(&db, "1001", 7, 0)?;
    assert!(selected.validate_live("2002", 7, &[]).is_err());
    let selected = page.read_selection(&db, "1001", 7, 0)?;
    assert!(selected.validate_live("1001", 8, &[]).is_err());
    thread.messages[0].kind = MessageKind::File;
    thread.messages[0].link_title = Some("Tên mới sau khi đọc DB".into());
    page.read_selection(&db, "1001", 7, 0)?
        .validate_live("1001", 7, &[thread])?
        .apply(&mut note)?;
    assert!(serde_json::to_string(&note.attachments)?.contains("Tên mới sau khi đọc DB"));
    assert_eq!(note.body, before.body);
    Ok(())
}

#[test]
fn repeated_search_refresh_cancel_reopen_and_owner_change_reject_old_replies() -> Result<()> {
    use zalo_rust::note_history::{HistoryJob, HistoryWork};
    let db = MessageStore::open(":memory:")?;
    insert(&db, "file", "share.file", r#"{"link_title":"same"}"#, "", 1)?;
    let mut work = HistoryWork::default();
    let first = work.begin("1001", 7);
    let job = HistoryJob::Files {
        search: LocalFileSearch::new("1001", 7, "thread", "same")?,
        cursor: None,
    };
    let _delayed_reply = job.clone().execute(&db, &first)?;
    let repeated = work.begin("1001", 7);
    assert!(!work.accepts(&first, "1001", 7));
    assert!(work.accepts(&repeated, "1001", 7));
    assert!(job.clone().execute(&db, &first).is_err());
    work.cancel();
    assert!(!work.accepts(&repeated, "1001", 7));
    let reopened = work.begin("1001", 8);
    assert!(!work.accepts(&repeated, "1001", 8));
    assert!(!work.accepts(&reopened, "1001", 7));
    assert!(job.execute(&db, &reopened).is_err());
    let switched = work.begin("2002", 8);
    assert!(!work.accepts(&reopened, "2002", 8));
    assert!(!work.accepts(&switched, "1001", 8));
    assert!(work.accepts(&switched, "2002", 8));
    Ok(())
}

#[tokio::test]
async fn history_admission_survives_cancel_and_reopen_until_old_blocking_read_ends() -> Result<()> {
    use std::{future::Future, task::Poll};
    use zalo_rust::note_history::HistoryWork;
    let mut work = HistoryWork::default();
    let old = work.begin("1001", 7);
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let running = tokio::spawn(async move {
        old.permit
            .run(move |_| {
                let db = MessageStore::open(":memory:")?;
                insert(&db, "file", "share.file", r#"{"link_title":"old"}"#, "", 1)?;
                let page = LocalFileSearch::new("1001", 7, "thread", "")?.page(&db, None)?;
                let _ = started_tx.send(());
                release_rx.recv_timeout(std::time::Duration::from_secs(5))?;
                Ok::<_, anyhow::Error>(page)
            })
            .await
    });
    started_rx.await?;
    let current = work.begin("2002", 8);
    let mut next = Box::pin(current.permit.run(|_| 42));
    std::future::poll_fn(|cx| {
        assert!(matches!(next.as_mut().poll(cx), Poll::Pending));
        Poll::Ready(())
    })
    .await;
    release_tx.send(())?;
    assert!(running.await?.is_none());
    assert_eq!(next.await, Some(42));
    assert!(work.accepts(&current, "2002", 8));
    Ok(())
}
