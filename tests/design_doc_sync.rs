//! Keeps the `docs/DESIGN.md` frontmatter in sync with the code (UI/UX plan, wave 4, PR-13):
//! every color key must equal its `ui_core::tokens` value, every token must be documented, and the
//! typography entries must match `ui_core::type_scale`. Reads the repository file only.

use std::collections::BTreeMap;
use zalo_rust::ui_core::tokens::{palette, Rgb};
use zalo_rust::ui_core::type_scale::{line_height, size, TextRole};

const DESIGN_MD: &str = include_str!("../docs/DESIGN.md");

/// Doc keys that use a shorter name than the token field.
const ALIASES: [(&str, &str); 1] = [("online", "accent_online")];

/// `section -> key -> value` for the two-level frontmatter maps (`colors`, `typography.*`).
fn frontmatter() -> (BTreeMap<String, String>, BTreeMap<String, BTreeMap<String, String>>) {
    let text = DESIGN_MD.replace("\r\n", "\n");
    let body = text
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---"))
        .map(|(front, _)| front)
        .expect("DESIGN.md starts with a --- frontmatter block");
    let mut colors = BTreeMap::new();
    let mut typography: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut section = String::new();
    let mut entry = String::new();
    for line in body.lines() {
        let indent = line.len() - line.trim_start().len();
        let Some((key, value)) = line.trim().split_once(':') else {
            continue;
        };
        let value = value.trim().trim_matches('"').to_string();
        match indent {
            0 => section = key.to_string(),
            2 if section == "colors" => {
                colors.insert(key.to_string(), value);
            }
            2 if section == "typography" => entry = key.to_string(),
            4 if section == "typography" => {
                typography.entry(entry.clone()).or_default().insert(key.to_string(), value);
            }
            _ => {}
        }
    }
    (colors, typography)
}

fn hex(rgb: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

fn field_for(doc_name: &str) -> String {
    let snake = doc_name.replace('-', "_");
    ALIASES
        .iter()
        .find(|(alias, _)| *alias == snake)
        .map_or(snake, |(_, field)| field.to_string())
}

fn mode_tokens(dark: bool) -> BTreeMap<String, String> {
    let t = palette(dark);
    let mut map: BTreeMap<String, String> =
        t.opaque_entries().iter().map(|(name, rgb)| (name.to_string(), hex(*rgb))).collect();
    let [r, g, b, a] = t.scrim;
    map.insert("scrim".into(), format!("#{r:02X}{g:02X}{b:02X}{a:02X}"));
    map
}

#[test]
fn every_documented_color_matches_the_token() {
    let (colors, _) = frontmatter();
    assert!(!colors.is_empty(), "no colors parsed from DESIGN.md");
    let mut mismatches = Vec::new();
    for (key, value) in &colors {
        let (dark, name) = if let Some(rest) = key.strip_prefix("dark-") {
            (true, rest)
        } else if let Some(rest) = key.strip_prefix("light-") {
            (false, rest)
        } else {
            mismatches.push(format!("{key}: must start with dark- or light-"));
            continue;
        };
        let field = field_for(name);
        match mode_tokens(dark).get(&field) {
            Some(expected) if expected.eq_ignore_ascii_case(value) => {}
            Some(expected) => mismatches.push(format!("{key}: doc {value}, code {expected}")),
            None => mismatches.push(format!("{key}: no token `{field}` in ui_core::tokens")),
        }
    }
    assert!(mismatches.is_empty(), "DESIGN.md colors out of sync:\n{}", mismatches.join("\n"));
}

#[test]
fn every_token_is_documented() {
    let (colors, _) = frontmatter();
    let documented: Vec<(bool, String)> = colors
        .keys()
        .filter_map(|k| {
            k.strip_prefix("dark-")
                .map(|n| (true, field_for(n)))
                .or_else(|| k.strip_prefix("light-").map(|n| (false, field_for(n))))
        })
        .collect();
    let mut missing = Vec::new();
    for dark in [true, false] {
        for field in mode_tokens(dark).keys() {
            if !documented.contains(&(dark, field.clone())) {
                missing.push(format!("{}-{}", if dark { "dark" } else { "light" }, field.replace('_', "-")));
            }
        }
    }
    assert!(missing.is_empty(), "tokens missing from DESIGN.md: {}", missing.join(", "));
}

#[test]
fn typography_matches_the_type_scale() {
    let (_, typography) = frontmatter();
    let roles = [
        ("caption", TextRole::Caption),
        ("label", TextRole::Label),
        ("body", TextRole::Body),
        ("title", TextRole::Title),
        ("heading", TextRole::Heading),
    ];
    let px = |v: &str| v.trim_end_matches("px").parse::<f32>().unwrap_or(f32::NAN);
    for (name, role) in roles {
        let entry = typography.get(name).unwrap_or_else(|| panic!("typography.{name} missing"));
        let doc_size = px(entry.get("fontSize").map_or("", String::as_str));
        let doc_line = px(entry.get("lineHeight").map_or("", String::as_str));
        assert!((doc_size - size(role)).abs() < 0.01, "typography.{name}.fontSize {doc_size} != {}", size(role));
        assert!((doc_line - line_height(role)).abs() < 0.01, "typography.{name}.lineHeight {doc_line} != {}", line_height(role));
        assert_eq!(entry.get("fontFamily").map(String::as_str), Some("Be Vietnam Pro"));
    }
}

#[test]
fn typography_section_states_the_minimum_size() {
    assert!(DESIGN_MD.contains("MIN_TEXT_SIZE"), "DESIGN.md must state the 11px floor");
    assert!(DESIGN_MD.contains("| `Caption` | 11 / 15 |"));
}
