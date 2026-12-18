use zalo_rust::chat::{merge_thread_into, ChatMessage, Thread};
use zalo_rust::message_model::DeliveryState;
use zalo_rust::outgoing::{
    can_retry, confirm, echo_id, failure_state, insert_echo, is_unconfirmed, mark_unsent,
    sent_message, take_unsent, thread_of, FailureOutcome,
};
use zalo_rust::session::SessionError;
use zalo_rust::store::{persist_threads, MessageStore};

const CLIENT: &str = "1796926849554";
const SERVER: &str = "7000000000001";

fn incoming(id: &str, ts: i64) -> ChatMessage {
    ChatMessage {
        id: id.into(),
        sender: "Synthetic".into(),
        text: "chào".into(),
        time: "08:00".into(),
        ts,
        ..Default::default()
    }
}

fn thread_with(messages: Vec<ChatMessage>) -> Thread {
    Thread {
        id: "100".into(),
        name: "Synthetic".into(),
        messages,
        ..Default::default()
    }
}

fn with_echo(text: &str) -> Thread {
    let mut thread = thread_with(vec![incoming("6000000000001", 1_000)]);
    insert_echo(&mut thread, sent_message(CLIENT, "", text.into(), None));
    thread
}

/// The copy of our own message that arrives over the socket.
fn socket_copy(server_id: &str, client_id: &str, text: &str, ts: i64) -> ChatMessage {
    ChatMessage {
        id: server_id.into(),
        client_message_id: client_id.into(),
        is_outgoing: true,
        delivery: DeliveryState::ServerAccepted,
        ..incoming(server_id, ts)
    }
    .with_text(text)
}

trait WithText {
    fn with_text(self, text: &str) -> Self;
}
impl WithText for ChatMessage {
    fn with_text(mut self, text: &str) -> Self {
        self.text = text.into();
        self
    }
}

#[test]
fn echo_is_shown_as_pending_at_the_end() {
    let thread = with_echo("xin chào\nbạn");
    let echo = thread.messages.last().expect("echo");
    assert_eq!(echo.id, echo_id(CLIENT));
    assert_eq!(echo.delivery, DeliveryState::Pending);
    assert!(echo.is_outgoing && is_unconfirmed(echo) && !can_retry(echo));
    assert_eq!(thread.preview, "xin chào bạn");
}

#[test]
fn echo_stays_last_when_the_local_clock_is_behind() {
    let future = 9_000_000_000_000;
    let mut thread = thread_with(vec![incoming("6000000000001", future)]);
    insert_echo(&mut thread, sent_message(CLIENT, "", "một".into(), None));
    insert_echo(&mut thread, sent_message("1796926849555", "", "hai".into(), None));
    let order: Vec<i64> = thread.messages.iter().map(|m| m.ts).collect();
    assert_eq!(order, [future, future + 1, future + 2]);

    confirm(&mut thread, sent_message(CLIENT, SERVER, "một".into(), None));
    let texts: Vec<&str> = thread.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(texts, ["chào", "một", "hai"]);
}

#[test]
fn server_answer_replaces_the_echo() {
    let mut thread = with_echo("một");
    confirm(&mut thread, sent_message(CLIENT, SERVER, "một".into(), None));
    assert_eq!(thread.messages.len(), 2);
    assert_eq!(thread.messages[1].id, SERVER);
    assert_eq!(thread.messages[1].delivery, DeliveryState::ServerAccepted);
}

#[test]
fn server_answer_without_an_id_confirms_the_echo() {
    let mut thread = with_echo("một");
    confirm(&mut thread, sent_message(CLIENT, "", "một".into(), None));
    assert_eq!(thread.messages.len(), 2);
    assert!(!is_unconfirmed(&thread.messages[1]));
}

#[test]
fn socket_copy_before_the_answer_gives_one_bubble() {
    for client_id in [CLIENT, ""] {
        let mut thread = with_echo("một");
        let copy = thread_with(vec![socket_copy(SERVER, client_id, "một", 5_000)]);
        merge_thread_into(&mut thread, copy, false);
        confirm(&mut thread, sent_message(CLIENT, SERVER, "một".into(), None));
        let sent: Vec<_> = thread.messages.iter().filter(|m| m.is_outgoing).collect();
        assert_eq!(sent.len(), 1, "client id {client_id:?}");
        assert_eq!(sent[0].id, SERVER);
        assert!(!is_unconfirmed(sent[0]));
    }
}

#[test]
fn socket_copy_after_the_answer_gives_one_bubble() {
    let mut thread = with_echo("một");
    confirm(&mut thread, sent_message(CLIENT, SERVER, "một".into(), None));
    let copy = thread_with(vec![socket_copy(SERVER, CLIENT, "một", 5_000)]);
    merge_thread_into(&mut thread, copy, false);
    assert_eq!(thread.messages.iter().filter(|m| m.is_outgoing).count(), 1);
}

#[test]
fn send_without_an_echo_is_still_added() {
    let mut thread = thread_with(vec![]);
    confirm(&mut thread, sent_message(CLIENT, SERVER, "một".into(), None));
    assert_eq!(thread.messages.len(), 1);
    assert_eq!(thread.messages[0].delivery, DeliveryState::ServerAccepted);
}

#[test]
fn failure_marks_only_its_own_echo() {
    let mut thread = with_echo("một");
    insert_echo(&mut thread, sent_message("1796926849555", "", "hai".into(), None));
    let outcome = mark_unsent(&mut thread, CLIENT, DeliveryState::Failed);
    assert_eq!(outcome, FailureOutcome::Marked);
    assert_eq!(thread.messages[1].delivery, DeliveryState::Failed);
    assert_eq!(thread.messages[2].delivery, DeliveryState::Pending);
    assert!(can_retry(&thread.messages[1]));
}

#[test]
fn late_error_does_not_undo_a_delivered_message() {
    let mut thread = with_echo("một");
    let copy = thread_with(vec![socket_copy(SERVER, CLIENT, "một", 5_000)]);
    merge_thread_into(&mut thread, copy, false);
    let outcome = mark_unsent(&mut thread, CLIENT, DeliveryState::DeliveryUnknown);
    assert_eq!(outcome, FailureOutcome::AlreadyConfirmed);
    assert_eq!(thread.messages[1].delivery, DeliveryState::ServerAccepted);
    assert_eq!(
        mark_unsent(&mut thread, "", DeliveryState::Failed),
        FailureOutcome::NotShown
    );
}

#[test]
fn an_unsent_message_never_turns_into_read() {
    let mut thread = with_echo("một");
    mark_unsent(&mut thread, CLIENT, DeliveryState::Failed);
    let later = thread.messages[1].ts + 60_000;
    let reply = thread_with(vec![incoming("7000000000009", later)]);
    merge_thread_into(&mut thread, reply, false);
    assert_eq!(thread.messages[1].delivery, DeliveryState::Failed);
}

#[test]
fn only_a_finished_send_can_be_taken_back() {
    let mut thread = with_echo("một");
    let id = echo_id(CLIENT);
    assert!(take_unsent(&mut thread, &id).is_none());
    mark_unsent(&mut thread, CLIENT, DeliveryState::DeliveryUnknown);
    let taken = take_unsent(&mut thread, &id).expect("failed echo");
    assert_eq!(taken.text, "một");
    assert_eq!(thread.messages.len(), 1);
    assert_eq!(thread.preview, "chào");
}

#[test]
fn reply_echo_keeps_the_quote() {
    let quoted = incoming("6000000000001", 1_000);
    let echo = sent_message(CLIENT, "", "ok".into(), Some(&quoted));
    assert_eq!(echo.reply_to_id.as_deref(), Some("6000000000001"));
    assert_eq!(echo.reply_to_sender.as_deref(), Some("Synthetic"));
    assert_eq!(echo.reply_to_text.as_deref(), Some("chào"));
}

#[test]
fn unconfirmed_messages_are_not_stored() {
    let mut store = MessageStore::open(":memory:").expect("store");
    let mut thread = with_echo("một");
    assert_eq!(persist_threads(&mut store, &[thread.clone()]).expect("persist"), 1);
    confirm(&mut thread, sent_message(CLIENT, SERVER, "một".into(), None));
    assert_eq!(persist_threads(&mut store, &[thread]).expect("persist"), 1);
}

#[test]
fn a_refusal_is_certain_and_a_lost_answer_is_not() {
    let refused = anyhow::Error::from(SessionError::new(114, "refused"));
    assert_eq!(failure_state(&refused), DeliveryState::Failed);
    assert_eq!(failure_state(&anyhow::anyhow!("chưa đăng nhập")), DeliveryState::Failed);
    let server_fault = anyhow::anyhow!("HTTP 502 Bad Gateway from synthetic: ");
    assert_eq!(failure_state(&server_fault), DeliveryState::DeliveryUnknown);
    let never_built = reqwest::Client::new().get("not a url").build().expect_err("bad url");
    assert_eq!(failure_state(&never_built.into()), DeliveryState::Failed);
}

#[test]
fn a_timeout_after_sending_is_uncertain() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
    let url = format!("http://{}/", listener.local_addr().expect("addr"));
    let error = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
        .block_on(async {
            reqwest::Client::builder()
                .no_proxy()
                .timeout(std::time::Duration::from_millis(200))
                .build()
                .expect("client")
                .post(url)
                .body("x")
                .send()
                .await
        })
        .expect_err("no answer");
    let error = anyhow::Error::new(error).context("request failed");
    assert_eq!(failure_state(&error), DeliveryState::DeliveryUnknown);
}

#[test]
fn an_answer_finds_its_echo_after_the_thread_id_changed() {
    let mut merged = with_echo("một");
    merged.id = "200".into();
    let mut threads = vec![thread_with(vec![]), merged];
    threads[0].id = "300".into();
    let found = thread_of(&mut threads, "100", CLIENT).map(|t| t.id.clone());
    assert_eq!(found.as_deref(), Some("200"));
    assert!(thread_of(&mut threads, "100", "1").is_none());
    assert!(thread_of(&mut threads, "300", CLIENT).is_some_and(|t| t.id == "300"));
}
