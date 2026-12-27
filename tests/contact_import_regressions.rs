//! Reading address books: vCard, Google CSV, People API pages, phone numbers.

use serde_json::json;
use zalo_rust::contact_import::{
    decode_text, display_phone, normalize_phone, parse_file, parse_google_csv, parse_people_page, parse_vcard,
    phone_names, ImportedContact,
};

fn contact(name: &str, phones: &[&str]) -> ImportedContact {
    ImportedContact { name: name.into(), phones: phones.iter().map(|p| (*p).into()).collect() }
}

#[test]
fn vcard_reads_names_groups_folds_and_skips_cards_without_a_phone() {
    let text = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Nguyễn Văn \r\n An\r\nitem1.TEL;TYPE=CELL:0912 345 678\r\nTEL;VALUE=uri:tel:+84-987-654-321\r\nEND:VCARD\r\n\
        BEGIN:VCARD\r\nVERSION:3.0\r\nN:Trần;Bình;Văn;;\r\nTEL:0901234567\r\nEND:VCARD\r\n\
        BEGIN:VCARD\r\nVERSION:3.0\r\nORG:Công ty A\\, B;Kho\r\nTEL:0901234568\r\nEND:VCARD\r\n\
        BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Không số\r\nEND:VCARD\r\n";
    assert_eq!(
        parse_vcard(text),
        vec![
            contact("Nguyễn Văn An", &["0912 345 678", "+84-987-654-321"]),
            contact("Bình Văn Trần", &["0901234567"]),
            contact("Công ty A, B Kho", &["0901234568"]),
        ]
    );
}

#[test]
fn vcard_2_1_quoted_printable_with_soft_breaks() {
    let text = "BEGIN:VCARD\nVERSION:2.1\nFN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:L=C3=AA =\nHoa\nTEL;CELL:0912345678\nEND:VCARD\n";
    assert_eq!(parse_vcard(text), vec![contact("Lê Hoa", &["0912345678"])]);
}

#[test]
fn vcard_with_odd_bytes_does_not_panic() {
    for text in ["BEGIN:VCARD\nTEL:ab\u{1ec7}c\nEND:VCARD", "BEGIN:VCARD\nTEL;ENCODING=QUOTED-PRINTABLE:=\u{1ec7}=4\nEND:VCARD", " x\n=\nTEL:"] {
        let _ = parse_vcard(text);
    }
}

#[test]
fn google_csv_new_and_old_layouts() {
    let new = "First Name,Middle Name,Last Name,Organization Name,Phone 1 - Label,Phone 1 - Value,Phone 2 - Label,Phone 2 - Value\n\
        An,,\"Nguyễn, \"\"Ú\"\"\",,Mobile,0912345678 ::: 0987654321,Home,0243 123 456\n\
        ,,,Tiệm hoa,Mobile,0901234567,,\n\
        Trống,,,,,,,\n";
    assert_eq!(
        parse_google_csv(new).unwrap(),
        vec![
            contact("An Nguyễn, \"Ú\"", &["0912345678", "0987654321", "0243 123 456"]),
            contact("Tiệm hoa", &["0901234567"]),
        ]
    );
    let old = "Name,Given Name,Notes,Phone 1 - Type,Phone 1 - Value\nLê Hoa,Hoa,\"hai\ndòng\",Mobile,+84912345678\n";
    assert_eq!(parse_google_csv(old).unwrap(), vec![contact("Lê Hoa", &["+84912345678"])]);
    assert!(parse_google_csv("a,b\n1,2\n").is_none());
}

#[test]
fn a_file_is_recognised_by_content_and_encoding() {
    let csv = "Name,Phone 1 - Value\nLê Hoa,0912345678\n";
    let utf16: Vec<u8> = [0xff, 0xfe].into_iter().chain(csv.encode_utf16().flat_map(u16::to_le_bytes)).collect();
    assert_eq!(parse_file(&utf16).unwrap(), vec![contact("Lê Hoa", &["0912345678"])]);
    assert_eq!(decode_text(b"\xef\xbb\xbfabc"), "abc");
    assert!(parse_file(b"hello").unwrap_err().contains(".vcf"));
    assert!(parse_file(b"BEGIN:VCARD\nFN:A\nEND:VCARD\n").unwrap_err().contains("không có liên hệ"));
}

#[test]
fn people_pages_prefer_the_primary_name_and_carry_the_next_token() {
    let page = json!({
        "connections": [
            {"names": [{"displayName": "Cũ"}, {"displayName": "Lê Hoa", "metadata": {"primary": true}}],
             "phoneNumbers": [{"value": "0912 345 678", "canonicalForm": "+84912345678"}, {"value": "113"}]},
            {"names": [{"displayName": "Không số"}]},
            {"phoneNumbers": [{"value": "0901234567"}]}
        ],
        "nextPageToken": "t2"
    });
    let (contacts, next) = parse_people_page(&page);
    assert_eq!(contacts, vec![contact("Lê Hoa", &["+84912345678", "113"]), contact("", &["0901234567"])]);
    assert_eq!(next.as_deref(), Some("t2"));
    assert_eq!(parse_people_page(&json!({})), (vec![], None));
}

#[test]
fn phone_numbers_have_one_canonical_form() {
    for raw in ["0912345678", "+84 912 345 678", "0084912345678", "84912345678", "+84 (0)912.345.678", "912345678", "0912345678 x12"] {
        assert_eq!(normalize_phone(raw).as_deref(), Some("84912345678"), "{raw}");
    }
    assert_eq!(normalize_phone("01234567890").as_deref(), Some("84834567890"), "0123 became 083");
    assert_eq!(normalize_phone("+84 168 234 5678").as_deref(), Some("84382345678"), "0168 became 038");
    assert_eq!(normalize_phone("+1 415 555 2671").as_deref(), Some("14155552671"));
    for raw in ["", "113", "*101#", "1900 1234", "024 3825 1234", "+84 28 3825 1234", "không có", "0912"] {
        assert_eq!(normalize_phone(raw), None, "{raw}");
    }
    assert_eq!(display_phone("84912345678"), "0912 345 678");
    assert_eq!(display_phone("14155552671"), "+14155552671");
}

#[test]
fn the_same_number_twice_is_kept_once_with_a_name() {
    let names = phone_names(&[contact("", &["0912345678"]), contact("Lê Hoa", &["+84912345678", "113"]), contact("Khác", &["0912345678"])]);
    assert_eq!(names.into_iter().collect::<Vec<_>>(), vec![("84912345678".to_owned(), "Lê Hoa".to_owned())]);
}
