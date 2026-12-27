//! Keeps the `docs/DESIGN.md` frontmatter in sync with the code (UI/UX plan, wave 4, PR-13):
//! every color key must equal its `ui_core::tokens` value, every token must be documented, and the
//! typography entries must match `ui_core::type_scale`. Reads the repository file only.

use std::collections::BTreeMap;
use zalo_rust::ui_core::tokens::{PaletteTokens, Rgb, DARK, DEPTH_DARK, DEPTH_LIGHT, LIGHT};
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

/// Prefix of the doc keys of each built-in palette.
const PALETTES: [(&str, &PaletteTokens); 4] =
    [("depth-dark-", &DEPTH_DARK), ("depth-light-", &DEPTH_LIGHT), ("dark-", &DARK), ("light-", &LIGHT)];

fn documented_tokens(t: &PaletteTokens) -> BTreeMap<String, String> {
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
        let named = PALETTES.iter().find_map(|(prefix, tokens)| Some((*tokens, key.strip_prefix(prefix)?)));
        let Some((tokens, name)) = named else {
            mismatches.push(format!("{key}: must start with the prefix of a palette"));
            continue;
        };
        let field = field_for(name);
        match documented_tokens(tokens).get(&field) {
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
    let mut missing = Vec::new();
    for (prefix, tokens) in PALETTES {
        let documented: Vec<String> = colors.keys().filter_map(|key| key.strip_prefix(prefix)).map(field_for).collect();
        for field in documented_tokens(tokens).keys() {
            if !documented.contains(field) {
                missing.push(format!("{prefix}{}", field.replace('_', "-")));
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
