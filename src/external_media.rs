//! What the app may fetch by itself because of a received message: link thumbnails and the page
//! behind a link card.
//!
//! The sender chooses those addresses, so a fetch must never reach this machine or the local
//! network, and the user can limit automatic fetches to Zalo hosts (which hides their IP from
//! other sites). A host name that resolves to a private address is not detected here.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicBool, Ordering};

/// Largest image fetched automatically from a site outside Zalo.
pub const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
/// Largest image fetched from Zalo, where people send photos in their original size.
pub const MAX_ZALO_IMAGE_BYTES: usize = 100 * 1024 * 1024;
/// How much of a page is read to find its preview metadata.
pub const MAX_PAGE_BYTES: usize = 128 * 1024;
const MAX_REDIRECTS: usize = 5;

static AUTO_LOAD_EXTERNAL: AtomicBool = AtomicBool::new(true);

/// Apply the user's setting "load previews from sites outside Zalo".
pub fn set_auto_load_external(on: bool) {
    AUTO_LOAD_EXTERNAL.store(on, Ordering::Relaxed);
}

/// Whether previews from sites outside Zalo load by themselves.
pub fn auto_load_external() -> bool {
    AUTO_LOAD_EXTERNAL.load(Ordering::Relaxed)
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || ip.is_multicast()
        || a == 0
        || a >= 240
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19)))
}

/// Only 2000::/3 is global unicast, which leaves out ::1, fc00::/7, fe80::/10 and ff00::/8.
/// Addresses that carry an IPv4 one (mapped, NAT64, 6to4) are judged by it.
fn is_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    let embedded = |hi: u16, lo: u16| {
        let ([a, b], [c, d]) = (hi.to_be_bytes(), lo.to_be_bytes());
        is_public_v4(Ipv4Addr::new(a, b, c, d))
    };
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    match s {
        [0x64, 0xff9b, 0, 0, 0, 0, hi, lo] => embedded(hi, lo),
        [0x2002, hi, lo, ..] => embedded(hi, lo),
        _ => s[0] & 0xe000 == 0x2000 && !(s[0] == 0x2001 && s[1] == 0x0db8),
    }
}

/// A name without a dot is `localhost` or a machine on the local network, so it is refused.
fn is_public_parsed(url: &reqwest::Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else { return false };
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    match bare.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => is_public_v4(ip),
        Ok(IpAddr::V6(ip)) => is_public_v6(ip),
        Err(_) => {
            let name = bare.trim_end_matches('.').to_ascii_lowercase();
            name.contains('.')
                && ![".localhost", ".local", ".internal", ".lan", ".home.arpa"]
                    .iter()
                    .any(|suffix| name.ends_with(suffix))
        }
    }
}

/// Whether `url` is http(s) without user info and does not name this machine or a local network
/// address. The URL parser first normalizes forms such as `http://2130706433/`.
pub fn is_public_http_url(url: &str) -> bool {
    reqwest::Url::parse(url.trim()).is_ok_and(|parsed| is_public_parsed(&parsed))
}

fn may_fetch_parsed(url: &reqwest::Url, allow_external: bool) -> bool {
    is_public_parsed(url) && (allow_external || url.domain().is_some_and(crate::endpoints::is_zalo_media_host))
}

/// Whether the app may fetch `url` without the user asking, given the user's setting.
pub fn may_auto_fetch_with(url: &str, allow_external: bool) -> bool {
    reqwest::Url::parse(url.trim()).is_ok_and(|parsed| may_fetch_parsed(&parsed, allow_external))
}

/// [`may_auto_fetch_with`] the current setting.
pub fn may_auto_fetch(url: &str) -> bool {
    may_auto_fetch_with(url, auto_load_external())
}

/// Redirect policy of automatic fetches: each hop must pass [`may_auto_fetch`] too.
pub fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() > MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else if may_fetch_parsed(attempt.url(), auto_load_external()) {
            attempt.follow()
        } else {
            attempt.error("redirect to a refused host blocked")
        }
    })
}

/// Size limit of an image served by `url`, the address after any redirect.
pub fn max_image_bytes(url: &reqwest::Url) -> usize {
    if url.domain().is_some_and(crate::endpoints::is_zalo_media_host) {
        MAX_ZALO_IMAGE_BYTES
    } else {
        MAX_IMAGE_BYTES
    }
}

/// Read an image body within [`max_image_bytes`] of the address it came from.
pub async fn read_image(resp: reqwest::Response) -> Option<Vec<u8>> {
    let max = max_image_bytes(resp.url());
    read_limited(resp, max).await
}

/// Read the body, or `None` when it is larger than `max` or the transfer fails.
pub async fn read_limited(mut resp: reqwest::Response, max: usize) -> Option<Vec<u8>> {
    if resp.content_length().is_some_and(|len| len > max as u64) {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.ok()? {
        if chunk.len() > max - body.len() {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

/// Read at most the first `max` bytes of the body.
pub async fn read_prefix(mut resp: reqwest::Response, max: usize) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    while body.len() < max {
        let Some(chunk) = resp.chunk().await.ok()? else { break };
        body.extend_from_slice(&chunk[..chunk.len().min(max - body.len())]);
    }
    Some(body)
}
