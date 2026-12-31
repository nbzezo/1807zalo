//! Bank accounts sent in a chat ("số tài khoản"): the banks, the requests, the card a message
//! carries and the code a banking app scans. Pure logic; where the shapes come from is in
//! `docs/re-notes/55_chat_tools.md`.

use serde_json::{json, Value};

use crate::group_events::{object_or_json, str_field};

/// Beginning of the text of a message with a bank account.
pub const BANK_TEXT_PREFIX: &str = "[Số tài khoản]";
/// `content.action` of a bank card message.
const CARD_ACTION: &str = "zinstant.bankcard";
/// Stands for an owner whose name was not given.
const NAMELESS: &str = "---";
/// Letters and digits of an account number. A few banks accept a chosen name.
const NUMBER_LENGTH: std::ops::RangeInclusive<usize> = 4..=24;
/// Zalo refuses shorter names of owners.
const LEAST_NAME: usize = 5;
/// The account is saved already.
const ERR_SAVED: i64 = -263;
/// Zalo found something wrong with the account.
const ERR_INVALID: i64 = 810;
/// Accounts asked for at once.
const PAGE: usize = 50;

/// A bank and its number in interbank transfers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bank {
    pub bin: &'static str,
    pub name: &'static str,
}

const fn bank(bin: &'static str, name: &'static str) -> Bank {
    Bank { bin, name }
}

/// Banks Zalo knows, the most used ones first.
pub const BANKS: [Bank; 63] = [
    bank("970436", "Vietcombank"),
    bank("970415", "VietinBank"),
    bank("970418", "BIDV"),
    bank("970405", "Agribank"),
    bank("970422", "MB Bank"),
    bank("970407", "Techcombank"),
    bank("970416", "ACB"),
    bank("970432", "VPBank"),
    bank("970423", "TPBank"),
    bank("970403", "Sacombank"),
    bank("970441", "VIB"),
    bank("970437", "HDBank"),
    bank("970443", "SHB"),
    bank("970440", "SeABank"),
    bank("970426", "MSB"),
    bank("970448", "OCB"),
    bank("970449", "LPBank"),
    bank("970431", "Eximbank"),
    bank("970425", "ABBANK"),
    bank("970409", "Bac A Bank"),
    bank("970438", "BaoViet Bank"),
    bank("970454", "BVBank"),
    bank("546034", "CAKE"),
    bank("422589", "CIMB Bank"),
    bank("533948", "Citibank"),
    bank("970446", "Co-opBank"),
    bank("796500", "DBS Bank"),
    bank("970406", "DongA Bank"),
    bank("970408", "GPBank"),
    bank("970442", "Hong Leong Bank"),
    bank("458761", "HSBC"),
    bank("970455", "IBK Hà Nội"),
    bank("970456", "IBK TP.HCM"),
    bank("970434", "Indovina Bank"),
    bank("668888", "KBank"),
    bank("970452", "KienlongBank"),
    bank("970462", "Kookmin Hà Nội"),
    bank("970463", "Kookmin TP.HCM"),
    bank("963369", "Liobank"),
    bank("971025", "MoMo"),
    bank("970428", "Nam A Bank"),
    bank("970419", "NCB"),
    bank("801011", "NongHyup Bank"),
    bank("970414", "OceanBank"),
    bank("970430", "PGBank"),
    bank("970439", "Public Bank"),
    bank("970412", "PVcomBank"),
    bank("970400", "SaigonBank"),
    bank("970429", "SCB"),
    bank("970424", "Shinhan Bank"),
    bank("970410", "Standard Chartered"),
    bank("963388", "Timo"),
    bank("963326", "TNEX"),
    bank("546035", "Ubank"),
    bank("970458", "UOB"),
    bank("970444", "VCBNeo"),
    bank("970427", "VietABank"),
    bank("970433", "VietBank"),
    bank("970421", "VRB"),
    bank("970457", "Woori Bank"),
    bank("963666", "BNP Paribas TP.HCM"),
    bank("963668", "BNP Paribas Hà Nội"),
    bank("168999", "Cathay United TP.HCM"),
];

/// Name of the bank `bin` stands for.
pub fn bank_name(bin: &str) -> Option<&'static str> {
    BANKS.iter().find(|bank| bank.bin == bin).map(|bank| bank.name)
}

/// The account a card shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BankCard {
    pub bin: String,
    pub number: String,
    /// Upper case without accents, as banks write it. Empty when it was not given.
    pub holder: String,
}

/// What is wrong with an account that was typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountFault {
    Bank,
    Number,
    Holder,
}

impl AccountFault {
    pub fn text(self) -> &'static str {
        match self {
            Self::Bank => "Hãy chọn ngân hàng.",
            Self::Number => "Số tài khoản chỉ có chữ số và chữ cái không dấu, từ 4 đến 24 ký tự.",
            Self::Holder => "Tên chủ tài khoản cần ít nhất 5 chữ.",
        }
    }
}

/// The name of an owner as banks write it: upper case, without accents, one space between words.
pub fn plain_holder(name: &str) -> String {
    let plain = crate::vn_search::fold_vn_search(&crate::text_norm::nfc(name)).to_uppercase();
    let kept: String = plain.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// An account number without the spaces and dots people type between the digits.
pub fn plain_number(number: &str) -> String {
    number.chars().filter(|c| !c.is_whitespace() && !matches!(c, '.' | '-')).collect()
}

impl BankCard {
    /// The account from what was typed.
    ///
    /// # Errors
    /// Returns the first field that is wrong.
    pub fn typed(bin: &str, number: &str, holder: &str) -> Result<Self, AccountFault> {
        if bank_name(bin).is_none() {
            return Err(AccountFault::Bank);
        }
        let (number, holder) = (plain_number(number), plain_holder(holder));
        if !NUMBER_LENGTH.contains(&number.len()) || !number.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(AccountFault::Number);
        }
        if holder.chars().filter(|c| c.is_ascii_alphabetic()).count() < LEAST_NAME {
            return Err(AccountFault::Holder);
        }
        Ok(Self { bin: bin.to_owned(), number, holder })
    }

    /// Name of the bank, or its number when it is not known.
    pub fn bank(&self) -> String {
        bank_name(&self.bin).map_or_else(|| format!("Ngân hàng {}", self.bin), str::to_owned)
    }

    /// The number in groups of four, for people to read.
    pub fn shown_number(&self) -> String {
        if !self.number.bytes().all(|b| b.is_ascii_digit()) {
            return self.number.clone();
        }
        let digits = self.number.as_bytes().chunks(4);
        digits.map(|part| String::from_utf8_lossy(part).into_owned()).collect::<Vec<_>>().join(" ")
    }

    /// Text of a message with this account.
    pub fn text(&self) -> String {
        let holder = if self.holder.is_empty() { String::new() } else { format!(" · {}", self.holder) };
        format!("{BANK_TEXT_PREFIX} {} {}{holder}", self.bank(), self.number)
    }

    /// Whether a code can be made of it.
    fn is_payable(&self) -> bool {
        self.bin.len() == 6
            && self.bin.bytes().all(|b| b.is_ascii_digit())
            && NUMBER_LENGTH.contains(&self.number.len())
            && self.number.bytes().all(|b| b.is_ascii_alphanumeric())
    }

    /// What the code for banking apps says: a VietQR transfer to this account, without an amount.
    pub fn transfer_code(&self) -> Option<String> {
        if !self.is_payable() {
            return None;
        }
        let account = format!("{}{}", part("00", &self.bin), part("01", &self.number));
        let service = format!("{}{}{}", part("00", "A000000727"), part("01", &account), part("02", "QRIBFTTA"));
        let code = [part("00", "01"), part("01", "11"), part("38", &service), part("53", "704"), part("58", "VN")];
        let code = format!("{}6304", code.concat());
        let check = checksum(code.as_bytes());
        Some(format!("{code}{check:04X}"))
    }
}

/// One field of the code: its number, its length and what it holds.
fn part(id: &str, value: &str) -> String {
    format!("{id}{:02}{value}", value.len())
}

/// CRC-16/CCITT-FALSE, which ends the code.
fn checksum(bytes: &[u8]) -> u16 {
    let step = |crc: u16, _| if crc & 0x8000 == 0 { crc << 1 } else { (crc << 1) ^ 0x1021 };
    bytes.iter().fold(0xFFFF_u16, |crc, byte| (0..8).fold(crc ^ (u16::from(*byte) << 8), step))
}

/// Parameters of `/api/transfer/card`, which sends `card` into a conversation.
pub fn send_body(card: &BankCard, to_id: &str, is_group: bool, client_id: u64) -> Value {
    json!({
        "binBank": card.bin.parse::<i64>().map_or_else(|_| json!(card.bin), Value::from),
        "numAccBank": card.number,
        "nameAccBank": if card.holder.is_empty() { NAMELESS } else { &card.holder },
        "cliMsgId": client_id.to_string(),
        "tsMsg": client_id,
        "destUid": to_id,
        "destType": i32::from(is_group),
    })
}

/// Parameters of `/api/transfer/list`: the accounts saved at Zalo.
pub fn list_body() -> Value {
    json!({ "page": 0, "limit": PAGE })
}

/// Parameters of `/api/transfer/create`, which saves an account at Zalo.
pub fn save_body(card: &BankCard, language: &str) -> Value {
    json!({
        "bin": card.bin.parse::<i64>().map_or_else(|_| json!(card.bin), Value::from),
        "bank_number": card.number,
        "holder_name": card.holder,
        "language": language,
    })
}

/// Why Zalo did not save an account, in words.
pub fn save_refusal(code: i64) -> Option<&'static str> {
    match code {
        ERR_SAVED => Some("Tài khoản này đã được lưu rồi."),
        ERR_INVALID => Some("Zalo không nhận tài khoản này. Hãy xem lại số và tên chủ tài khoản."),
        _ => None,
    }
}

/// The accounts in an answer to `/api/transfer/list`.
pub fn saved_accounts(answer: &Value) -> Vec<BankCard> {
    let data = answer.get("data").and_then(object_or_json);
    let list = data.as_deref().unwrap_or(answer).get("myBanks").and_then(Value::as_array);
    list.into_iter().flatten().filter_map(account).collect()
}

/// An account under any of the names Zalo gives its fields.
fn account(from: &Value) -> Option<BankCard> {
    let read = |keys: &[&str]| keys.iter().map(|key| str_field(from, key)).find(|text| !text.is_empty());
    let holder = read(&["holder_name", "nameAccBank", "holderName"]).filter(|name| name != NAMELESS);
    Some(BankCard {
        bin: read(&["bin", "binBank"])?,
        number: read(&["bank_number", "numAccBank", "bankNumber"])?,
        holder: holder.unwrap_or_default(),
    })
}

/// Whether the content of a message is a bank card.
pub fn is_bank_card(content: &Value) -> bool {
    content.get("action").and_then(Value::as_str) == Some(CARD_ACTION)
}

/// The account in the content of a message, when it says it without its template.
pub fn card_of(content: &Value) -> Option<BankCard> {
    let params = content.get("params").and_then(object_or_json)?;
    let item = params.get("item").and_then(object_or_json);
    item.as_deref().and_then(account).or_else(|| account(&params))
}

/// The account in the template Zalo draws the card from.
pub fn card_in_template(html: &str) -> Option<BankCard> {
    let read = |mark: &str| after_mark(html, mark).filter(|text| !text.is_empty());
    let bin = read("bank_bin").filter(|bin| bin.bytes().all(|b| b.is_ascii_digit()))?;
    let number = plain_number(&read("number_text")?);
    if !NUMBER_LENGTH.contains(&number.len()) || !number.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let holder = read("pc_element").or_else(|| read("holder")).unwrap_or_default();
    Some(BankCard { bin, number, holder: plain_holder(&holder) })
}

/// Text of the first element whose tag names `mark` as its id or class.
fn after_mark(html: &str, mark: &str) -> Option<String> {
    let mut from = 0;
    while let Some(found) = html[from..].find(mark) {
        let at = from + found;
        from = at + mark.len();
        let quoted = html[..at].ends_with(['"', '\'', ' ']) && html[from..].starts_with(['"', '\'', ' ']);
        let in_tag = html[..at].rfind('<') > html[..at].rfind('>');
        if !quoted || !in_tag {
            continue;
        }
        let rest = &html[from + html[from..].find('>')? + 1..];
        return Some(first_text(rest));
    }
    None
}

/// The first text in `html` that is not blank.
fn first_text(html: &str) -> String {
    let mut rest = html;
    loop {
        let end = rest.find('<').unwrap_or(rest.len());
        let text = rest[..end].trim();
        if !text.is_empty() {
            return text.replace("&nbsp;", " ").replace("&amp;", "&").trim().to_owned();
        }
        let Some(close) = rest[end..].find('>') else { return String::new() };
        rest = &rest[end + close + 1..];
    }
}
