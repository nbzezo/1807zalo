use anyhow::{Context, Result};
use chrono::{
    Datelike, FixedOffset, LocalResult, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc,
};
use zalo_rust::{
    note_reminders::{is_due, next_occurrence},
    personal_notes::{NoteReminder, NoteRepeat, PersonalNote, PersonalNotes},
    store::MessageStore,
};

fn at(day: u32, hour: u32) -> i64 {
    Utc.with_ymd_and_hms(2026, 12, day, hour, 30, 0)
        .single()
        .map(|t| t.timestamp_millis())
        .unwrap_or_default()
}

fn reminder(repeat: NoteRepeat) -> NoteReminder {
    NoteReminder {
        due_at_ms: at(1, 8),
        repeat,
        last_delivered_at_ms: None,
    }
}

#[test]
fn reminder_input_reuses_relative_scheduler_and_clears_legacy_checkpoint() -> Result<()> {
    use zalo_rust::note_reminders::parse_reminder_input;
    for repeat in [NoteRepeat::Once, NoteRepeat::Daily, NoteRepeat::Weekly] {
        let parsed = parse_reminder_input("+15m", repeat, at(1, 8) + 999)?;
        assert_eq!(parsed.due_at_ms, at(1, 8) + 15 * 60_000);
        assert_eq!(parsed.repeat, repeat);
        assert_eq!(parsed.last_delivered_at_ms, None);
    }
    for input in [
        "",
        "+0m",
        "+-1h",
        "+9223372036854775807h",
        "không phải giờ",
        "31/02/2026 08:00",
    ] {
        assert!(parse_reminder_input(input, NoteRepeat::Once, at(1, 8)).is_err());
    }
    assert!(parse_reminder_input("+15m", NoteRepeat::Once, -1).is_err());
    assert!(parse_reminder_input("+15m", NoteRepeat::Once, i64::MAX).is_err());
    Ok(())
}

#[test]
fn card_status_uses_durable_ack_and_pending_instead_of_legacy_marker() -> Result<()> {
    use zalo_rust::note_reminders::ReminderStatus;
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "111")?;
    let mut note = PersonalNote::new("111")?;
    note.reminder = Some(reminder(NoteRepeat::Daily));
    let mut note = notes.save(&note, at(1, 7))?;
    let id = note.id.context("id")?;
    assert_eq!(
        notes.reminder_status(id, &Utc)?,
        Some(ReminderStatus::Scheduled(at(1, 8)))
    );
    let claim = notes.claim_due_reminders(at(16, 9), &Utc)?.remove(0);
    assert_eq!(
        notes.reminder_status(id, &Utc)?,
        Some(ReminderStatus::Pending(at(16, 9)))
    );
    note.archived = true;
    note.title = "Đổi tiêu đề không đổi lịch".into();
    note = notes.save(&note, at(16, 10))?;
    assert_eq!(
        notes.reminder_status(id, &Utc)?,
        Some(ReminderStatus::Pending(at(16, 9)))
    );
    assert!(notes.acknowledge_reminder(&claim, at(19, 10))?);
    assert_eq!(
        note.reminder.as_ref().and_then(|r| r.last_delivered_at_ms),
        None
    );
    assert_eq!(
        notes.reminder_status(id, &Utc)?,
        Some(ReminderStatus::Scheduled(at(20, 8)))
    );
    assert_eq!(
        PersonalNotes::new(&db.conn, "222")?.reminder_status(id, &Utc)?,
        None
    );
    note.reminder = Some(reminder(NoteRepeat::Once));
    note = notes.save(&note, at(19, 11))?;
    let claim = notes.claim_due_reminders(at(20, 9), &Utc)?.remove(0);
    assert!(notes.acknowledge_reminder(&claim, at(20, 9))?);
    assert_eq!(
        notes.reminder_status(id, &Utc)?,
        Some(ReminderStatus::Completed)
    );
    note.deleted_at_ms = Some(at(20, 10));
    let _ = notes.save(&note, at(20, 10))?;
    assert_eq!(notes.reminder_status(id, &Utc)?, None);
    assert_eq!(notes.reminder_status(i64::MAX, &Utc)?, None);
    Ok(())
}

#[test]
fn reminder_edit_cancel_snooze_follow_dirty_draft_save_and_retry() -> Result<()> {
    use zalo_rust::{
        note_draft::NoteDraft,
        note_reminders::{parse_reminder_input, ReminderStatus},
    };
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "111")?;
    let mut draft = NoteDraft::new(PersonalNote::new("111")?);
    draft.note.body = "Nội dung đang soạn".into();
    draft.note.reminder = Some(parse_reminder_input("+15m", NoteRepeat::Weekly, at(1, 8))?);
    draft.changed(0);
    draft.flush("111", |note| notes.save(note, at(1, 8)))?;
    let id = draft.note.id.context("id")?;
    let claim = notes.claim_due_reminders(at(1, 9), &Utc)?.remove(0);
    draft.note.reminder = None;
    draft.changed(1000);
    db.conn.execute_batch("CREATE TRIGGER reject_note_schedule BEFORE UPDATE ON personal_notes BEGIN SELECT RAISE(ABORT,'fake write failure'); END;")?;
    assert!(draft
        .flush("111", |note| notes.save(note, at(1, 9)))
        .is_err());
    assert!(draft.dirty);
    assert_eq!(
        notes.reminder_status(id, &Utc)?,
        Some(ReminderStatus::Pending(at(1, 9)))
    );
    db.conn
        .execute_batch("DROP TRIGGER reject_note_schedule;")?;
    draft.flush("111", |note| notes.save(note, at(1, 9)))?;
    assert_eq!(notes.reminder_status(id, &Utc)?, None);
    assert!(!notes.acknowledge_reminder(&claim, at(1, 9))?);
    draft.note.reminder = Some(parse_reminder_input("+15m", NoteRepeat::Weekly, at(1, 10))?);
    draft.changed(2000);
    draft.flush("111", |note| notes.save(note, at(1, 10)))?;
    assert_eq!(
        notes.reminder_status(id, &Utc)?,
        Some(ReminderStatus::Scheduled(at(1, 10) + 900_000))
    );
    assert_eq!(
        notes.load(id)?.context("saved note")?.body,
        "Nội dung đang soạn"
    );
    Ok(())
}

#[test]
fn once_missed_startup_claims_once_and_clock_rollback_waits() -> Result<()> {
    let mut r = reminder(NoteRepeat::Once);
    assert!(!is_due(&r, at(1, 7), &Utc)?);
    assert!(is_due(&r, at(16, 9), &Utc)?);
    r.last_delivered_at_ms = Some(at(16, 9));
    assert!(!is_due(&r, at(16, 9), &Utc)?);
    assert!(!is_due(&r, at(1, 7), &Utc)?);
    assert!(!is_due(&r, at(17, 9), &Utc)?);
    assert_eq!(next_occurrence(&r, at(16, 9), &Utc)?, None);
    Ok(())
}

#[test]
fn legacy_card_checkpoint_and_corrupt_schedule_fail_closed() -> Result<()> {
    use zalo_rust::note_reminders::ReminderStatus;
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "111")?;
    let mut note = PersonalNote::new("111")?;
    let mut legacy = reminder(NoteRepeat::Weekly);
    legacy.last_delivered_at_ms = Some(at(16, 9));
    note.reminder = Some(legacy);
    let mut note = notes.save(&note, at(16, 9))?;
    let id = note.id.context("id")?;
    assert_eq!(
        notes.reminder_status(id, &Utc)?,
        Some(ReminderStatus::Scheduled(at(22, 8)))
    );
    note.reminder.as_mut().context("reminder")?.repeat = NoteRepeat::Once;
    note = notes.save(&note, at(16, 9))?;
    assert_eq!(
        notes.reminder_status(id, &Utc)?,
        Some(ReminderStatus::Completed)
    );
    note.reminder = Some(reminder(NoteRepeat::Daily));
    let _ = notes.save(&note, at(16, 9))?;
    let _ = notes.claim_due_reminders(at(16, 9), &Utc)?;
    db.conn.execute(
        "UPDATE personal_note_reminder_deliveries SET schedule_json='{}' WHERE note_id=?1",
        [id],
    )?;
    assert!(notes.reminder_status(id, &Utc).is_err());
    db.conn.execute(
        "DELETE FROM personal_note_reminder_deliveries WHERE note_id=?1",
        [id],
    )?;
    db.conn.execute(
        "UPDATE personal_notes SET reminder_json=?2 WHERE id=?1",
        rusqlite::params![
            id,
            r#"{"due_at_ms":-1,"repeat":"Once","last_delivered_at_ms":null}"#
        ],
    )?;
    assert!(notes.reminder_status(id, &Utc).is_err());
    Ok(())
}

#[test]
fn daily_weekly_skip_backlog_preserve_anchor_and_local_wall_time() -> Result<()> {
    let zone = FixedOffset::east_opt(7 * 3600).context("offset")?;
    for (repeat, expected) in [
        (NoteRepeat::Daily, at(17, 8)),
        (NoteRepeat::Weekly, at(22, 8)),
    ] {
        let mut r = reminder(repeat);
        assert!(is_due(&r, at(16, 9), &zone)?);
        r.last_delivered_at_ms = Some(at(16, 9));
        assert_eq!(next_occurrence(&r, at(16, 9), &zone)?, Some(expected));
        assert!(!is_due(&r, expected - 1, &zone)?);
        assert!(is_due(&r, expected, &zone)?);
        assert_eq!(r.due_at_ms, at(1, 8));
    }
    assert!(next_occurrence(&reminder(NoteRepeat::Daily), i64::MAX, &Utc).is_err());
    assert!(is_due(&reminder(NoteRepeat::Daily), -1, &Utc).is_err());
    Ok(())
}

// A deterministic synthetic timezone models a gap and a fold without OS TZ mutation.
#[derive(Clone)]
struct TransitionZone;
impl TimeZone for TransitionZone {
    type Offset = FixedOffset;
    fn from_offset(_: &Self::Offset) -> Self {
        Self
    }
    fn offset_from_local_date(&self, date: &NaiveDate) -> LocalResult<Self::Offset> {
        self.offset_from_local_datetime(&date.and_time(chrono::NaiveTime::MIN))
    }
    fn offset_from_local_datetime(&self, date: &NaiveDateTime) -> LocalResult<Self::Offset> {
        let Some(base) = FixedOffset::east_opt(0) else {
            return LocalResult::None;
        };
        let Some(summer) = FixedOffset::east_opt(3600) else {
            return LocalResult::None;
        };
        match (date.month(), date.day(), date.hour()) {
            (3, 29, 2) => LocalResult::None,
            (10, 25, 2) => LocalResult::Ambiguous(summer, base),
            (3, 29, 3..) | (3, 30.., _) | (4..=9, _, _) | (10, 1..=24, _) => {
                LocalResult::Single(summer)
            }
            _ => LocalResult::Single(base),
        }
    }
    fn offset_from_utc_date(&self, date: &NaiveDate) -> Self::Offset {
        self.offset_from_utc_datetime(&date.and_time(chrono::NaiveTime::MIN))
    }
    fn offset_from_utc_datetime(&self, date: &NaiveDateTime) -> Self::Offset {
        let summer = matches!(
            (date.month(), date.day(), date.hour()),
            (3, 29, 2..) | (3, 30.., _) | (4..=9, _, _) | (10, 1..=24, _) | (10, 25, 0)
        );
        FixedOffset::east_opt(if summer { 3600 } else { 0 })
            .unwrap_or_else(|| Utc.offset_from_utc_datetime(date).fix())
    }
}
use chrono::Offset;

#[test]
fn recurrence_skips_gap_and_chooses_first_fold_only() -> Result<()> {
    let zone = TransitionZone;
    let anchor = zone
        .with_ymd_and_hms(2026, 3, 28, 2, 30, 0)
        .single()
        .context("anchor")?;
    let mut r = NoteReminder {
        due_at_ms: anchor.timestamp_millis(),
        repeat: NoteRepeat::Daily,
        last_delivered_at_ms: None,
    };
    let next = next_occurrence(&r, r.due_at_ms, &zone)?.context("next")?;
    assert_eq!(
        next,
        zone.with_ymd_and_hms(2026, 3, 30, 2, 30, 0)
            .single()
            .context("after gap")?
            .timestamp_millis()
    );
    r.due_at_ms = zone
        .with_ymd_and_hms(2026, 10, 24, 2, 30, 0)
        .single()
        .context("fold anchor")?
        .timestamp_millis();
    let first = Utc
        .with_ymd_and_hms(2026, 10, 25, 1, 30, 0)
        .single()
        .context("first fold")?
        .timestamp_millis();
    assert_eq!(next_occurrence(&r, r.due_at_ms, &zone)?, Some(first));
    assert_eq!(
        next_occurrence(&r, first, &zone)?,
        Some(
            Utc.with_ymd_and_hms(2026, 10, 26, 2, 30, 0)
                .single()
                .context("next day")?
                .timestamp_millis()
        )
    );
    Ok(())
}

#[test]
fn durable_claim_owner_archive_trash_stale_draft_and_reopen() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut draft = PersonalNote::new("1001")?;
    draft.title = "Giữ nội dung".into();
    draft.archived = true;
    draft.reminder = Some(reminder(NoteRepeat::Daily));
    let saved = notes.save(&draft, at(1, 7))?;
    let mut trash = draft.clone();
    trash.deleted_at_ms = Some(at(1, 7));
    notes.save(&trash, at(1, 7))?;
    let other = PersonalNotes::new(&db.conn, "1002")?;
    let mut foreign = PersonalNote::new("1002")?;
    foreign.reminder = Some(reminder(NoteRepeat::Daily));
    other.save(&foreign, at(1, 7))?;
    let claims = notes.claim_due_reminders(at(16, 9), &Utc)?;
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].account_id, "1001");
    assert_eq!(Some(claims[0].item_id), saved.id);
    let mut edited = saved.clone();
    edited.body = "Nội dung đang sửa".into();
    let edited = notes.save(&edited, at(16, 10))?;
    assert!(notes.save(&saved, at(16, 10)).is_err());
    let reopened = PersonalNotes::new(&db.conn, "1001")?;
    assert_eq!(reopened.claim_due_reminders(at(16, 10), &Utc)?, claims);
    assert!(reopened.acknowledge_reminder(&claims[0], at(16, 10))?);
    assert!(!reopened.acknowledge_reminder(&claims[0], at(16, 10))?);
    assert!(reopened.claim_due_reminders(at(16, 10), &Utc)?.is_empty());
    let loaded = reopened.load(claims[0].item_id)?.context("saved note")?;
    assert_eq!(loaded.title, saved.title);
    assert_eq!(loaded.updated_at_ms, edited.updated_at_ms);
    assert_eq!(loaded.body, edited.body);
    assert_eq!(loaded.revision, edited.revision);
    assert_eq!(loaded.reminder, saved.reminder);
    assert!(loaded.archived);
    assert_eq!(reopened.claim_due_reminders(at(17, 8), &Utc)?.len(), 1);
    assert_eq!(other.claim_due_reminders(at(16, 9), &Utc)?.len(), 1);
    Ok(())
}

#[test]
fn claim_failure_rolls_back_entire_batch_and_retry_is_durable() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    for _ in 0..2 {
        let mut draft = PersonalNote::new("1001")?;
        draft.reminder = Some(reminder(NoteRepeat::Once));
        notes.save(&draft, at(1, 7))?;
    }
    db.conn.execute_batch("CREATE TRIGGER fail_claim BEFORE INSERT ON personal_note_reminder_deliveries WHEN NEW.note_id=2 BEGIN SELECT RAISE(ABORT,'fake failure'); END;")?;
    assert!(notes.claim_due_reminders(at(16, 9), &Utc).is_err());
    assert_eq!(
        notes
            .load(1)?
            .context("note")?
            .reminder
            .context("reminder")?
            .last_delivered_at_ms,
        None
    );
    assert_eq!(
        db.conn.query_row(
            "SELECT COUNT(*) FROM personal_note_reminder_deliveries",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        0
    );
    db.conn.execute_batch("DROP TRIGGER fail_claim;")?;
    let claims = notes.claim_due_reminders(at(16, 9), &Utc)?;
    assert_eq!(claims.len(), 2);
    assert_eq!(notes.claim_due_reminders(at(17, 9), &Utc)?, claims);
    for claim in claims {
        assert!(notes.acknowledge_reminder(&claim, at(17, 9))?);
    }
    assert!(notes.claim_due_reminders(at(17, 9), &Utc)?.is_empty());
    Ok(())
}

#[test]
fn claim_batch_bound_and_invalid_metadata_fail_closed() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    for _ in 0..51 {
        let mut draft = PersonalNote::new("1001")?;
        draft.reminder = Some(reminder(NoteRepeat::Once));
        notes.save(&draft, at(1, 7))?;
    }
    let first = notes.claim_due_reminders(at(16, 9), &Utc)?;
    assert_eq!(first.len(), 48);
    assert_eq!(notes.claim_due_reminders(at(16, 9), &Utc)?, first);
    for claim in first {
        assert!(notes.acknowledge_reminder(&claim, at(16, 9))?);
    }
    let second = notes.claim_due_reminders(at(16, 9), &Utc)?;
    assert_eq!(second.len(), 3);
    for claim in second {
        assert!(notes.acknowledge_reminder(&claim, at(16, 9))?);
    }
    assert!(notes.claim_due_reminders(at(16, 9), &Utc)?.is_empty());
    db.conn.execute(
        "UPDATE personal_notes SET reminder_json='broken' WHERE id=1",
        [],
    )?;
    assert!(notes.claim_due_reminders(at(17, 9), &Utc).is_err());
    assert!(notes.claim_due_reminders(-1, &Utc).is_err());
    db.conn.execute_batch("BEGIN")?;
    assert!(notes.claim_due_reminders(at(17, 9), &Utc).is_err());
    db.conn.execute_batch("ROLLBACK")?;
    Ok(())
}

#[test]
fn pending_delivery_survives_dirty_autosave_and_delayed_ack_skips_backlog() -> Result<()> {
    use zalo_rust::note_draft::NoteDraft;
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut note = PersonalNote::new("1001")?;
    note.reminder = Some(reminder(NoteRepeat::Daily));
    let saved = notes.save(&note, at(1, 7))?;
    let mut draft = NoteDraft::new(saved.clone());
    draft.note.body = "Đang gõ trước lúc nhắc".into();
    draft.changed(1000);
    let claim = notes.claim_due_reminders(at(1, 9), &Utc)?.remove(0);
    assert_eq!(notes.load(claim.item_id)?.context("note")?, saved);
    draft.flush("1001", |n| notes.save(n, at(2, 9)))?;
    assert!(!draft.dirty);
    let reopened = PersonalNotes::new(&db.conn, "1001")?;
    assert_eq!(
        reopened.claim_due_reminders(at(16, 9), &Utc)?,
        vec![claim.clone()]
    );
    assert_eq!(
        reopened
            .load_reminder_delivery(&claim)?
            .context("pending")?
            .body,
        draft.note.body
    );
    assert!(reopened.acknowledge_reminder(&claim, at(16, 9))?);
    assert!(reopened.load_reminder_delivery(&claim)?.is_none());
    draft.note.title = "Sửa tiếp sau xác nhận".into();
    draft.changed(2000);
    draft.flush("1001", |n| notes.save(n, at(16, 10)))?;
    assert!(notes.claim_due_reminders(at(16, 10), &Utc)?.is_empty());
    assert!(notes.claim_due_reminders(at(1, 7), &Utc)?.is_empty());
    let next = notes.claim_due_reminders(at(17, 8), &Utc)?.remove(0);
    assert_ne!(next.delivery_id, claim.delivery_id);
    assert!(!notes.acknowledge_reminder(&claim, at(17, 9))?);
    assert_eq!(notes.claim_due_reminders(at(17, 9), &Utc)?, vec![next]);
    Ok(())
}

#[test]
fn schedule_change_cancel_trash_and_identical_rearm_reject_old_delivery() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut note = PersonalNote::new("1001")?;
    note.reminder = Some(reminder(NoteRepeat::Once));
    let mut saved = notes.save(&note, at(1, 7))?;
    let old = notes.claim_due_reminders(at(1, 9), &Utc)?.remove(0);
    saved.reminder.as_mut().context("reminder")?.due_at_ms = at(2, 8);
    saved = notes.save(&saved, at(1, 10))?;
    assert!(notes.load_reminder_delivery(&old)?.is_none());
    assert!(!notes.acknowledge_reminder(&old, at(1, 10))?);
    assert!(notes.claim_due_reminders(at(1, 10), &Utc)?.is_empty());
    let next = notes.claim_due_reminders(at(2, 8), &Utc)?.remove(0);
    saved.reminder = None;
    saved = notes.save(&saved, at(2, 9))?;
    assert!(!notes.acknowledge_reminder(&next, at(2, 9))?);
    saved.reminder = Some(reminder(NoteRepeat::Once));
    saved = notes.save(&saved, at(2, 9))?;
    let rearmed = notes.claim_due_reminders(at(2, 9), &Utc)?.remove(0);
    assert_ne!(rearmed.delivery_id, old.delivery_id);
    assert!(!notes.acknowledge_reminder(&old, at(2, 9))?);
    saved.deleted_at_ms = Some(at(2, 10));
    saved = notes.save(&saved, at(2, 10))?;
    assert!(notes.load_reminder_delivery(&rearmed)?.is_none());
    assert!(!notes.acknowledge_reminder(&rearmed, at(2, 10))?);
    saved.deleted_at_ms = None;
    let restored = notes.save(&saved, at(3, 7))?;
    assert!(restored.reminder.is_none());
    assert!(notes.claim_due_reminders(at(3, 9), &Utc)?.is_empty());
    Ok(())
}

#[test]
fn ack_failure_guards_and_clock_rollback_keep_pending_token() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut note = PersonalNote::new("1001")?;
    note.reminder = Some(reminder(NoteRepeat::Once));
    notes.save(&note, at(1, 7))?;
    let claim = notes.claim_due_reminders(at(1, 9), &Utc)?.remove(0);
    let foreign = PersonalNotes::new(&db.conn, "1002")?;
    assert!(foreign.acknowledge_reminder(&claim, at(1, 10)).is_err());
    assert!(foreign.load_reminder_delivery(&claim).is_err());
    let mut forged = claim.clone();
    forged.claimed_at_ms += 1;
    assert!(!notes.acknowledge_reminder(&forged, at(1, 10))?);
    assert!(notes.load_reminder_delivery(&forged)?.is_none());
    assert!(notes.acknowledge_reminder(&claim, -1).is_err());
    db.conn.execute_batch("BEGIN")?;
    assert!(notes.acknowledge_reminder(&claim, at(1, 10)).is_err());
    assert!(notes.load_reminder_delivery(&claim).is_err());
    db.conn.execute_batch("ROLLBACK; CREATE TRIGGER fail_ack BEFORE UPDATE ON personal_note_reminder_deliveries BEGIN SELECT RAISE(ABORT,'fake failure'); END;")?;
    assert!(notes.acknowledge_reminder(&claim, at(1, 10)).is_err());
    assert_eq!(
        notes.claim_due_reminders(at(2, 9), &Utc)?,
        vec![claim.clone()]
    );
    db.conn.execute_batch("DROP TRIGGER fail_ack")?;
    assert!(notes.acknowledge_reminder(&claim, at(1, 7))?);
    assert!(notes.claim_due_reminders(at(2, 9), &Utc)?.is_empty());
    Ok(())
}

#[test]
fn failed_schedule_save_rolls_back_pending_invalidation_and_legacy_marker_is_respected(
) -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut note = PersonalNote::new("1001")?;
    note.reminder = Some(reminder(NoteRepeat::Once));
    let saved = notes.save(&note, at(1, 7))?;
    let claim = notes.claim_due_reminders(at(1, 9), &Utc)?.remove(0);
    let mut changed = saved.clone();
    changed.reminder = None;
    changed.label_ids = vec![i64::MAX];
    assert!(notes.save(&changed, at(1, 10)).is_err());
    assert_eq!(notes.load(claim.item_id)?.context("note")?, saved);
    assert_eq!(
        notes.claim_due_reminders(at(1, 10), &Utc)?,
        vec![claim.clone()]
    );
    assert!(notes.load_reminder_delivery(&claim)?.is_some());
    zalo_rust::personal_notes::ensure_schema(&db.conn)?;
    assert_eq!(
        notes.claim_due_reminders(at(1, 10), &Utc)?,
        vec![claim.clone()]
    );
    assert!(notes.acknowledge_reminder(&claim, at(1, 10))?);
    let mut legacy = PersonalNote::new("1001")?;
    let mut schedule = reminder(NoteRepeat::Daily);
    schedule.last_delivered_at_ms = Some(at(16, 9));
    legacy.reminder = Some(schedule);
    let legacy = notes.save(&legacy, at(16, 9))?;
    assert!(notes.claim_due_reminders(at(16, 10), &Utc)?.is_empty());
    let next = notes.claim_due_reminders(at(17, 8), &Utc)?;
    assert_eq!(next.len(), 1);
    assert_eq!(Some(next[0].item_id), legacy.id);
    Ok(())
}
