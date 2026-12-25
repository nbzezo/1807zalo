//! One-line task composer: dates, times, labels and priority are taken out of the title.

use chrono::{NaiveDate, NaiveTime};
use zalo_rust::ui_core::task_quick_add::{parse, parse_at, QuickTask};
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

fn at(h: u32, m: u32) -> chrono::NaiveDateTime {
    today().and_time(time(h, m))
}

fn read(line: &str, now: chrono::NaiveDateTime) -> QuickTask {
    parse_at(line, now, &[], true)
}

#[test]
fn relative_minutes_hours_days_and_weeks() {
    let soon = read("Gọi lại 30 phút nữa", at(10, 15));
    assert_eq!(soon.title, "Gọi lại");
    assert_eq!((soon.date, soon.time), (Some(today()), Some(time(10, 45))));
    let late = read("Gửi mail sau 2 tiếng", at(23, 0));
    assert_eq!((late.date, late.time), (Some(date(2026, 12, 19)), Some(time(1, 0))));
    let days = read("Nhắc khách 3 ngày nữa", at(8, 0));
    assert_eq!((days.date, days.time), (Some(date(2026, 12, 21)), None));
    assert_eq!(read("x sau 2 tuần", at(8, 0)).date, Some(date(2027, 1, 1)));
    assert_eq!(read("Mua 3 ngày", at(8, 0)).title, "Mua 3 ngày");
}

#[test]
fn day_after_tomorrow_and_next_week_weekdays() {
    assert_eq!(read("a mốt", at(8, 0)).date, Some(date(2026, 12, 20)));
    assert_eq!(read("a ngày mốt", at(8, 0)).date, Some(date(2026, 12, 20)));
    assert_eq!(read("a chủ nhật", at(8, 0)).date, Some(date(2026, 12, 20)));
    let next = read("Họp thứ 6 tuần sau", at(8, 0));
    assert_eq!(next.title, "Họp");
    assert_eq!(next.date, Some(date(2026, 12, 25)));
    assert_eq!(read("Họp t2 tuần tới", at(8, 0)).date, Some(date(2026, 12, 21)));
}

#[test]
fn spoken_times_and_parts_of_day() {
    let spoken = read("Họp lúc 9 giờ 30", at(8, 0));
    assert_eq!((spoken.title.as_str(), spoken.time), ("Họp", Some(time(9, 30))));
    assert_eq!(read("Họp 14 giờ", at(8, 0)).time, Some(time(14, 0)));
    assert_eq!(read("Gọi chiều 3h", at(8, 0)).time, Some(time(15, 0)));
    assert_eq!(read("Gọi 3h chiều", at(8, 0)).time, Some(time(15, 0)));
    assert_eq!(read("Gọi sáng 9h", at(8, 0)).time, Some(time(9, 0)));
    let tonight = read("Xem phim tối nay", at(8, 0));
    assert_eq!((tonight.title.as_str(), tonight.date, tonight.time), ("Xem phim", Some(today()), Some(time(20, 0))));
    let morning = read("Chạy bộ sáng mai", at(8, 0));
    assert_eq!((morning.date, morning.time), (Some(date(2026, 12, 19)), Some(time(9, 0))));
    let friday = read("Nộp thứ 6 chiều", at(8, 0));
    assert_eq!((friday.title.as_str(), friday.time), ("Nộp", Some(time(14, 0))));
    assert_eq!(read("Sáng tạo nội dung", at(8, 0)).title, "Sáng tạo nội dung");
}

#[test]
fn unaccented_lines_and_ambiguous_words() {
    let plain = read("goi khach ngay mai 9 gio", at(8, 0));
    assert_eq!((plain.title.as_str(), plain.date, plain.time), ("goi khach", Some(date(2026, 12, 19)), Some(time(9, 0))));
    assert_eq!(read("hop thu 6 tuan sau", at(8, 0)).date, Some(date(2026, 12, 25)));
    assert_eq!(read("goi lai 30 phut nua", at(8, 0)).time, Some(time(8, 30)));
    assert_eq!(read("xem phim toi nay", at(8, 0)).time, Some(time(20, 0)));
    let accented = read("Gọi một lần thu tiền", at(8, 0));
    assert_eq!(accented.title, "Gọi một lần thu tiền");
    assert_eq!(accented.date, None);
}

#[test]
fn passed_time_today_means_tomorrow_and_explicit_dates_stay() {
    let past = read("Gọi 8h", at(10, 0));
    assert_eq!(past.due_at(at(10, 0), time(9, 0)), Some(date(2026, 12, 19).and_time(time(8, 0))));
    let ahead = read("Gọi 11h", at(10, 0));
    assert_eq!(ahead.due_at(at(10, 0), time(9, 0)), Some(today().and_time(time(11, 0))));
    let explicit = read("Gọi hôm nay 8h", at(10, 0));
    assert_eq!(explicit.due_at(at(10, 0), time(9, 0)), Some(today().and_time(time(8, 0))));
}

#[test]
fn not_a_date_keeps_every_word() {
    let kept = parse_at("Đọc sách Ngày mai 9h #khách !cao", at(8, 0), &LABELS, false);
    assert_eq!(kept.title, "Đọc sách Ngày mai 9h");
    assert!(!kept.has_when());
    assert_eq!(kept.label_ids, vec![7]);
    assert_eq!(kept.priority, Some(TaskPriority::High));
}
