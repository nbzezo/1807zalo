//! Google sign-in and reading of the address book, against a local server.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use zalo_rust::contact_import::ImportedContact;
use zalo_rust::drive_backup::{Credentials, Endpoints};
use zalo_rust::google_contacts::{fetch, SCOPE};

const PAGE_1: &str = r#"{"connections":[{"names":[{"displayName":"An"}],"phoneNumbers":[{"value":"0912345678"}]}],"nextPageToken":"t 2"}"#;
const PAGE_2: &str = r#"{"connections":[{"names":[{"displayName":"Hoa"}],"phoneNumbers":[{"value":"0987654321"}]}]}"#;

/// Serve the token with `scope` and the contact pages with `status`; the request heads are kept.
fn google(scope: &'static str, status: u16) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut head = Vec::new();
            let mut buffer = [0u8; 4096];
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                let read = stream.read(&mut buffer).unwrap();
                head.extend_from_slice(&buffer[..read]);
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            let (code, body) = if head.starts_with("POST /token") {
                (200, format!(r#"{{"access_token":"at","scope":"{scope}"}}"#))
            } else if head.contains("pageToken=t+2") || head.contains("pageToken=t%202") {
                (status, PAGE_2.to_owned())
            } else {
                (status, PAGE_1.to_owned())
            };
            log.lock().unwrap().push(head);
            let _ = write!(stream, "HTTP/1.1 {code} X\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        }
    });
    (base, seen)
}

fn import(base: &str) -> anyhow::Result<Vec<ImportedContact>> {
    let endpoints = Endpoints { token: format!("{base}/token"), ..Default::default() };
    let browser = |url: &str| {
        let query: HashMap<String, String> = reqwest::Url::parse(url).unwrap().query_pairs().into_owned().collect();
        assert_eq!(query["scope"], SCOPE, "only the address book is asked for");
        assert_eq!(query["access_type"], "online");
        let address = query["redirect_uri"].strip_prefix("http://").unwrap().to_owned();
        let state = query["state"].clone();
        std::thread::spawn(move || {
            let mut stream = TcpStream::connect(address).unwrap();
            write!(stream, "GET /?state={state}&code=c HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let _ = stream.read_to_string(&mut String::new());
        });
        Ok(())
    };
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let credentials = Credentials { client_id: "id".into(), client_secret: "secret".into() };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(fetch(&client, &credentials, &endpoints, base, &browser))
}

#[test]
fn every_page_is_read_with_the_access_token() {
    let (base, seen) = google(SCOPE, 200);
    let names: Vec<String> = import(&base).unwrap().into_iter().map(|c| c.name).collect();
    assert_eq!(names, ["An", "Hoa"]);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 3);
    assert!(seen[1..].iter().all(|h| h.starts_with("GET /people/me/connections?") && h.to_ascii_lowercase().contains("authorization: bearer at")));
}

#[test]
fn a_missing_permission_and_a_refusal_are_told() {
    let (base, seen) = google("openid", 200);
    assert!(import(&base).unwrap_err().to_string().contains("đánh dấu quyền"));
    assert_eq!(seen.lock().unwrap().len(), 1, "no contact is requested without the permission");
    let (base, _) = google(SCOPE, 403);
    assert!(import(&base).unwrap_err().to_string().contains("People API"));
}
