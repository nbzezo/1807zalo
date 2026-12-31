//! Bank accounts in a chat: what is typed, the code for banking apps, the requests, and the card a
//! message carries.

use serde_json::json;
use zalo_rust::bank_card::{
    card_in_template, card_of, is_bank_card, plain_holder, save_body, save_refusal, saved_accounts, send_body,
    AccountFault, BankCard, BANKS,
};

fn card() -> BankCard {
    BankCard { bin: "970403".into(), number: "0011012345678".into(), holder: "NGUYEN VAN AN".into() }
}

#[test]
fn a_typed_account_is_written_the_way_banks_do() {
    let typed = BankCard::typed("970403", " 0011 0123-456.78 ", "  Nguyễn  Văn   Ân ").expect("account");
    assert_eq!(typed, card());
    assert_eq!(plain_holder("Đặng Thị Ngọc-Hà"), "DANG THI NGOC HA");
    assert_eq!(BankCard::typed("", "123456", "NGUYEN VAN AN"), Err(AccountFault::Bank));
    assert_eq!(BankCard::typed("970403", "123", "NGUYEN VAN AN"), Err(AccountFault::Number));
    assert_eq!(BankCard::typed("970403", "số của tôi", "NGUYEN VAN AN"), Err(AccountFault::Number));
    assert_eq!(BankCard::typed("970403", "123456", "An"), Err(AccountFault::Holder));
}

#[test]
fn banks_have_a_number_and_a_name_of_their_own() {
    let mut bins: Vec<_> = BANKS.iter().map(|bank| bank.bin).collect();
    let mut names: Vec<_> = BANKS.iter().map(|bank| bank.name).collect();
    assert!(bins.iter().all(|bin| bin.len() == 6 && bin.bytes().all(|b| b.is_ascii_digit())));
    bins.sort_unstable();
    bins.dedup();
    names.sort_unstable();
    names.dedup();
    assert_eq!((bins.len(), names.len()), (BANKS.len(), BANKS.len()));
}

/// The bytes are those of the example in the VietQR standard, for an account without an amount;
/// the checksum was worked out by another program that gets `2E2E` for that example.
#[test]
fn the_code_is_a_vietqr_transfer_to_the_account() {
    assert_eq!(
        card().transfer_code().as_deref(),
        Some("00020101021138570010A00000072701270006970403011300110123456780208QRIBFTTA53037045802VN63049E6F")
    );
    let unknown = BankCard { bin: "Ngân hàng".into(), ..card() };
    assert_eq!(unknown.transfer_code(), None, "money must not go to a bank that is not known");
    assert_eq!(BankCard { number: "00 11".into(), ..card() }.transfer_code(), None);
}

#[test]
fn an_account_is_read_easily() {
    assert_eq!(card().shown_number(), "0011 0123 4567 8");
    assert_eq!(card().text(), "[Số tài khoản] Sacombank 0011012345678 · NGUYEN VAN AN");
    let other = BankCard { bin: "999999".into(), number: "QUANNGON".into(), holder: String::new() };
    assert_eq!(other.shown_number(), "QUANNGON");
    assert_eq!(other.text(), "[Số tài khoản] Ngân hàng 999999 QUANNGON");
}

#[test]
fn requests_say_what_zalo_web_says() {
    let sent = send_body(&card(), "42", true, 1_700_000_000_123);
    let expected = json!({
        "binBank": 970_403,
        "numAccBank": "0011012345678",
        "nameAccBank": "NGUYEN VAN AN",
        "cliMsgId": "1700000000123",
        "tsMsg": 1_700_000_000_123_u64,
        "destUid": "42",
        "destType": 1,
    });
    assert_eq!(sent, expected);
    let nameless = BankCard { holder: String::new(), ..card() };
    assert_eq!(send_body(&nameless, "42", false, 1)["nameAccBank"], "---");
    assert_eq!(send_body(&nameless, "42", false, 1)["destType"], 0);
    let saved = json!({
        "bin": 970_403, "bank_number": "0011012345678", "holder_name": "NGUYEN VAN AN", "language": "vi",
    });
    assert_eq!(save_body(&card(), "vi"), saved);
    assert!(save_refusal(-263).is_some_and(|text| text.contains("đã được lưu")));
    assert_eq!(save_refusal(1), None);
}

#[test]
fn saved_accounts_are_read_from_either_shape() {
    let bank = json!({ "bin": 970_403, "bank_number": "0011012345678", "holder_name": "NGUYEN VAN AN" });
    let broken = json!({ "bin": 970_403 });
    assert_eq!(saved_accounts(&json!({ "data": { "myBanks": [bank, broken] } })), [card()]);
    assert_eq!(saved_accounts(&json!({ "myBanks": [bank] })), [card()]);
    assert!(saved_accounts(&json!({ "data": {} })).is_empty());
}

#[test]
fn a_card_in_a_message_is_read_from_its_params_or_its_template() {
    let item = json!({ "binBank": 970_403, "numAccBank": "0011012345678", "nameAccBank": "---" });
    let content = json!({ "action": "zinstant.bankcard", "params": json!({ "item": item }).to_string() });
    assert!(is_bank_card(&content));
    assert_eq!(card_of(&content), Some(BankCard { holder: String::new(), ..card() }));
    assert!(!is_bank_card(&json!({ "action": "recommened.user" })));

    let html = r#"<div class="bank_bin">970403</div><style>.number_text { color: red }</style>
        <div id="number_text"><span> 0011 0123 4567 8 </span></div><p class="holder">Nguyễn Văn Ân</p>"#;
    assert_eq!(card_in_template(html), Some(card()));
    assert_eq!(card_in_template(r#"<div class="bank_bin">970403</div>"#), None);
    assert_eq!(card_in_template(r#"<i class="bank_bin">970403</i><i class="number_text"><script></i>"#), None);
}
