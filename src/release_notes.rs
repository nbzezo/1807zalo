//! Offline release notes and per-run notification policy, independent of update transport.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CachedRelease {
    pub version: String,
    pub body: String,
    pub url: String,
}

impl CachedRelease {
    pub fn is_installed(&self, installed: &str) -> bool {
        self.version.trim_start_matches('v') == installed.trim_start_matches('v')
    }

    pub fn save_before_install(&self, root: &std::path::Path) -> anyhow::Result<()> {
        let path = cache_path(root, &self.version)?;
        std::fs::create_dir_all(root.join("release_notes"))?;
        crate::data_dir::write_private_atomic(&path, &serde_json::to_vec(self)?)?;
        Ok(())
    }
}

fn cache_path(root: &std::path::Path, version: &str) -> anyhow::Result<std::path::PathBuf> {
    if version.is_empty()
        || version.len() > 128
        || !version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+'))
    {
        anyhow::bail!("Phiên bản phát hành không hợp lệ");
    }
    Ok(root.join("release_notes").join(format!("{version}.json")))
}

pub fn load_installed(
    root: &std::path::Path,
    version: &str,
) -> anyhow::Result<Option<CachedRelease>> {
    let path = cache_path(root, version)?;
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let release: CachedRelease = serde_json::from_slice(&bytes)?;
    if !release.is_installed(version) {
        anyhow::bail!("Ghi chú không khớp phiên bản đang dùng");
    }
    Ok(Some(release))
}

#[derive(Default)]
pub struct UpdateNotices {
    seen: HashSet<String>,
}
impl UpdateNotices {
    pub fn announce(&mut self, version: &str, silent: bool, skipped: &str) -> bool {
        if silent && (version == skipped || self.seen.contains(version)) {
            return false;
        }
        self.seen.insert(version.into());
        true
    }
}

pub fn plain_line(line: &str) -> String {
    line.trim()
        .trim_start_matches(|c: char| {
            c.is_whitespace()
                || matches!(c, '#' | '-' | '*' | '>' | '•' | '\u{fe0f}' | '\u{200d}')
                || ('\u{1f000}'..='\u{1faff}').contains(&c)
                || ('\u{2600}'..='\u{27ff}').contains(&c)
        })
        .trim()
        .replace("**", "")
        .replace("__", "")
        .replace('`', "")
}

/// Preserve meaningful text; ignore installation commands, images, tables and fenced code.
pub fn groups(markdown: &str) -> Vec<(&'static str, Vec<String>)> {
    let mut groups = [Vec::new(), Vec::new(), Vec::new()];
    let mut section = 1;
    let mut code = false;
    let mut install = false;
    for line in markdown.lines() {
        let raw = line.trim();
        if raw.starts_with("```") || raw.starts_with("~~~") {
            code = !code;
            continue;
        }
        if code || raw.is_empty() || raw.starts_with("![") || raw.starts_with('|') {
            continue;
        }
        let clean = plain_line(raw);
        if clean.is_empty() {
            continue;
        }
        if raw.starts_with('#') {
            let heading = clean.to_lowercase();
            install = heading.contains("cài đặt")
                || heading.contains("installation")
                || heading.contains("download")
                || heading.contains("checksum");
            section = if heading.contains("tính năng")
                || heading.contains("feature")
                || heading == "added"
            {
                0
            } else if heading.contains("sửa lỗi") || heading.contains("fix") {
                2
            } else {
                1
            };
            continue;
        }
        if install {
            continue;
        }
        groups[section].push(clean);
    }
    ["Tính năng mới", "Cải tiến", "Sửa lỗi"]
        .into_iter()
        .zip(groups)
        .filter(|(_, lines)| !lines.is_empty())
        .collect()
}
