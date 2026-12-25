//! Quick-note upgrades of the notes board: secondary filters, edit caption, manual order,
//! paper colors and desktop stickies.

use anyhow::Result;
use chrono::{Local, TimeZone};
use zalo_rust::{
    ui_core::tokens::{contrast_ratio, fixed::note_paper},
    note_filter::{edited_caption, keyboard_target, moved, KeyStep, NoteFilter, NoteFlag},
    personal_notes::{
        self, ChecklistItem, MessageSource, NoteColor, NoteReminder, NoteRepeat, NoteView,
        PersonalNote, PersonalNotes, StickyPlacement,
    },
    store::MessageStore,
};

const ACCOUNT: &str = "1001";

fn saved(notes: &PersonalNotes, title: &str, now_ms: i64) -> Result<PersonalNote> {
    let mut note = PersonalNote::new(ACCOUNT)?;
    note.title = title.into();
    notes.save(&note, now_ms)
}

fn titles(notes: &PersonalNotes) -> Result<Vec<String>> {
    Ok(notes
        .list(NoteView::All, "", &[])?
        .into_iter()
        .map(|note| note.title)
        .collect())
}

fn id(note: &PersonalNote) -> Result<i64> {
    note.id.ok_or_else(|| anyhow::anyhow!("missing test note id"))
}

#[test]
fn filter_needs_every_toggle_and_counts_them() -> Result<()> {
    let mut note = PersonalNote::new(ACCOUNT)?;
    let mut filter = NoteFilter::default();
    assert!(filter.matches(&note));
    assert_eq!(filter.active_count(), 0);

    filter.set(NoteFlag::Checklist, true);
    filter.set(NoteFlag::Pinned, true);
    filter.set(NoteFlag::Pinned, true);
    assert_eq!(filter.active_count(), 2);
    assert!(!filter.matches(&note));

    note.checklist.push(ChecklistItem::default());
    assert!(!filter.matches(&note));
    note.pinned = true;
    assert!(filter.matches(&note));

    filter.set(NoteFlag::FromMessage, true);
    assert!(!filter.matches(&note));
    note.source = Some(MessageSource {
        thread_id: "t".into(),
        message_id: "m".into(),
        file_id: None,
        display_name: "Tin".into(),
    });
    assert!(filter.matches(&note));

    filter.set(NoteFlag::Reminder, true);
    assert!(!filter.matches(&note));
    note.reminder = Some(NoteReminder {
        due_at_ms: 1,
        repeat: NoteRepeat::Once,
        last_delivered_at_ms: None,
    });
    assert!(filter.matches(&note));

    filter.set(NoteFlag::Attachment, true);
    assert!(!filter.matches(&note));
    filter.set(NoteFlag::Attachment, false);
    assert!(filter.is_on(NoteFlag::Reminder) && !filter.is_on(NoteFlag::Attachment));

    filter.clear();
    assert_eq!(filter.active_count(), 0);
    assert!(NoteFlag::ALL.iter().all(|flag| !flag.label().is_empty()));
    Ok(())
}

#[test]
fn edited_caption_shortens_by_distance() -> Result<()> {
    let now = Local
        .with_ymd_and_hms(2026, 12, 18, 15, 0, 0)
        .single()
        .ok_or_else(|| anyhow::anyhow!("bad test time"))?;
    let at = |y, m, d, h, min| {
        Local
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .single()
            .map(|time| time.timestamp_millis())
            .ok_or_else(|| anyhow::anyhow!("bad test time"))
    };
    assert_eq!(edited_caption(at(2026, 12, 18, 9, 5)?, now).as_deref(), Some("Sửa 09:05"));
    assert_eq!(edited_caption(at(2026, 12, 2, 9, 5)?, now).as_deref(), Some("Sửa 02/12"));
    assert_eq!(edited_caption(at(2025, 1, 31, 9, 5)?, now).as_deref(), Some("Sửa 31/01/2025"));
    assert_eq!(edited_caption(0, now), None);
    Ok(())
}

#[test]
fn reorder_helpers_move_within_bounds() {
    assert_eq!(moved(&[1, 2, 3, 4], 0, 2), vec![2, 3, 1, 4]);
    assert_eq!(moved(&[1, 2, 3, 4], 3, 0), vec![4, 1, 2, 3]);
    assert_eq!(moved(&[1, 2], 5, 0), vec![1, 2]);

    assert_eq!(keyboard_target(0, 5, 3, KeyStep::Previous), None);
    assert_eq!(keyboard_target(0, 5, 3, KeyStep::Next), Some(1));
    assert_eq!(keyboard_target(4, 5, 3, KeyStep::Next), None);
    assert_eq!(keyboard_target(4, 5, 3, KeyStep::Up), Some(1));
    assert_eq!(keyboard_target(1, 5, 3, KeyStep::Up), Some(0));
    assert_eq!(keyboard_target(1, 5, 3, KeyStep::Down), Some(4));
    assert_eq!(keyboard_target(4, 5, 3, KeyStep::Down), None);
    assert_eq!(keyboard_target(2, 5, 1, KeyStep::Down), Some(3));
    assert_eq!(keyboard_target(0, 0, 3, KeyStep::Next), None);
}

#[test]
fn manual_order_survives_edits_and_keeps_revisions() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, ACCOUNT)?;
    let a = saved(&notes, "A", 1_000)?;
    let b = saved(&notes, "B", 2_000)?;
    let c = saved(&notes, "C", 3_000)?;
    assert_eq!(titles(&notes)?, ["C", "B", "A"]);

    notes.set_order(&[id(&a)?, id(&c)?, id(&b)?])?;
    assert_eq!(titles(&notes)?, ["A", "C", "B"]);
    let loaded = notes
        .load(id(&a)?)?
        .ok_or_else(|| anyhow::anyhow!("missing note"))?;
    assert_eq!(loaded.revision, a.revision, "ordering must not invalidate open drafts");

    let mut edited = notes
        .load(id(&b)?)?
        .ok_or_else(|| anyhow::anyhow!("missing note"))?;
    edited.body = "đã sửa".into();
    notes.save(&edited, 9_000)?;
    assert_eq!(titles(&notes)?, ["A", "C", "B"], "a sorted note stays put when edited");

    saved(&notes, "D", 10_000)?;
    assert_eq!(titles(&notes)?, ["D", "A", "C", "B"], "new notes start on top");

    let mut pinned = notes
        .load(id(&b)?)?
        .ok_or_else(|| anyhow::anyhow!("missing note"))?;
    pinned.pinned = true;
    notes.save(&pinned, 11_000)?;
    assert_eq!(titles(&notes)?, ["B", "D", "A", "C"]);

    assert!(notes.set_order(&[id(&a)?, 999_999]).is_err());
    notes.set_order(&[])?;
    Ok(())
}

#[test]
fn sort_key_column_is_added_to_older_databases() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    PersonalNotes::new(&db.conn, ACCOUNT)?;
    db.conn
        .execute_batch("ALTER TABLE personal_notes DROP COLUMN sort_key;")?;
    personal_notes::ensure_schema(&db.conn)?;
    personal_notes::ensure_schema(&db.conn)?;
    let notes = PersonalNotes::new(&db.conn, ACCOUNT)?;
    let a = saved(&notes, "A", 1_000)?;
    let b = saved(&notes, "B", 2_000)?;
    notes.set_order(&[id(&a)?, id(&b)?])?;
    assert_eq!(titles(&notes)?, ["A", "B"]);
    Ok(())
}

#[test]
fn undo_of_trash_brings_back_the_reminder() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, ACCOUNT)?;
    let mut note = PersonalNote::new(ACCOUNT)?;
    note.title = "Họp".into();
    note.reminder = Some(NoteReminder {
        due_at_ms: 50_000,
        repeat: NoteRepeat::Weekly,
        last_delivered_at_ms: None,
    });
    let before = notes.save(&note, 1_000)?;

    let mut trashed = before.clone();
    trashed.deleted_at_ms = Some(2_000);
    let after = notes.save(&trashed, 2_000)?;
    assert!(after.reminder.is_none());

    let current = notes
        .load(id(&before)?)?
        .ok_or_else(|| anyhow::anyhow!("missing note"))?;
    assert_eq!(current.revision, after.revision);
    let mut restored = before.clone();
    restored.revision = current.revision;
    let restored = notes.save(&restored, 3_000)?;
    assert_eq!(restored.deleted_at_ms, None);
    assert_eq!(restored.reminder, before.reminder);
    assert_eq!(titles(&notes)?, ["Họp"]);
    Ok(())
}

#[test]
fn paper_colors_load_old_names_and_stay_readable() -> Result<()> {
    assert_eq!(serde_json::from_str::<NoteColor>("\"Purple\"")?, NoteColor::Purple);
    assert_eq!(serde_json::from_str::<NoteColor>("\"Default\"")?, NoteColor::Default);
    assert_eq!(serde_json::to_string(&NoteColor::Teal)?, "\"Teal\"");
    assert!(note_paper(NoteColor::Default).is_none());
    let mut names = std::collections::HashSet::new();
    for color in NoteColor::PICKER {
        assert!(names.insert(color.name()), "duplicate name {}", color.name());
        if color == NoteColor::Default {
            continue;
        }
        let paper = note_paper(color).ok_or_else(|| anyhow::anyhow!("missing paper"))?;
        let light = contrast_ratio(paper.light_text, paper.light_bg);
        let dark = contrast_ratio(paper.dark_text, paper.dark_bg);
        assert!(light >= 4.5, "{} light contrast {light}", color.name());
        assert!(dark >= 4.5, "{} dark contrast {dark}", color.name());
    }
    assert_eq!(names.len(), 13);
    Ok(())
}

#[test]
fn stickies_round_trip_and_leave_with_the_note() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, ACCOUNT)?;
    let other = PersonalNotes::new(&db.conn, "2002")?;
    let a = saved(&notes, "A", 1_000)?;
    let b = saved(&notes, "B", 2_000)?;
    let place = |note: &PersonalNote, x: f32| -> Result<StickyPlacement> {
        Ok(StickyPlacement {
            note_id: id(note)?,
            x,
            y: 40.0,
            width: 10.0,
            height: f32::NAN,
            on_top: true,
        })
    };
    notes.save_sticky(place(&a, 100.0)?)?;
    notes.save_sticky(place(&b, 300.0)?)?;
    notes.save_sticky(place(&a, 120.0)?)?;
    other.save_sticky(place(&a, 1.0)?)?;
    let stickies = notes.stickies()?;
    assert_eq!(stickies.len(), 2);
    assert_eq!(stickies[0].note_id, id(&a)?);
    assert_eq!(stickies[0].x, 120.0);
    assert_eq!(stickies[0].width, StickyPlacement::MIN_WIDTH);
    assert_eq!(stickies[0].height, StickyPlacement::DEFAULT_HEIGHT);
    assert!(other.stickies()?.is_empty(), "stickies are per account");

    let mut trashed = notes
        .load(id(&b)?)?
        .ok_or_else(|| anyhow::anyhow!("missing note"))?;
    trashed.deleted_at_ms = Some(5_000);
    let trashed = notes.save(&trashed, 5_000)?;
    assert_eq!(notes.stickies()?.len(), 1, "trashed notes leave the desktop");
    notes.delete_permanently(id(&b)?, trashed.revision)?;

    notes.remove_sticky(id(&a)?)?;
    assert!(notes.stickies()?.is_empty());
    Ok(())
}
