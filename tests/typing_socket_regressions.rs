//! The incoming "typing" signal from the socket frame to the parsed event, for every envelope
//! scheme Zalo uses. The socket driver runs over an in-memory pipe: no network is touched.

use std::collections::HashMap;
use std::io::Write;

use aes_gcm::aead::generic_array::typenum::U16;
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::aes::Aes128;
use aes_gcm::AesGcm;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use futures_util::SinkExt;
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{accept_async, client_async};

use zalo_rust::chat::{extract_typing_and_seen_controls, TypingEvent};
use zalo_rust::socket::{
    drive_connection, encode_frame, register_sync_ack_waiter, LinkStatus, SocketRole, WsEvent,
    CMD_AUTHEN, CMD_CTRL_ACTION, CMD_SYNC_REQUEST, HANDSHAKE_TIMEOUT,
};
use zalo_rust::typing_state::signal_shape;

const KEY: [u8; 16] = [7; 16];

fn gzip(plain: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(plain).expect("gzip");
    encoder.finish().expect("gzip")
}

fn gcm(plain: &[u8]) -> Vec<u8> {
    let (iv, aad) = ([1u8; 16], [2u8; 16]);
    let cipher = AesGcm::<Aes128, U16>::new_from_slice(&KEY).expect("key");
    let sealed = cipher
        .encrypt((&iv).into(), Payload { msg: plain, aad: &aad })
        .expect("seal");
    [iv.as_slice(), aad.as_slice(), sealed.as_slice()].concat()
}

/// The envelope the server would send for `body` under scheme `encrypt`.
fn envelope(encrypt: u8, body: &Value) -> Value {
    let plain = body.to_string();
    let data = match encrypt {
        0 => plain,
        1 => B64.encode(gzip(plain.as_bytes())),
        2 => B64.encode(gcm(&gzip(plain.as_bytes()))),
        _ => B64.encode(gcm(plain.as_bytes())),
    };
    json!({ "encrypt": encrypt, "data": data })
}

/// What the socket driver hands over for `frames`, all sent as `cmd`.
async fn received(cmd: u16, frames: Vec<Value>) -> Vec<WsEvent> {
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    let server = tokio::spawn(async move { accept_async(server_io).await });
    let (client, _) = client_async("ws://fake.invalid/", client_io).await.expect("handshake");
    let mut server = server.await.expect("join").expect("accept");
    let auth = json!({ "encrypt": 0, "key": B64.encode(KEY), "data": "{\"error_code\":0}" });
    let auth = encode_frame(CMD_AUTHEN, 1, 1, Some(&auth));
    server.send(Message::Binary(auth)).await.expect("send auth");
    for frame in &frames {
        let frame = encode_frame(cmd, 0, 1, Some(frame));
        server.send(Message::Binary(frame)).await.expect("send frame");
    }
    server.close(None).await.expect("close");

    let (tx, mut events) = mpsc::unbounded_channel();
    let (status, _link) = watch::channel(LinkStatus::Connecting);
    let deadline = tokio::time::Instant::now() + HANDSHAKE_TIMEOUT;
    drive_connection(
        client,
        &tx,
        SocketRole::Passive,
        &mut HashMap::new(),
        &mut None,
        deadline,
        &status,
    )
    .await;
    let mut out = Vec::new();
    while let Ok(event) = events.try_recv() {
        if event.cmd == cmd {
            out.push(event);
        }
    }
    out
}

fn typing_in(event: &WsEvent) -> Vec<TypingEvent> {
    let data = event.payload.get("data").unwrap_or(&event.payload);
    extract_typing_and_seen_controls(data).0
}

#[tokio::test]
async fn every_envelope_scheme_delivers_the_typing_signal() {
    let body = json!({ "error_code": 0, "data": { "actions": [
        { "act_type": "typing", "act": "typing", "data": "\"uid\":\"1001\",\"ts\":\"1700000000000\",\"isPC\":0" }
    ]}});
    let frames = (0..=3).map(|encrypt| envelope(encrypt, &body)).collect();
    let events = received(CMD_CTRL_ACTION, frames).await;
    let expected =
        vec![TypingEvent { thread_id: "1001".into(), uid: "1001".into(), is_typing: true }];
    let seen: Vec<_> = events.iter().map(|event| typing_in(event) == expected).collect();
    assert_eq!(seen, [true; 4], "one entry per encrypt scheme, 0 to 3");
}

#[tokio::test]
async fn a_plain_frame_without_a_json_object_is_handed_over_unchanged() {
    let frames = vec![
        json!({ "encrypt": 0, "data": "not json" }),
        json!({ "encrypt": 0, "data": "12" }),
        json!({ "encrypt": 0, "data": { "actions": [] } }),
    ];
    let events = received(CMD_CTRL_ACTION, frames.clone()).await;
    let payloads: Vec<_> = events.into_iter().map(|event| event.payload).collect();
    assert_eq!(payloads, frames);
}

#[tokio::test]
async fn a_plain_sync_ack_still_finds_its_request_id() {
    let mut ack = register_sync_ack_waiter("req_590_test");
    let frame = json!({
        "encrypt": 0, "reqId": "req_590_test", "data": "{\"error_code\":0,\"data\":{\"syncId\":\"s\"}}"
    });
    received(CMD_SYNC_REQUEST, vec![frame]).await;
    let ack = ack.try_recv().expect("the waiter was woken").expect("accepted");
    assert_eq!(ack.data.pointer("/data/syncId"), Some(&json!("s")));
}

#[test]
fn the_log_line_describes_the_packet_without_its_values() {
    let data = json!({ "actions": [
        { "act_type": "typing", "act": "typing", "data": "\"uid\":\"1001\"" }
    ]});
    assert_eq!(signal_shape(&data, 1), "data=object actions=1 controls=0 typing=1");
    assert_eq!(signal_shape(&json!("{\"uid\":\"1001\"}"), 0), "data=string actions=0 controls=0 typing=0");
}
