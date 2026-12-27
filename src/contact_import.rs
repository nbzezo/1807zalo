//! Reading an address book: vCard files, Google Contacts CSV files and Google People API pages.
//!
//! Pure parsing, without network or storage. Names and phone numbers are private data: nothing
//! here logs them, and errors never quote the input.

use std::collections::BTreeMap;

use serde_json::Value;

/// Largest address book file that is read.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// One person of an address book.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportedContact {
    pub name: String,
    /// Numbers as written in the source.
    pub phones: Vec<String>,
}

/// Read an address book file; the content decides the format, not the file name.
///
/// # Errors
/// Returns a Vietnamese reason when the file is neither a vCard nor a CSV with phone columns.
pub fn parse_file(bytes: &[u8]) -> Result<Vec<ImportedContact>, String> {
    let text = decode_text(bytes);
    let contacts = if text.lines().any(|line| line.trim().eq_ignore_ascii_case("BEGIN:VCARD")) {
        parse_vcard(&text)
    } else {
        parse_google_csv(&text)
            .ok_or("Tệp không phải danh bạ .vcf hoặc .csv xuất từ Google Danh bạ.")?
    };
    if contacts.is_empty() {
        return Err("Tệp không có liên hệ nào kèm số điện thoại.".into());
    }
    Ok(contacts)
}

/// Decode UTF-8 or UTF-16 text, with or without a byte order mark.
pub fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|pair| read(*pair)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn clean_name(name: &str) -> String {
    let joined = name.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::text_norm::nfc(&joined).into_owned()
}

fn push_contact(out: &mut Vec<ImportedContact>, name: &str, phones: Vec<String>) {
    let phones: Vec<String> = phones.into_iter().map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()).collect();
    if !phones.is_empty() {
        out.push(ImportedContact { name: clean_name(name), phones });
    }
}

/// Join the folded lines of a vCard: a line that starts with a blank continues the one before,
/// and so does the line after a quoted-printable value that ends in `=`.
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut soft_break = false;
    for raw in text.lines() {
        let folded = raw.strip_prefix([' ', '\t']);
        match lines.last_mut() {
            Some(last) if soft_break => {
                last.pop();
                last.push_str(raw);
            }
            Some(last) if folded.is_some() => last.push_str(folded.unwrap_or_default()),
            _ => lines.push(raw.to_owned()),
        }
        soft_break = lines.last().is_some_and(|line| line.ends_with('=') && is_quoted_printable(line));
    }
    lines
}

fn is_quoted_printable(line: &str) -> bool {
    line.split(':').next().is_some_and(|head| head.to_ascii_uppercase().contains("QUOTED-PRINTABLE"))
}

fn decode_quoted_printable(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'=')
            .then(|| bytes.get(i + 1..i + 3))
            .flatten()
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Split a structured vCard value at unescaped `;` and undo the escapes.
fn vcard_parts(value: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        let c = match c {
            ';' => {
                parts.push(String::new());
                continue;
            }
            '\\' => match chars.next() {
                Some('n' | 'N') => ' ',
                Some(escaped) => escaped,
                None => break,
            },
            c => c,
        };
        if let Some(last) = parts.last_mut() {
            last.push(c);
        }
    }
    parts
}

/// Parse vCard 2.1, 3.0 and 4.0 text. Cards without a phone number are left out.
pub fn parse_vcard(text: &str) -> Vec<ImportedContact> {
    let mut out = Vec::new();
    let (mut full, mut structured, mut org, mut phones) = (String::new(), String::new(), String::new(), Vec::new());
    for line in unfold(text) {
        let Some((head, value)) = line.split_once(':') else {
            continue;
        };
        let property = head.split(';').next().unwrap_or_default();
        let property = property.rsplit('.').next().unwrap_or_default().trim().to_ascii_uppercase();
        let value = if is_quoted_printable(&line) { decode_quoted_printable(value) } else { value.to_owned() };
        match property.as_str() {
            "BEGIN" => {
                (full, structured, org) = Default::default();
                phones = Vec::new();
            }
            "FN" => full = vcard_parts(&value).join(" "),
            "N" => {
                let parts = vcard_parts(&value);
                let part = |i: usize| parts.get(i).map(String::as_str).unwrap_or_default();
                structured = [part(3), part(1), part(2), part(0), part(4)].join(" ");
            }
            "ORG" => org = vcard_parts(&value).join(" "),
            "TEL" => {
                let number = value.trim();
                let number = number.get(..4).filter(|p| p.eq_ignore_ascii_case("tel:")).map_or(number, |_| &number[4..]);
                phones.push(number.to_owned());
            }
            "END" => {
                let name = [&full, &structured, &org].into_iter().find(|n| !n.trim().is_empty());
                push_contact(&mut out, name.map_or("", String::as_str), std::mem::take(&mut phones));
            }
            _ => {}
        }
    }
    out
}

/// Split CSV text into rows (RFC 4180: quoted fields, doubled quotes, line breaks in quotes).
fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if field.is_empty() => quoted = true,
            c if quoted => field.push(c),
            ',' => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            c => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Parse a CSV export of contacts.google.com, in the current layout (`First Name`, …,
/// `Phone 1 - Value`) or the older one (`Name`, `Given Name`, …). `None` without phone columns.
pub fn parse_google_csv(text: &str) -> Option<Vec<ImportedContact>> {
    let mut rows = csv_rows(text).into_iter();
    let header: Vec<String> = rows.next()?.iter().map(|h| h.trim().to_ascii_lowercase()).collect();
    let phone_columns: Vec<usize> = header
        .iter()
        .enumerate()
        .filter(|(_, h)| h.starts_with("phone ") && h.ends_with("- value"))
        .map(|(i, _)| i)
        .collect();
    if phone_columns.is_empty() {
        return None;
    }
    let column = |names: &[&str]| names.iter().find_map(|name| header.iter().position(|h| h == name));
    let whole = column(&["name"]);
    let parts = [
        column(&["first name", "given name"]),
        column(&["middle name", "additional name"]),
        column(&["last name", "family name"]),
    ];
    let fallbacks = [column(&["file as"]), column(&["nickname"]), column(&["organization name", "organization 1 - name"])];
    let mut out = Vec::new();
    for row in rows {
        let cell = |i: Option<usize>| i.and_then(|i| row.get(i)).map(|c| c.trim()).unwrap_or_default();
        let joined = parts.iter().map(|&i| cell(i)).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(" ");
        let name = [cell(whole), joined.as_str()]
            .into_iter()
            .chain(fallbacks.iter().map(|&i| cell(i)))
            .find(|n| !n.is_empty())
            .unwrap_or_default()
            .to_owned();
        let phones = phone_columns.iter().flat_map(|&i| cell(Some(i)).split(":::")).map(str::to_owned).collect();
        push_contact(&mut out, &name, phones);
    }
    Some(out)
}

/// Read one `people.connections.list` answer: its contacts and the token of the next page.
pub fn parse_people_page(page: &Value) -> (Vec<ImportedContact>, Option<String>) {
    let mut out = Vec::new();
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    let list = |v: &Value, key: &str| v.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    for person in list(page, "connections") {
        let names = list(&person, "names");
        let primary = names.iter().find(|n| n.pointer("/metadata/primary") == Some(&Value::Bool(true)));
        let name = primary.or_else(|| names.first()).map(|n| text(n, "displayName")).unwrap_or_default();
        let phones = list(&person, "phoneNumbers")
            .iter()
            .map(|p| Some(text(p, "canonicalForm")).filter(|c| !c.is_empty()).unwrap_or_else(|| text(p, "value")))
            .collect();
        push_contact(&mut out, &name, phones);
    }
    let next = Some(text(page, "nextPageToken")).filter(|t| !t.is_empty());
    (out, next)
}

/// Mobile prefixes of 11-digit Vietnamese numbers and what they became in 2018, both without the
/// leading 0. Old address books still hold them.
const OLD_MOBILE_PREFIXES: &[(&str, &str)] = &[
    ("120", "70"),
    ("121", "79"),
    ("122", "77"),
    ("126", "76"),
    ("128", "78"),
    ("123", "83"),
    ("124", "84"),
    ("125", "85"),
    ("127", "81"),
    ("129", "82"),
    ("162", "32"),
    ("163", "33"),
    ("164", "34"),
    ("165", "35"),
    ("166", "36"),
    ("167", "37"),
    ("168", "38"),
    ("169", "39"),
    ("186", "56"),
    ("188", "58"),
    ("199", "59"),
];

/// Canonical digits of a phone number with its country code and no `+` (`84912345678`), the form
/// the Zalo lookup takes. A number without a country code is Vietnamese. `None` for landlines,
/// short codes, service numbers and anything that cannot be a mobile number.
pub fn normalize_phone(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let end = raw.find([';', ',', 'x', 'X']).unwrap_or(raw.len());
    let raw = &raw[..end];
    if raw.chars().any(|c| c.is_alphabetic() || matches!(c, '*' | '#')) {
        return None;
    }
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    let international = raw.trim_start_matches(['(', ' ']).starts_with('+');
    let national = if international {
        match digits.strip_prefix("84") {
            Some(rest) => rest,
            None => return is_foreign(&digits).then_some(digits),
        }
    } else if let Some(rest) = digits.strip_prefix("00") {
        match rest.strip_prefix("84") {
            Some(rest) => rest,
            None => return is_foreign(rest).then(|| rest.to_owned()),
        }
    } else if let Some(rest) = digits.strip_prefix("84").filter(|rest| rest.len() >= 9) {
        rest
    } else {
        &digits
    };
    let national = national.strip_prefix('0').unwrap_or(national);
    let mobile = match national.len() {
        9 if national.starts_with(['3', '5', '7', '8', '9']) => national.to_owned(),
        10 => {
            let (old, new) = OLD_MOBILE_PREFIXES.iter().find(|(old, _)| national.starts_with(old))?;
            format!("{new}{}", &national[old.len()..])
        }
        _ => return None,
    };
    Some(format!("84{mobile}"))
}

fn is_foreign(digits: &str) -> bool {
    (8..=15).contains(&digits.len()) && !digits.starts_with('0')
}

/// Canonical phone → name of an import. The first non-empty name of a number wins.
pub fn phone_names(contacts: &[ImportedContact]) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for contact in contacts {
        for phone in contact.phones.iter().filter_map(|p| normalize_phone(p)) {
            let name = out.entry(phone).or_default();
            if name.is_empty() {
                name.clone_from(&contact.name);
            }
        }
    }
    out
}

/// A canonical number the way people write it here: `0912 345 678`, `+1 …` for foreign ones.
pub fn display_phone(phone: &str) -> String {
    match phone.strip_prefix("84").filter(|rest| rest.len() == 9 && rest.is_ascii()) {
        Some(rest) => format!("0{} {} {}", &rest[..3], &rest[3..6], &rest[6..]),
        None => format!("+{phone}"),
    }
}
