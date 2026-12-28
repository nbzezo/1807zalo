//! API key storage for LLM providers (ctdozlite's own auth, NOT opencode's).
//!
//! Priority: env (`CTDOZ_API_KEY` / per-vendor `<NAME>_API_KEY`) → OS keychain
//! (`ctdozlite/llm-api-key`) → settings field. Never reads another app's auth files.
//!
//! Commands (via `zlite --auth ...`):
//! - `status` [provider] : where the key would come from (value masked).
//! - `set <key>` : store in OS keychain.
//! - `clear` : delete from keychain.

#[cfg(target_os = "macos")]
use anyhow::Context;
use anyhow::Result;

pub const SERVICE: &str = "ctdozlite";
pub const ACCOUNT: &str = "llm-api-key";

/// Where the effective key came from (value never logged).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    Env,
    Keychain,
    Settings,
    None,
}

/// Resolve the effective key. `settings_key`: value from app_settings.json.
/// If `env_name` is Some, that env var wins over generic `CTDOZ_API_KEY`.
pub fn resolve_key_for(settings_key: &str, env_name: Option<&str>) -> (String, KeySource) {
    if let Some(name) = env_name {
        if let Ok(k) = std::env::var(name) {
            if !k.trim().is_empty() {
                return (k, KeySource::Env);
            }
        }
    }
    if let Ok(k) = std::env::var("CTDOZ_API_KEY") {
        if !k.trim().is_empty() {
            return (k, KeySource::Env);
        }
    }
    if let Ok(k) = keychain_get() {
        if !k.trim().is_empty() {
            return (k, KeySource::Keychain);
        }
    }
    if !settings_key.trim().is_empty() {
        return (settings_key.trim().to_string(), KeySource::Settings);
    }
    (String::new(), KeySource::None)
}

/// Back-compat: generic resolution without vendor env.
pub fn resolve_key(settings_key: &str) -> (String, KeySource) {
    resolve_key_for(settings_key, None)
}

/// The key saved in `app_settings.json`, opened; empty when there is none.
pub fn saved_settings_key() -> String {
    std::fs::read_to_string("app_settings.json")
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("llm_api_key").and_then(|k| k.as_str()).map(open_stored_key))
        .unwrap_or_default()
}

/// Read the saved form of the key: sealed by [`stored_key::serialize`], or plain text from an
/// older version. A key sealed on another machine cannot be opened and has to be typed again.
pub fn open_stored_key(raw: &str) -> String {
    if !crate::session_vault::is_vault_envelope(raw) {
        return raw.to_owned();
    }
    match crate::session_vault::open_session_json(raw) {
        Ok(opened) => opened.plaintext.to_string(),
        Err(e) => {
            crate::logger::log_error("auth::open_stored_key", &e.to_string());
            String::new()
        }
    }
}

/// How `app_settings.json` holds the key: sealed for this Windows user, plain elsewhere.
///
/// shortcut: Linux and macOS stay plain because sealing there runs a keychain program at every
/// save of the settings, seal once per change when those builds are released.
pub mod stored_key {
    pub fn serialize<S: serde::Serializer>(key: &str, out: S) -> Result<S::Ok, S::Error> {
        if cfg!(windows) && !key.is_empty() {
            let sealed = crate::session_vault::seal_session_json(key.as_bytes())
                .and_then(|bytes| Ok(String::from_utf8(bytes)?));
            match sealed {
                Ok(sealed) => return out.serialize_str(&sealed),
                Err(e) => crate::logger::log_error("auth::stored_key", &e.to_string()),
            }
        }
        out.serialize_str(key)
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(raw: D) -> Result<String, D::Error> {
        <String as serde::Deserialize>::deserialize(raw).map(|raw| super::open_stored_key(&raw))
    }
}

pub fn describe_source(s: KeySource) -> &'static str {
    match s {
        KeySource::Env => "env",
        KeySource::Keychain => "OS keychain (ctdozlite/llm-api-key)",
        KeySource::Settings => "app_settings.json",
        KeySource::None => "chưa có",
    }
}

#[cfg(target_os = "macos")]
pub fn keychain_get() -> Result<String> {
    let out = std::process::Command::new("security")
        .args(["find-generic-password", "-s", SERVICE, "-a", ACCOUNT, "-w"])
        .output()
        .context("gọi security thất bại")?;
    if !out.status.success() {
        anyhow::bail!("keychain: chưa lưu (dùng --auth set)");
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(target_os = "macos")]
pub fn keychain_set(key: &str) -> Result<()> {
    let _ = std::process::Command::new("security")
        .args(["delete-generic-password", "-s", SERVICE, "-a", ACCOUNT])
        .output();
    let st = std::process::Command::new("security")
        .args(["add-generic-password", "-s", SERVICE, "-a", ACCOUNT, "-w", key])
        .status()
        .context("gọi security thất bại")?;
    if !st.success() {
        anyhow::bail!("keychain: lưu thất bại");
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn keychain_clear() -> Result<()> {
    let st = std::process::Command::new("security")
        .args(["delete-generic-password", "-s", SERVICE, "-a", ACCOUNT])
        .status()
        .context("gọi security thất bại")?;
    if !st.success() {
        anyhow::bail!("keychain: không có gì để xóa (hoặc lỗi)");
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn keychain_get() -> Result<String> {
    anyhow::bail!("keychain chỉ hỗ trợ macOS (dùng env CTDOZ_API_KEY)")
}

#[cfg(not(target_os = "macos"))]
pub fn keychain_set(_key: &str) -> Result<()> {
    anyhow::bail!("keychain chỉ hỗ trợ macOS (dùng env CTDOZ_API_KEY)")
}

#[cfg(not(target_os = "macos"))]
pub fn keychain_clear() -> Result<()> {
    anyhow::bail!("keychain chỉ hỗ trợ macOS (dùng env CTDOZ_API_KEY)")
}

pub fn mask(key: &str) -> String {
    if key.is_empty() {
        "(trống)".to_string()
    } else if key.len() <= 8 {
        "••••".to_string()
    } else {
        format!("{}…{}", &key[..4], &key[key.len() - 4..])
    }
}
