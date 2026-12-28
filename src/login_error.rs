//! Classify a failed password login into a fixed Vietnamese message (U10).
//!
//! The worker still holds the `anyhow::Error`, so it classifies there by type: a
//! [`SessionError`] code, a `reqwest` connect/timeout/request error, or (the only text match
//! left) the `HTTP <status>` line of `Session::send`. The GUI shows [`LoginFailure::message`];
//! the redacted [`LoginFailure::detail`] goes to the log and to the "copy technical detail"
//! button only, never into the message itself.
//!
//! Codes without captured evidence in `docs/re-notes/` (wrong password, captcha, locked
//! account, and 18012 / 600 / -102 on `loginByPasswv2`) stay [`LoginFailureKind::Rejected`] with
//! their number.

use crate::session::{format_transport_error, SessionError};

/// Longest technical detail kept, in characters.
pub const DETAIL_MAX_CHARS: usize = 300;

/// Status line the worker shows while the password is checked; cleared again on failure.
pub const AUTHENTICATING_STATUS: &str = "Đang xác thực tài khoản…";

/// What kind of failure a password login ended with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginFailureKind {
    /// Connection refused, DNS, TLS, proxy, or timeout.
    Network,
    /// HTTP 5xx from the login host.
    ServerUnavailable,
    /// HTTP 429 from the login host.
    RateLimited,
    /// 18060 / 18022: the server refused the request format or signature, not the password.
    ProtocolOutdated,
    /// Authenticated, but `getLoginInfo` failed or had no `data`.
    AccountInfoMissing,
    /// Any other non-zero `error_code`.
    Rejected { code: i64 },
    /// Everything else (other HTTP status, unreadable body, local errors).
    Unknown,
}

impl LoginFailureKind {
    /// Kind from the parts [`LoginFailure::classify`] extracts: the server code if any, whether a
    /// transport error is in the chain, and the outermost error text.
    #[must_use]
    pub fn from_parts(session_code: Option<i64>, network: bool, top: &str) -> Self {
        if let Some(code) = session_code {
            return match code {
                18060 | 18022 => Self::ProtocolOutdated,
                code => Self::Rejected { code },
            };
        }
        if network {
            Self::Network
        } else if top.starts_with("HTTP 429") {
            Self::RateLimited
        } else if top.starts_with("HTTP 5") {
            Self::ServerUnavailable
        } else {
            Self::Unknown
        }
    }

    /// One-line title shown to the user.
    #[must_use]
    pub fn title(&self) -> String {
        match self {
            Self::Network => "Không kết nối được máy chủ Zalo".into(),
            Self::ServerUnavailable => "Máy chủ Zalo đang bận hoặc gặp sự cố".into(),
            Self::RateLimited => "Đăng nhập quá nhiều lần".into(),
            Self::ProtocolOutdated => "Phiên bản ứng dụng chưa tương thích với máy chủ".into(),
            Self::AccountInfoMissing => "Không lấy được thông tin tài khoản".into(),
            Self::Rejected { code } => format!("Máy chủ từ chối đăng nhập (mã {code})"),
            Self::Unknown => "Đăng nhập không thành công".into(),
        }
    }

    /// What the user can do next.
    #[must_use]
    pub fn hint(&self) -> &'static str {
        match self {
            Self::Network => "Kiểm tra mạng, Proxy/VPN hoặc tường lửa rồi thử lại.",
            Self::ServerUnavailable => "Vui lòng thử lại sau ít phút.",
            Self::RateLimited => "Vui lòng đợi một lúc rồi thử lại.",
            Self::ProtocolOutdated => "Hãy cập nhật ứng dụng hoặc dùng đăng nhập bằng mã QR.",
            Self::AccountInfoMissing => "Vui lòng thử đăng nhập lại.",
            Self::Rejected { .. } => {
                "Kiểm tra số điện thoại và mật khẩu, hoặc dùng đăng nhập bằng mã QR."
            }
            Self::Unknown => "Vui lòng thử lại hoặc dùng đăng nhập bằng mã QR.",
        }
    }
}

/// A classified password-login failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginFailure {
    pub kind: LoginFailureKind,
    /// Redacted technical detail (cause chain), at most [`DETAIL_MAX_CHARS`]; may be empty.
    pub detail: String,
}

impl LoginFailure {
    /// Classify `err` by type first; see the module documentation.
    #[must_use]
    pub fn classify(err: &anyhow::Error) -> Self {
        let session_code = err
            .chain()
            .find_map(|cause| cause.downcast_ref::<SessionError>())
            .map(|e| e.code);
        let network = err.chain().any(|cause| {
            cause
                .downcast_ref::<reqwest::Error>()
                .is_some_and(|e| e.is_connect() || e.is_timeout() || e.is_request())
        });
        Self {
            kind: LoginFailureKind::from_parts(session_code, network, &err.to_string()),
            detail: truncate_chars(&scrub_secrets(&format_transport_error(err)), DETAIL_MAX_CHARS),
        }
    }

    /// Authenticated, but the account information could not be read.
    #[must_use]
    pub fn account_info_missing() -> Self {
        Self { kind: LoginFailureKind::AccountInfoMissing, detail: String::new() }
    }

    /// The text shown in the login box: title, then hint.
    #[must_use]
    pub fn message(&self) -> String {
        format!("{}. {}", self.kind.title(), self.kind.hint())
    }

    /// English log line for `login_errors.log`: kind and detail, with `key=value` / `key: value`
    /// secrets scrubbed even outside URLs (server text is not trusted to be clean).
    #[must_use]
    pub fn log_line(&self) -> String {
        scrub_secrets(&format!("password login failed: {:?}: {}", self.kind, self.detail))
    }
}

/// Keys whose values never reach a log line; longer keys first so `password` wins over `passw`.
const SECRET_KEYS: [&str; 13] = [
    "proxy-authorization",
    "authorization",
    "zpw_sek", "zpw_enk", "zcid_ext", "zcid", "password", "passw", "cookie", "signkey", "token",
    "imei", "secret_key",
];

/// Replace the value after any [`SECRET_KEYS`] entry followed by `=` or `:` with `<redacted>`.
fn scrub_secrets(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let starts_word = text[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        if starts_word {
            if let Some(end) = SECRET_KEYS
                .iter()
                .find(|key| lower[i..].starts_with(*key))
                .and_then(|key| {
                    let header = key.ends_with("authorization") || *key == "cookie";
                    secret_value_span(text, i + key.len(), header)
                })
            {
                let (value_start, value_end) = end;
                out.push_str(&text[i..value_start]);
                out.push_str("<redacted>");
                i = value_end;
                continue;
            }
        }
        let Some(ch) = text[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// After a key ending at `at`: the byte span of its value when a `=` or `:` follows. The key may be
/// quoted, as in JSON, also within another text; the value may be too, or be a list. The value of a
/// `header` goes on over all of its pairs.
fn secret_value_span(text: &str, at: usize, header: bool) -> Option<(usize, usize)> {
    let rest = text[at..].trim_start();
    let rest = rest.trim_start_matches('\\').strip_prefix(['"', '\'']).unwrap_or(rest).trim_start();
    let is_header = header && rest.starts_with(':');
    let value = rest.strip_prefix(['=', ':'])?.trim_start();
    let start = text.len() - value.len();
    let inner = value.trim_start_matches('\\');
    if let Some(quote) = inner.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        // JSON inside a quoted text has `\"` around the value; a longer run of `\` belongs to it.
        let depth = value.len() - inner.len();
        let slashes = |end: usize| inner[1..end].bytes().rev().take_while(|b| *b == b'\\').count();
        let closing = inner.char_indices().skip(1).find(|(at, c)| *c == quote && slashes(*at) <= depth);
        let end = closing.map_or(inner.len(), |(at, _)| at + 1);
        return Some((start, start + depth + end));
    }
    if value.starts_with(['[', '{']) {
        let mut depth = 0_usize;
        let end = value.char_indices().find(|(_, c)| {
            match c {
                '[' | '{' => depth += 1,
                ']' | '}' => depth -= 1,
                _ => {}
            }
            depth == 0
        });
        return Some((start, start + end.map_or(value.len(), |(at, _)| at + 1)));
    }
    let scheme = ["bearer ", "basic ", "digest "]
        .iter()
        .find(|scheme| value.get(..scheme.len()).is_some_and(|head| head.eq_ignore_ascii_case(scheme)))
        .map_or(0, |scheme| scheme.len());
    let token = value[scheme..].trim_start();
    if is_header {
        // Pairs such as `a=1; b="2 3"`: a blank ends them unless it follows a separator or is quoted.
        let (mut quoted, mut last) = (false, ' ');
        let end = token.char_indices().find(|&(_, c)| {
            let ends = matches!(c, '\r' | '\n') || (c.is_whitespace() && !quoted && !matches!(last, ';' | ',' | ' '));
            quoted ^= c == '"';
            last = c;
            ends
        });
        return Some((start, text.len() - token.len() + end.map_or(token.len(), |(at, _)| at)));
    }
    let len = token
        .find(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | ',' | '"' | '\'' | ')'))
        .unwrap_or(token.len());
    Some((start, text.len() - token.len() + len))
}

fn truncate_chars(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => text[..end].to_string(),
        None => text.to_string(),
    }
}
