//! Sharing a file or video sends the file itself, never its address as text.

use std::io::{Read, Write};
use std::net::TcpListener;

use zalo_rust::chat::ChatMessage;
use zalo_rust::file_forward::{file_name, is_whole, send};
use zalo_rust::message_model::MessageKind;
use zalo_rust::session::{LoginInfo, Session};

const NAME: &str = "Báo cáo tháng 12.docx";

fn document() -> ChatMessage {
    ChatMessage {
        id: "1".into(),
        text: format!("[Tập tin] {NAME}"),
        link_url: Some("https://file-1.dlfl.vn/gr/abc".into()),
        link_title: Some(NAME.into()),
        link_src: Some("Tập tin Zalo".into()),
        kind: MessageKind::File,
        ..Default::default()
    }
}

#[test]
fn files_and_videos_are_sent_again_under_their_own_name() {
    assert_eq!(file_name(&document()).as_deref(), Some(NAME));
    let no_type = ChatMessage { kind: MessageKind::Text, ..document() };
    assert_eq!(file_name(&no_type).as_deref(), Some(NAME), "a message kept without its type");
    let no_link = ChatMessage { link_url: None, ..document() };
    assert_eq!(file_name(&no_link).as_deref(), Some(NAME), "a file without an address is still no text");
    let video = |title: Option<&str>| ChatMessage {
        text: "[Video]".into(),
        link_title: title.map(str::to_owned),
        kind: MessageKind::Video,
        ..Default::default()
    };
    assert_eq!(file_name(&video(Some("Video"))).as_deref(), Some("Video.mp4"));
    assert_eq!(file_name(&video(None)).as_deref(), Some("Video.mp4"));
    assert_eq!(file_name(&video(Some("biển.mov"))).as_deref(), Some("biển.mov"));
}

#[test]
fn other_messages_go_their_usual_way() {
    for kind in [MessageKind::Text, MessageKind::Photo, MessageKind::Voice, MessageKind::Link, MessageKind::Sticker] {
        let link_url = Some("https://example.invalid/video-1".into());
        assert_eq!(file_name(&ChatMessage { kind, link_url, ..Default::default() }), None);
    }
}

#[test]
fn a_page_in_place_of_the_file_is_not_sent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("got");
    let whole = |content: &[u8], name: &str| {
        std::fs::write(&path, content).unwrap();
        is_whole(&path, name)
    };
    assert!(whole(b"PK\x03\x04", NAME));
    assert!(!whole(b"", NAME));
    assert!(!whole(b"\n<!DOCTYPE html><title>404</title>", NAME));
    assert!(whole(b"<html></html>", "trang.html"));
    assert!(!is_whole(&dir.path().join("missing"), NAME));
}

/// Path and body.
type Request = (String, Vec<u8>);

/// Answer two requests and give back their paths and bodies.
fn server() -> (String, std::thread::JoinHandle<Vec<Request>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let served = std::thread::spawn(move || {
        let answers = [
            r#"{"error_code":0,"data":{"fileId":"77","clientFileId":5,"fileUrl":"https://file-2.dlfl.vn/new"}}"#,
            r#"{"error_code":0,"data":{"msgId":"900"}}"#,
        ];
        answers
            .map(|answer| {
                let (mut stream, _) = listener.accept().unwrap();
                let (mut got, mut part) = (Vec::new(), [0u8; 4096]);
                let head = loop {
                    let read = stream.read(&mut part).unwrap();
                    got.extend_from_slice(&part[..read]);
                    if let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") {
                        break at;
                    }
                };
                let text = String::from_utf8_lossy(&got[..head]).to_ascii_lowercase();
                let length = text.lines().find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok());
                while got.len() < head + 4 + length.unwrap_or(0usize) {
                    let read = stream.read(&mut part).unwrap();
                    got.extend_from_slice(&part[..read]);
                }
                let path = text.split_whitespace().nth(1).unwrap().to_owned();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{answer}",
                    answer.len()
                )
                .unwrap();
                (path, got[head + 4..].to_vec())
            })
            .to_vec()
    });
    (host, served)
}

fn session(host: &str) -> Session {
    let mut session = Session::new(false, false, false).unwrap();
    session.login = Some(LoginInfo {
        uin: "me".into(),
        display_name: "Tôi".into(),
        avatar: String::new(),
        zpw_enk: String::new(),
        zpw_sek: "1111222233334444".into(),
        send2me_id: String::new(),
        phone: String::new(),
    });
    session.imei = "test-imei".into();
    session.secret_key = Some(b"1111222233334444".to_vec());
    session.domains.file = host.to_owned();
    // A request there would be the old way: the address as text.
    session.domains.chat = "http://127.0.0.1:9".into();
    session.domains.group = "http://127.0.0.1:9".into();
    session
}

#[tokio::test]
async fn the_other_conversation_gets_the_file_itself() {
    for (is_group, to, scope) in [(true, "g200", "group"), (false, "300", "message")] {
        let (host, served) = server();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(NAME);
        std::fs::write(&path, b"PK\x03\x04 the content").unwrap();
        let (_, sent) = send(&session(&host), to, is_group, &document(), &path).await.unwrap();
        assert_eq!((sent.id.as_str(), sent.kind), ("900", MessageKind::File));
        assert_eq!(sent.link_title.as_deref(), Some(NAME));
        assert_eq!(sent.link_url.as_deref(), Some("https://file-2.dlfl.vn/new"));
        let requests = served.join().unwrap();
        assert!(requests[0].0.starts_with(&format!("/api/{scope}/asyncfile/upload")), "{}", requests[0].0);
        assert!(requests[0].1.windows(11).any(|part| part == b"the content"), "the content is uploaded");
        assert!(requests[1].0.starts_with(&format!("/api/{scope}/asyncfile/msg")), "{}", requests[1].0);
    }
}

/// The worker never gets to the text fallback with a file, not even when the file is gone.
#[test]
fn the_worker_sends_files_before_anything_else() {
    let worker = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/app_core/worker.rs")).unwrap();
    let worker = worker.replace("\r\n", "\n");
    let start = worker.find("        WorkerCmd::Forward {\n").unwrap();
    let end = start + worker[start..].find("        WorkerCmd::React {\n").unwrap();
    let arm = &worker[start..end];
    let file = arm.find("file_forward::file_name(&msg)").unwrap();
    let text = arm.find("forward_message_with_client_id(").unwrap();
    assert!(file < text);
    assert_eq!(arm[file..text].matches("return;").count(), 1, "every way out of the file branch ends here");
}
