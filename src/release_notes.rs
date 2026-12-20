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
    strip_links(
        line.trim()
            .trim_start_matches(|c: char| {
                c.is_whitespace()
                    || matches!(c, '#' | '-' | '*' | '>' | '•' | '\u{fe0f}' | '\u{200d}')
                    || ('\u{1f000}'..='\u{1faff}').contains(&c)
                    || ('\u{2600}'..='\u{27ff}').contains(&c)
            })
            .trim(),
    )
    .replace("**", "")
    .replace("__", "")
    .replace('`', "")
}

/// Replace Markdown links `[text](url)` with their visible text.
fn strip_links(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let Some(close) = after.find("](") else { break };
        let Some(end) = after[close + 2..].find(')') else { break };
        out.push_str(&rest[..open]);
        out.push_str(&after[..close]);
        rest = &after[close + 2 + end + 1..];
    }
    out.push_str(rest);
    out
}

fn has_link(line: &str) -> bool {
    line.contains("](") || line.contains("http://") || line.contains("https://")
}

/// One release-note entry: an optional bold lead ("**Hội thoại**: …") and its body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteItem {
    pub title: Option<String>,
    pub text: String,
}

/// A titled group of entries, in the order the release body lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteSection {
    pub heading: String,
    pub items: Vec<NoteItem>,
}

fn split_item(raw: &str) -> NoteItem {
    let trimmed = raw.trim_start();
    let body = ["- ", "* ", "+ ", "• "]
        .iter()
        .find_map(|marker| trimmed.strip_prefix(marker))
        .unwrap_or(trimmed)
        .trim_start();
    if let Some(after) = body.strip_prefix("**") {
        if let Some(end) = after.find("**") {
            let title = plain_line(after[..end].trim().trim_end_matches(':'));
            let text = plain_line(after[end + 2..].trim_start().trim_start_matches(':'));
            if !title.is_empty() {
                return NoteItem { title: Some(title), text };
            }
        }
    }
    NoteItem { title: None, text: plain_line(raw) }
}

fn canonical_heading(clean: &str) -> String {
    let lower = clean.to_lowercase();
    if lower.contains("tính năng mới") || lower.starts_with("feature") || lower == "added" {
        "Tính năng mới".into()
    } else if lower.contains("sửa lỗi") || lower.starts_with("fix") || lower.starts_with("bug") {
        "Sửa lỗi".into()
    } else if lower.contains("cải tiến") || lower.starts_with("improve") || lower == "changed" {
        "Cải tiến".into()
    } else {
        clean.to_owned()
    }
}

/// Structured release notes for the in-app viewer. Keeps the author's own headings
/// (merging repeats), splits bold leads from their text, and drops what is noise
/// inside the app: installation/checksum sections, the auto-generated "What's Changed"
/// PR list, "Full Changelog" links, HTML comments, code, images, tables and the
/// preamble's documentation pointers.
pub fn sections(markdown: &str) -> Vec<NoteSection> {
    let mut out: Vec<NoteSection> = Vec::new();
    let mut current: Option<usize> = None;
    let mut in_preamble = true;
    let mut code = false;
    let mut comment = false;
    let mut skip_level: Option<usize> = None;
    for line in markdown.lines() {
        let raw = line.trim();
        if comment {
            comment = !raw.contains("-->");
            continue;
        }
        if raw.starts_with("<!--") {
            comment = !raw.contains("-->");
            continue;
        }
        if raw.starts_with("```") || raw.starts_with("~~~") {
            code = !code;
            continue;
        }
        if code || raw.is_empty() || raw.starts_with("![") || raw.starts_with('|') {
            continue;
        }
        if raw.starts_with('#') {
            let level = raw.chars().take_while(|&c| c == '#').count();
            let clean = plain_line(raw);
            if clean.is_empty() {
                continue;
            }
            in_preamble = false;
            if skip_level.is_some_and(|skip| level > skip) {
                continue;
            }
            skip_level = None;
            let lower = clean.to_lowercase();
            if ["cài đặt", "installation", "download", "checksum", "what's changed", "new contributors"]
                .iter()
                .any(|noise| lower.contains(noise))
            {
                skip_level = Some(level);
                current = None;
                continue;
            }
            let heading = canonical_heading(&clean);
            current = Some(match out.iter().position(|section| section.heading == heading) {
                Some(index) => index,
                None => {
                    out.push(NoteSection { heading, items: Vec::new() });
                    out.len() - 1
                }
            });
            continue;
        }
        if skip_level.is_some() {
            continue;
        }
        let lower = raw.to_lowercase();
        if lower.contains("full changelog") || (in_preamble && has_link(raw)) {
            continue;
        }
        let item = split_item(raw);
        if item.text.is_empty() && item.title.is_none() {
            continue;
        }
        let index = match current {
            Some(index) => index,
            None => {
                let heading = if in_preamble { String::new() } else { "Cải tiến".into() };
                let index = match out.iter().position(|section| section.heading == heading) {
                    Some(index) => index,
                    None => {
                        out.push(NoteSection { heading, items: Vec::new() });
                        out.len() - 1
                    }
                };
                if !in_preamble {
                    current = Some(index);
                }
                index
            }
        };
        out[index].items.push(item);
    }
    out.retain(|section| !section.items.is_empty());
    out
}

/// Flat view of [`sections`]: heading plus one plain line per entry.
pub fn groups(markdown: &str) -> Vec<(String, Vec<String>)> {
    sections(markdown)
        .into_iter()
        .map(|section| {
            let lines = section
                .items
                .into_iter()
                .map(|item| match item.title {
                    Some(title) if item.text.is_empty() => title,
                    Some(title) => format!("{title}: {}", item.text),
                    None => item.text,
                })
                .collect();
            (section.heading, lines)
        })
        .collect()
}
