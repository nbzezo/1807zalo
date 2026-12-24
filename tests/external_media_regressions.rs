//! Previews the app loads by itself: never from this machine or the local network, never without
//! a size limit, and only from Zalo when the user turned other sites off.

use std::io::{Read, Write};
use zalo_rust::external_media::{
    auto_load_external, is_public_http_url, max_image_bytes, may_auto_fetch_with, read_limited, read_prefix,
    redirect_policy, set_auto_load_external, MAX_IMAGE_BYTES, MAX_ZALO_IMAGE_BYTES,
};

#[test]
fn local_addresses_are_refused_in_every_spelling() {
    for url in [
        "http://127.0.0.1/a.jpg",
        "http://a@127.0.0.1/a.jpg",
        "http://2130706433/",
        "http://0x7f.1/",
        "http://0.0.0.0/",
        "http://10.0.0.1/",
        "http://172.16.0.1/",
        "http://192.168.1.1:8080/",
        "http://169.254.169.254/latest/meta-data",
        "http://100.64.0.1/",
        "http://[::1]/",
        "http://[::ffff:127.0.0.1]/",
        "http://[::ffff:192.168.1.1]/",
        "http://[fe80::1]/",
        "http://[fc00::1]/",
        "http://[2002:7f00:1::]/",
        "http://[64:ff9b::7f00:1]/",
        "http://localhost/",
        "http://localhost./",
        "http://router/",
        "http://nas.local/",
        "https://user:pass@example.com/a.jpg",
        "file:///etc/passwd",
        r"\\host\share\a.jpg",
        "",
    ] {
        assert!(!is_public_http_url(url), "{url} must be refused");
    }
}

#[test]
fn public_sites_are_accepted() {
    for url in [
        "https://example.com/a.jpg",
        " http://example.com/a.jpg ",
        "http://8.8.8.8/",
        "http://172.32.0.1/",
        "http://[2606:4700::1111]/",
        "https://photo-stal-1.zdn.vn/jpg/a.jpg",
        "https://10.example.com/",
    ] {
        assert!(is_public_http_url(url), "{url} must be accepted");
    }
}

#[test]
fn turning_other_sites_off_leaves_only_zalo_hosts() {
    for url in ["https://photo.zdn.vn/a.jpg", "http://ava.zadn.vn/a.jpg", "https://a.dlfl.vn/a.jpg"] {
        assert!(may_auto_fetch_with(url, false), "{url}");
    }
    for url in ["https://example.com/a.jpg", "https://zdn.vn.example.com/", "https://evilzdn.vn/", "http://8.8.8.8/"] {
        assert!(!may_auto_fetch_with(url, false), "{url}");
        assert!(may_auto_fetch_with(url, true), "{url}");
    }
}

/// Serve `response` once on a loopback port; no outside network is used.
fn serve(response: Vec<u8>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]);
        let _ = stream.write_all(&response);
    });
    format!("http://{addr}/")
}

async fn get(url: &str) -> reqwest::Result<reqwest::Response> {
    reqwest::Client::builder().no_proxy().redirect(redirect_policy()).build().unwrap().get(url).send().await
}

#[tokio::test]
async fn a_redirect_into_the_local_network_is_not_followed() {
    let url = serve(b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/secret\r\nContent-Length: 0\r\n\r\n".to_vec());
    assert!(get(&url).await.unwrap_err().is_redirect());
}

#[tokio::test]
async fn bodies_are_limited_with_and_without_a_declared_length() {
    let declared = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\n0123456789".to_vec();
    let undeclared = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n0123456789".to_vec();
    for response in [declared, undeclared] {
        let fetch = || async { get(&serve(response.clone())).await.unwrap() };
        assert_eq!(read_limited(fetch().await, 9).await, None);
        assert_eq!(read_limited(fetch().await, 10).await.as_deref(), Some(&b"0123456789"[..]));
        assert_eq!(read_prefix(fetch().await, 4).await.as_deref(), Some(&b"0123"[..]));
    }
}

#[test]
fn original_photos_on_zalo_may_be_larger_than_previews_of_other_sites() {
    let limit = |url: &str| max_image_bytes(&url.parse().unwrap());
    for url in ["https://photo-stal-1.zdn.vn/jpg/a.jpg", "https://f1-photo.zadn.vn/a.png"] {
        assert_eq!(limit(url), MAX_ZALO_IMAGE_BYTES, "{url}");
    }
    for url in ["https://example.com/a.jpg", "https://evilzdn.vn/a.jpg", "http://8.8.8.8/a.jpg"] {
        assert_eq!(limit(url), MAX_IMAGE_BYTES, "{url}");
    }
}

#[test]
fn other_sites_load_by_default_and_the_setting_is_kept() {
    // The only test here that depends on the global setting's value.
    assert!(auto_load_external());
    set_auto_load_external(false);
    assert!(!auto_load_external());
    set_auto_load_external(true);
}
