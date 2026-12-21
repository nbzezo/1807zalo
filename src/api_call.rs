//! One way to build an encoded Zalo API request and to open its response.
//!
//! The request bytes are the ones callers used to build by hand (same `encoded_params`, same
//! parameter order); what changes is the response side: a payload that fails to decrypt, or
//! one carrying a non-zero `error_code`, is a typed [`ApiError`] instead of a raw envelope
//! the caller has to second-guess. `Session::call_get` / `Session::call_post` use these.

use std::sync::Arc;

use serde_json::Value;

/// The error `Session::send` returned, kept whole so its cause chain (for example a
/// `reqwest::Error`) still reaches callers that look for it.
#[derive(Debug, Clone)]
pub struct SendFailure(Arc<anyhow::Error>);

impl SendFailure {
    fn into_anyhow(self) -> anyhow::Error {
        Arc::try_unwrap(self.0).unwrap_or_else(|shared| anyhow::anyhow!("{shared:#}"))
    }
}

impl From<&str> for SendFailure {
    fn from(message: &str) -> Self {
        Self(Arc::new(anyhow::anyhow!("{message}")))
    }
}

impl PartialEq for SendFailure {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || format!("{:#}", self.0) == format!("{:#}", other.0)
    }
}

impl Eq for SendFailure {}

impl std::fmt::Display for SendFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:#}", self.0)
    }
}

/// Why an API call did not return data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    /// No session key yet.
    NotLoggedIn,
    /// The request did not get a usable HTTP answer (connection, timeout, HTTP status).
    Transport(SendFailure),
    /// `data` was encrypted but could not be decrypted to JSON.
    Decrypt(String),
    /// The plain response carried a non-zero `error_code`, so `Session::send` refused it.
    Rejected { code: i64, message: String },
    /// The opened (possibly decrypted) envelope carried a non-zero `error_code`.
    Api { code: i64, message: String },
}

impl ApiError {
    /// The server rejected the credentials (session expired or kicked).
    pub fn is_auth(&self) -> bool {
        matches!(self, Self::Api { code, .. } | Self::Rejected { code, .. }
            if crate::session::AUTH_ERROR_CODES.contains(code))
    }
}

impl ApiError {
    /// Into `anyhow`, keeping server codes as [`crate::session::SessionError`] so code that
    /// asks `SessionStatus::from_error` still sees an expired session.
    pub fn into_anyhow(self) -> anyhow::Error {
        match self {
            Self::Api { code, message } | Self::Rejected { code, message } => {
                crate::session::SessionError::new(code, message).into()
            }
            Self::Transport(failure) => failure.into_anyhow(),
            other => anyhow::Error::new(other),
        }
    }
}

/// Whether an opened envelope says `error_code: 0` explicitly.
pub fn has_zero_code(v: &Value) -> bool {
    v.get("error_code").and_then(Value::as_i64) == Some(0)
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotLoggedIn => f.write_str("chưa đăng nhập"),
            Self::Transport(e) => write!(f, "lỗi kết nối: {e}"),
            Self::Decrypt(e) => write!(f, "không giải mã được phản hồi: {e}"),
            Self::Api { code, message } | Self::Rejected { code, message } => {
                write!(f, "máy chủ trả lỗi {code}: {message}")
            }
        }
    }
}

impl std::error::Error for ApiError {}

/// `{base}{path}?{common}&params={enc}{tail}`; `tail` holds the parameters that follow `params`
/// (for example `&os=8`), so the order stays what the endpoint was called with.
pub fn encoded_get_url(base: &str, path: &str, common: &str, enc: &str, tail: &str) -> String {
    format!("{base}{path}?{common}&params={enc}{tail}")
}

/// `{path}?{common}&params={enc}{tail}`, for endpoints whose host comes from failover.
pub fn encoded_get_path(path: &str, common: &str, enc: &str, tail: &str) -> String {
    encoded_get_url("", path, common, enc, tail)
}

/// `{path}?{common}`, for endpoints whose host comes from failover.
pub fn encoded_post_path(path: &str, common: &str) -> String {
    encoded_post_url("", path, common)
}

/// `{base}{path}?{common}`; the encoded body goes in the form as `params=...`.
pub fn encoded_post_url(base: &str, path: &str, common: &str) -> String {
    format!("{base}{path}?{common}")
}

/// `{base}{path}?{common}` for a `GET` that sends no encoded `params` (for example the group list).
pub fn unencoded_get_url(base: &str, path: &str, common: &str) -> String {
    format!("{base}{path}?{common}")
}

/// `{path}?{common}`, a [`unencoded_get_url`] for endpoints whose host comes from failover.
pub fn unencoded_get_path(path: &str, common: &str) -> String {
    unencoded_get_url("", path, common)
}

/// `configured`, or `fallback` when it is empty, without trailing slashes.
pub fn api_host<'a>(configured: &'a str, fallback: &'a str) -> &'a str {
    if configured.is_empty() { fallback } else { configured }.trim_end_matches('/')
}

/// Decrypt `data` the way `Session::maybe_decrypt` does, leaving `error_code` to the caller.
///
/// # Errors
/// [`ApiError::Decrypt`] when `data` looks encrypted but does not decrypt to JSON.
pub fn open_payload(resp: Value, key: &[u8]) -> Result<Value, ApiError> {
    let encrypted = match resp.get("data").and_then(Value::as_str) {
        Some(b64) if !b64.is_empty() && !b64.starts_with('{') && !key.is_empty() => Some(b64),
        _ => None,
    };
    match encrypted {
        None => Ok(resp),
        Some(b64) => {
            let plain = crate::crypto::decode_aes(key, b64).map_err(|e| ApiError::Decrypt(e.to_string()))?;
            serde_json::from_str::<Value>(&plain).map_err(|e| ApiError::Decrypt(format!("not JSON ({e})")))
        }
    }
}

/// [`open_payload`] for the answer to a message send: a body that does not decrypt gives back
/// the raw envelope, as `Session::maybe_decrypt` did. `Session::send` has already accepted that
/// envelope (HTTP success, no non-zero `error_code`), so the server most likely took the message;
/// an error here would read as a certain failure (`outgoing::failure_state`) and the message
/// could go out twice.
pub fn open_sent_payload(resp: Value, key: &[u8]) -> Value {
    match open_payload(resp.clone(), key) {
        Ok(opened) => opened,
        Err(_) => resp,
    }
}

/// [`open_payload`], then a non-zero `error_code` becomes [`ApiError::Api`].
///
/// # Errors
/// [`ApiError::Decrypt`] as in [`open_payload`]; [`ApiError::Api`] for a non-zero code.
pub fn open_envelope(resp: Value, key: &[u8]) -> Result<Value, ApiError> {
    let opened = open_payload(resp, key)?;
    match opened.get("error_code").and_then(Value::as_i64) {
        Some(code) if code != 0 => Err(ApiError::Api {
            code,
            message: opened
                .get("error_message")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string(),
        }),
        _ => Ok(opened),
    }
}

/// Sort an error from `Session::get` / `post_form` into [`ApiError`].
pub fn classify_send_error(err: anyhow::Error) -> ApiError {
    match err.downcast_ref::<crate::session::SessionError>() {
        Some(e) => ApiError::Rejected { code: e.code, message: e.message.clone() },
        None => ApiError::Transport(SendFailure(Arc::new(err))),
    }
}
