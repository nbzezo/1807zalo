//! One-line task composer: dates, times, labels and priority are taken out of the title.

use chrono::{NaiveDate, NaiveTime};
use zalo_rust::gui::task_quick_add::{parse, QuickTask};
use zalo_rust::personal_tasks::TaskPriority;

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap_or_default()
}

fn time(h: u32, m: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(h, m, 0).unwrap_or_default()
}

/// Friday 18/12/2026.
fn today() -> NaiveDate {
    date(2026, 12, 18)
}

const LABELS: [(i64, &str); 2] = [(7, "Khách"), (9, "Dự án A")];

#[test]
fn full_line_splits_into_fields() {
    let task = parse("Gọi khách mai 9h #khách !cao", today(), &LABELS);
    assert_eq!(
        task,
        QuickTask {
            title: "Gọi khách".into(),
            date: Some(date(2026, 12, 19)),
            time: Some(time(9, 0)),
            label_ids: vec![7],
            priority: Some(TaskPriority::High),
        }
    );
    assert_eq!(task.due(today(), time(9, 0)), Some(date(2026, 12, 19).and_time(time(9, 0))));
}

#[test]
fn plain_title_has_no_deadline() {
    let task = parse("  Viết báo cáo   tuần  ", today(), &LABELS);
    assert_eq!(task.title, "Viết báo cáo tuần");
    assert_eq!(task.due(today(), time(9, 0)), None);
}

#[test]
fn time_alone_means_today_and_date_alone_uses_fallback() {
    let at = parse("Họp 14h30", today(), &[]);
    assert_eq!(at.due(today(), time(9, 0)), Some(today().and_time(time(14, 30))));
    let on = parse("Nộp thuế 20/12", today(), &[]);
    assert_eq!(on.due(today(), time(9, 0)), Some(date(2026, 12, 20).and_time(time(9, 0))));
}

#[test]
fn past_day_month_rolls_to_next_year_and_full_dates_are_kept() {
    assert_eq!(parse("x 01/01", today(), &[]).date, Some(date(2027, 1, 1)));
    assert_eq!(parse("x 05/03/2027", today(), &[]).date, Some(date(2027, 3, 5)));
    assert_eq!(parse("x 31/02", today(), &[]).date, None);
    assert_eq!(parse("x 31/02", today(), &[]).title, "x 31/02");
}

#[test]
fn vietnamese_day_words() {
    assert_eq!(parse("a hôm nay", today(), &[]).date, Some(today()));
    assert_eq!(parse("a ngày mai", today(), &[]).date, Some(date(2026, 12, 19)));
    assert_eq!(parse("a ngày kia", today(), &[]).date, Some(date(2026, 12, 20)));
    assert_eq!(parse("a t2", today(), &[]).date, Some(date(2026, 12, 21)));
    assert_eq!(parse("a thứ sáu", today(), &[]).date, Some(date(2026, 12, 25)));
    assert_eq!(parse("a cn", today(), &[]).date, Some(date(2026, 12, 20)));
}

#[test]
fn ordinary_words_stay_in_title() {
    let name = parse("Gọi chị Mai", today(), &[]);
    assert_eq!(name.title, "Gọi chị Mai");
    assert_eq!(name.date, None);
    let words = parse("Sửa cái kia hiện nay", today(), &[]);
    assert_eq!(words.title, "Sửa cái kia hiện nay");
    assert_eq!(words.date, None);
    let number = parse("Mua 17 hộp", today(), &[]);
    assert_eq!(number.title, "Mua 17 hộp");
    assert_eq!(number.time, None);
}

#[test]
fn labels_match_case_insensitively_and_unknown_tags_stay() {
    let task = parse("Xong #dự_án_a #KHÁCH #lạ", today(), &LABELS);
    assert_eq!(task.label_ids, vec![9, 7]);
    assert_eq!(task.title, "Xong #lạ");
}

#[test]
fn priority_words_and_unknown_bang() {
    assert_eq!(parse("a !khẩn", today(), &[]).priority, Some(TaskPriority::Urgent));
    assert_eq!(parse("a !thap", today(), &[]).priority, Some(TaskPriority::Low));
    let unknown = parse("a !wow", today(), &[]);
    assert_eq!(unknown.priority, None);
    assert_eq!(unknown.title, "a !wow");
}

#[test]
fn only_first_date_and_time_count() {
    let task = parse("a mai 9h 10h", today(), &[]);
    assert_eq!(task.time, Some(time(9, 0)));
    assert_eq!(task.title, "a 10h");
}
