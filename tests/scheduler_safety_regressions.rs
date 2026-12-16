use zalo_rust::scheduler::{init_scheduler_schema, parse_custom_schedule_input};

#[test]
fn relative_time_rejects_overflow_and_preserves_normal_units() {
    let now = 1_800_000_000;
    for input in [
        "+9223372036854775807h",
        "+9223372036854775807m",
        "9223372036854775807s",
    ] {
        assert!(parse_custom_schedule_input(input, now).is_err(), "{input}");
    }
    for (input, delta) in [
        ("+30m", 1800),
        ("2h", 7200),
        ("15s", 15),
        ("2ph", 120),
        ("2p", 120),
    ] {
        assert_eq!(
            parse_custom_schedule_input(input, now).unwrap(),
            now + delta
        );
    }
    assert!(parse_custom_schedule_input("+0m", now).is_err());
    assert!(parse_custom_schedule_input("+1h", i64::MAX - 1).is_err());
}

use zalo_rust::scheduler;

#[test]
fn cancellation_rejects_claimed_messages_and_keeps_them_queued() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    init_scheduler_schema(&conn).unwrap();
    for (id, status) in [(1, "pending"), (2, "failed"), (3, "sending"), (4, "sent")] {
        conn.execute("INSERT INTO scheduled_messages(id,thread_id,text,deliver_at,created_at,status) VALUES(?1,'1','test',1,0,?2)", rusqlite::params![id, status]).unwrap();
    }
    assert!(scheduler::cancel_scheduled_message_on(&conn, 1).unwrap());
    assert!(scheduler::cancel_scheduled_message_on(&conn, 2).unwrap());
    assert!(scheduler::cancel_scheduled_message_on(&conn, 3)
        .unwrap_err()
        .to_string()
        .contains("đang được gửi"));
    assert!(!scheduler::cancel_scheduled_message_on(&conn, 4).unwrap());
    assert!(!scheduler::cancel_scheduled_message_on(&conn, 999).unwrap());
    let remaining: i64 = conn
        .query_row("SELECT count(*) FROM scheduled_messages", [], |r| r.get(0))
        .unwrap();
    assert_eq!(remaining, 2);
}
