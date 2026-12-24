//! `zpw_sek` is only sent over `wss://` to Zalo hosts.

use zalo_rust::session::Session;
use zalo_rust::socket::build_ws_request;

const BAD: [&str; 6] = [
    "ws://ws1-msg.chat.zalo.me",
    "wss://example.com",
    "wss://zalo.me.example.com",
    "wss://127.0.0.1",
    "wss://a@ws1-msg.chat.zalo.me",
    "https://ws1-msg.chat.zalo.me",
];

fn session() -> Session {
    let mut s = Session::new(false, false, false).unwrap();
    s.zpw_sek = Some("fake".into());
    s
}

#[test]
fn login_config_keeps_only_trusted_sockets() {
    let mut s = session();
    let before = s.domains.ws.clone();
    s.apply_server_info(&serde_json::json!({ "zpw_ws": BAD }));
    assert_eq!(s.domains.ws, before, "defaults stay when nothing is usable");

    let mut mixed = BAD.to_vec();
    mixed.push("wss://ws3-msg.chat.zalo.me/");
    s.apply_server_info(&serde_json::json!({ "zpw_ws": mixed }));
    assert_eq!(s.domains.ws, ["wss://ws3-msg.chat.zalo.me"]);
}

#[test]
fn the_upgrade_request_refuses_untrusted_urls() {
    let s = session();
    for url in BAD {
        assert!(build_ws_request(&s, url).is_err(), "{url}");
    }
    let req = build_ws_request(&s, "wss://ws1-msg.chat.zalo.me/?zpw_ver=1").unwrap();
    assert_eq!(req.headers()["zpw_sek"], "fake");
}
