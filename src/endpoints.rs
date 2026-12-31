//! Working endpoint table, taken from a live Zalo Web session (2026-10-21).
//!
//! Replaces guesswork with observed values. Every entry below answered `error_code 0`
//! during a real QR-authenticated session.

/// Service map as returned by `zpw_service_map_v3` on `chat.zalo.me`.
///
/// Note the domains are `*.chat.zalo.me`, **not** `*.zaloapp.com` — the PC bundle's
/// default table is stale for the web/QR session flavour.
pub const SERVICE_MAP_V3: &[(&str, &str)] = &[
    ("profile", "https://tt-profile-wpa.chat.zalo.me"),
    ("friend", "https://tt-friend-wpa.chat.zalo.me"),
    ("conversation", "https://tt-convers-wpa.chat.zalo.me"),
    ("chat", "https://tt-chat3-wpa.chat.zalo.me"),
    ("group", "https://tt-group-wpa.chat.zalo.me"),
    ("sticker", "https://tt-sticker-wpa.chat.zalo.me"),
    ("alias", "https://tt-alias-wpa.chat.zalo.me"),
    ("label", "https://label-wpa.chat.zalo.me"),
    ("reaction", "https://reaction.chat.zalo.me"),
    ("emoji_status", "https://emoji-status.chat.zalo.me"),
    ("zcloud", "https://zcld.chat.zalo.me"),
    ("file", "https://tt-files-wpa.chat.zalo.me"),
    ("voice_call", VOICE_CALL),
    ("zwid", ZWID),
    ("sync_action", SYNC_ACTION),
];

/// Primary host for `/api/voicecall/*` signaling endpoints.
pub const VOICE_CALL: &str = "https://voicecall-wpa.chat.zalo.me";

/// Fallback host for `/api/voicecall/*` when [`VOICE_CALL`] encounters transient transport failures.
pub const VOICE_CALL_FALLBACK: &str = "https://voicecall-wpa.zaloapp.com";

/// Host for `/api/znoise` (`cmd 12390`) ID resolution during Sync V2.
pub const ZWID: &str = "https://zwid.api.zalo.me";

/// Fallback host for `/api/sync_action/media` (`cmd 16213`) when `zpw_service_map_v3.sync_action`
/// is absent.
pub const SYNC_ACTION: &str = "https://syncaction-wpa.chat.zalo.me";

/// `zpw_ctrs_new[0]` — conversation control plane.
pub const CONVERS_CTL: &str = "https://p5-ctl-chat.zaloapp.com";

/// `zpw_chts_new[0]` — message plane.
pub const MSG_CHAT: &str = "https://p5-msg-chat.zaloapp.com";

/// Auth host for `reqqr` / password login.
pub const AUTH: &str = "https://wpa.zaloapp.com";

/// Base host that serves `getServerInfo` for an authenticated web session.
pub const WPA_CHAT: &str = "https://wpa.chat.zalo.me";

/// Group board (pinned messages / notes / reminders). Zalo PC resolves this through
/// `apiGroupBoard = https://groupboard-wpa.api.${domain}`; web sessions answer on the
/// `chat.zalo.me` flavour, which is what the live capture came from (`friendboard-wpa.chat.zalo.me`).
pub const GROUP_BOARD: &str = "https://groupboard-wpa.chat.zalo.me";

/// Friend board (pinned messages in a 1-1 chat). Confirmed by a live Zalo Web capture:
/// `GET https://friendboard-wpa.chat.zalo.me/api/friendboard/create?...&params=<AES>`.
pub const FRIEND_BOARD: &str = "https://friendboard-wpa.chat.zalo.me";

/// Bank accounts and bank cards (service `zimsg`), for an account whose service map lacks it.
pub const ZIMSG: &str = "https://zimsg.chat.zalo.me";

/// Linked devices (service `aext`), for an account whose service map lacks it.
pub const AEXT: &str = "https://aextra-wpa.chat.zalo.me";

/// Legacy board host (`apiBoardDomain`); kept as a fallback for `/api/board/pin`.
pub const BOARD: &str = "https://board-wpa.chat.zalo.me";

/// Base URL for OpenStreetMap raster Slippy Map tiles (`/{z}/{x}/{y}.png`).
pub const OSM_TILE_BASE: &str = "https://tile.openstreetmap.org";

/// Base URL for OpenStreetMap web viewer links.
pub const OSM_VIEW_BASE: &str = "https://www.openstreetmap.org";

/// Base URL for Google Maps web viewer links.
pub const GOOGLE_MAPS_BASE: &str = "https://www.google.com/maps";

/// Google People API, read once per address book import.
pub const PEOPLE_API: &str = "https://people.googleapis.com/v1";

/// Look up a service domain by key.
pub fn service(key: &str) -> Option<&'static str> {
    SERVICE_MAP_V3
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
}

/// Picture of the sticker `id`, 130 pixels wide.
pub fn sticker_picture(id: u64) -> String {
    format!("https://api.zaloapp.com/api/emoticon/sticker/webpc?eid={id}&size=130")
}

/// Trusted Zalo domain suffixes eligible for authenticated downloads and cookie attachment.
const TRUSTED_ZALO_SUFFIXES: &[&str] = &["zalo.me", "zdn.vn", "zadn.vn", "zaloapp.com"];

/// Maximum number of validated HTTPS hops allowed for trusted Zalo downloads.
const MAX_TRUSTED_REDIRECTS: usize = 5;

/// Return whether a normalized lowercase DNS hostname matches a trusted Zalo suffix
/// (exact match or subdomain boundary).
fn host_matches_trusted_zalo_suffix(host: &str) -> bool {
    TRUSTED_ZALO_SUFFIXES.iter().any(|suffix| {
        host == *suffix
            || (host.len() > suffix.len() + 1
                && host.ends_with(suffix)
                && host.as_bytes()[host.len() - suffix.len() - 1] == b'.')
    })
}

/// Validate a parsed `reqwest::Url` against the trusted Zalo HTTPS domain allowlist:
/// requires `https`, `Host::Domain(_)` (rejects IPv4/IPv6 literals), empty userinfo,
/// default or explicit port 443, and a trusted Zalo host suffix.
fn is_trusted_zalo_parsed_url(parsed: &reqwest::Url) -> bool {
    is_trusted_zalo_url_with_scheme(parsed, "https")
}

/// Whether `url` is a `wss://` address on a trusted Zalo host, so `zpw_sek` may be sent to it.
pub fn is_trusted_zalo_ws_url(url: &str) -> bool {
    reqwest::Url::parse(url.trim()).is_ok_and(|parsed| is_trusted_zalo_url_with_scheme(&parsed, "wss"))
}

fn is_trusted_zalo_url_with_scheme(parsed: &reqwest::Url, scheme: &str) -> bool {
    if parsed.scheme() != scheme
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || !matches!(parsed.port(), None | Some(443))
    {
        return false;
    }
    let Some(domain) = parsed.domain() else {
        return false;
    };
    let host = domain.to_ascii_lowercase();
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return false;
    }
    host_matches_trusted_zalo_suffix(&host)
}

/// Return whether `url` is a trusted HTTPS Zalo download URL (`*.zalo.me`, `*.zdn.vn`,
/// `*.zadn.vn`, `*.zaloapp.com`, exact or subdomain) safe for authenticated sync/backup downloads.
pub fn is_trusted_zalo_download_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return false;
    }
    let Ok(parsed) = reqwest::Url::parse(trimmed) else {
        return false;
    };
    is_trusted_zalo_parsed_url(&parsed)
}

/// Other hosts that Zalo keeps chat files on: the media hosts in the settings of its own web client.
const ZALO_FILE_SUFFIXES: [&str; 7] =
    [".dlfl.me", ".dlmd.me", ".mdchat.me", ".dlfl.vn", ".dlfl.info", ".flchat.vn", ".pchat.vn"];

/// Whether chat files may be fetched from `url` without the user asking: a trusted Zalo host, or
/// one of the file hosts that Zalo sends downloads to, which never get a cookie.
pub fn is_zalo_media_url(url: &str) -> bool {
    is_trusted_zalo_download_url(url)
        || reqwest::Url::parse(url.trim()).is_ok_and(|parsed| is_zalo_media_parsed_url(&parsed))
}

fn is_zalo_media_parsed_url(parsed: &reqwest::Url) -> bool {
    is_trusted_zalo_parsed_url(parsed)
        || (parsed.scheme() == "https"
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && matches!(parsed.port(), None | Some(443))
            && parsed.domain().is_some_and(is_zalo_file_host))
}

fn is_zalo_file_host(host: &str) -> bool {
    ZALO_FILE_SUFFIXES.iter().any(|suffix| host.ends_with(suffix))
}

/// Whether the lower-case DNS name `host` serves Zalo media, whatever the scheme.
pub fn is_zalo_media_host(host: &str) -> bool {
    host_matches_trusted_zalo_suffix(host) || is_zalo_file_host(host)
}

/// A redirect that [`zalo_media_redirect_policy`] did not follow; holds the host it led to.
#[derive(Debug)]
struct RefusedHost(String);

impl std::fmt::Display for RefusedHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("redirect to untrusted host blocked")
    }
}

impl std::error::Error for RefusedHost {}

/// Host that [`zalo_media_redirect_policy`] refused to go to, when that is why a request failed.
pub fn refused_redirect_host(error: &reqwest::Error) -> Option<String> {
    let mut cause = std::error::Error::source(error);
    while let Some(error) = cause {
        if let Some(RefusedHost(host)) = error.downcast_ref() {
            return Some(host.clone());
        }
        cause = error.source();
    }
    None
}

/// Redirect policy of the file store: only to hosts of [`is_zalo_media_url`].
pub fn zalo_media_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= MAX_TRUSTED_REDIRECTS {
            attempt.error("too many redirects")
        } else if is_zalo_media_parsed_url(attempt.url()) {
            attempt.follow()
        } else {
            let host = attempt.url().host_str().unwrap_or_default().to_owned();
            attempt.error(RefusedHost(host))
        }
    })
}

/// Return whether `url` points to a trusted HTTPS Zalo host eligible to receive session cookies
/// (`zpw_sek` / `zpw_uin`).
pub fn is_trusted_zalo_cookie_host(url: &str) -> bool {
    is_trusted_zalo_download_url(url)
}

/// Build a `reqwest` redirect policy that only follows HTTPS redirects to trusted Zalo hosts
/// (capped at `MAX_TRUSTED_REDIRECTS` hops) so 30x redirects cannot leak `zpw_sek` / `zpw_uin`
/// cookies to non-Zalo hosts or downgrade to plain HTTP.
pub fn trusted_zalo_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= MAX_TRUSTED_REDIRECTS {
            attempt.error("too many redirects")
        } else if is_trusted_zalo_parsed_url(attempt.url()) {
            attempt.follow()
        } else {
            attempt.error("redirect to untrusted host blocked")
        }
    })
}

