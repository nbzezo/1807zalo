//! What is kept of the previews of documents, and how a document is laid out.

use zalo_rust::app_core::model::document_previews::{CardPreview, DocumentPreviews};
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::ui_core::document_viewer::{
    archive, column_label, first_page_label, first_page_size, page_size, snippet, window_size, ArchiveRow, Body,
    Document, DocumentView, LineKind, Search, ZOOM_STEP,
};

type Previews = DocumentPreviews<u32>;

fn ask(previews: &mut Previews, id: &str) -> Option<String> {
    previews.ask(id.into(), "https://files.zdn.vn/1".into(), "Báo cáo.docx".into(), |_| true)
}

fn page(bytes: usize) -> Box<[u8]> {
    vec![7; bytes].into()
}

fn thumb() -> Option<image::RgbaImage> {
    Some(image::RgbaImage::new(30, 40))
}

fn document(file_name: &str, text: &str) -> Document {
    Document::new("1".into(), file_name.into(), text.into(), Vec::new().into())
}

fn search(query: &str) -> Search {
    DocumentView { query: query.into(), ..DocumentView::new(false) }.search()
}

#[test]
fn a_preview_is_asked_for_once_and_shown_when_it_comes() {
    let mut previews = Previews::default();
    let mut asked = None;
    let told = previews.ask("1".into(), "https://files.zdn.vn/1".into(), "Báo cáo.docx".into(), |command| {
        asked = Some(command);
        true
    });
    assert_eq!(told.as_deref(), Some("⏳ Đang trích nội dung \"Báo cáo.docx\"…"));
    assert!(matches!(asked, Some(WorkerCmd::FetchDocPreview { msg_id, .. }) if msg_id == "1"));
    assert_eq!(previews.card("1"), CardPreview::Loading);
    assert_eq!(ask(&mut previews, "1"), None, "it is on its way");
    assert_eq!(previews.ask("2".into(), String::new(), "a.pdf".into(), |_| true), None);
    assert_eq!(previews.card("2"), CardPreview::None, "there is no file to load");

    previews.came("1".into(), "Dòng một\nDòng hai", vec![page(8), page(8)], thumb(), |_| 5);
    assert_eq!(previews.card("1"), CardPreview::Page(&5, 2));
    let opened = previews.open("1".into(), "Báo cáo.docx".into()).unwrap();
    assert_eq!((opened.pages.len(), opened.text.as_str(), &opened.body), (2, "Dòng một\nDòng hai", &Body::Text));
}

#[test]
fn a_failure_is_told_and_can_be_tried_again() {
    let mut previews = Previews::default();
    ask(&mut previews, "1");
    previews.refused("1".into(), "File quá lớn".into());
    assert_eq!(previews.card("1"), CardPreview::Failed("File quá lớn"));
    assert!(previews.card("1").can_load());
    assert!(ask(&mut previews, "1").is_some());
    assert_eq!(previews.card("1"), CardPreview::Loading);
    previews.came("1".into(), " \n", Vec::new(), None, |_| 5);
    assert_eq!(previews.card("1"), CardPreview::Failed("Tài liệu không có nội dung để xem trước."));

    let sent = previews.ask("2".into(), "https://files.zdn.vn/2".into(), "a.pdf".into(), |_| false);
    assert_eq!(sent, None);
    assert_eq!(previews.card("2"), CardPreview::Failed("Kết nối nền không khả dụng"), "it does not load forever");
}

#[test]
fn an_answer_for_the_account_before_is_dropped() {
    let mut previews = Previews::default();
    for id in ["1", "2", "3"] {
        ask(&mut previews, id);
    }
    previews.came("1".into(), "Chữ", vec![page(8)], thumb(), |_| 5);
    assert_eq!(previews.clear(), [5], "the picture goes back to the frontend");
    assert!(previews.came("2".into(), "Chữ", vec![page(8)], thumb(), |_| 6).is_empty());
    previews.refused("3".into(), "Lỗi mạng".into());
    for id in ["1", "2", "3"] {
        assert_eq!(previews.card(id), CardPreview::None);
        assert_eq!(previews.open(id.into(), "a.pdf".into()), None);
    }
}

#[test]
fn old_pictures_and_pages_go_and_the_text_stays() {
    let mut previews = Previews::default();
    let mut dropped = Vec::new();
    for number in 0..7 {
        let id = number.to_string();
        ask(&mut previews, &id);
        dropped.extend(previews.came(id, "Chữ", vec![page(8)], thumb(), |_| number));
    }
    assert_eq!(dropped, [0]);
    assert_eq!(previews.card("0"), CardPreview::Text("Chữ"));
    assert_eq!(previews.card("6"), CardPreview::Page(&6, 1));
    ask(&mut previews, "6");
    assert_eq!(previews.came("6".into(), "Chữ", vec![page(8)], thumb(), |_| 60), [6], "the new one takes its place");
    assert!(previews.open("0".into(), "a.pdf".into()).unwrap().pages.is_empty());
}

#[test]
fn a_document_without_text_can_be_loaded_again_when_its_pages_are_gone() {
    let mut previews = Previews::default();
    for id in ["1", "2", "3", "4", "5"] {
        ask(&mut previews, id);
        previews.came(id.into(), "", vec![page(8)], thumb(), |_| 5);
    }
    assert_eq!(previews.card("1"), CardPreview::None, "a button to open it would do nothing");
    assert_eq!(previews.card("5"), CardPreview::Page(&5, 1));
}

#[test]
fn a_document_opens_as_it_was_left() {
    let mut previews = Previews::default();
    let file = document("a.txt", "Chữ");
    assert!(previews.view(&file).shows_text);
    let left = DocumentView { query: "chữ".into(), zoom: 1.3, ..DocumentView::new(true) };
    previews.keep_view("1", left.clone());
    assert_eq!(previews.view(&file), left);
    previews.clear();
    assert_eq!(previews.view(&file), DocumentView::new(false));
}

#[test]
fn the_zoom_stays_between_half_and_double() {
    let mut view = DocumentView::new(true);
    view.zoom_by(ZOOM_STEP);
    assert_eq!(view.zoom_label(), "115%");
    (0..20).for_each(|_| view.zoom_by(ZOOM_STEP));
    assert_eq!(view.zoom_label(), "200%");
    (0..20).for_each(|_| view.zoom_by(-ZOOM_STEP));
    assert_eq!(view.zoom_label(), "50%");
}

#[test]
fn windows_and_pages_have_limits() {
    assert_eq!(window_size((1000.0, 800.0)), (780.0, 656.0));
    assert_eq!(window_size((300.0, 300.0)), (480.0, 380.0));
    assert_eq!(window_size((4000.0, 3000.0)), (920.0, 780.0));
    assert_eq!(page_size(824.0, 1.0, [900, 1800]), (800.0, 1600.0));
    assert_eq!(page_size(100.0, 0.5, [900, 90]), (200.0, 120.0));
    assert_eq!(first_page_size(400.0, [100, 50]), (320.0, 160.0));
    assert_eq!(first_page_size(400.0, [100, 1000]), (120.0, 260.0));
    assert_eq!((first_page_label(1), first_page_label(8)), ("Trang 1".into(), "Trang 1 / 8".into()));
}

#[test]
fn columns_are_lettered_as_in_a_spreadsheet() {
    let labels: Vec<_> = [0, 25, 26, 51, 52, 701, 702].into_iter().map(column_label).collect();
    assert_eq!(labels, ["A", "Z", "AA", "AZ", "BA", "ZZ", "AAA"]);
}

#[test]
fn the_beginning_of_a_document_marks_its_parts() {
    assert_eq!(snippet("\n--- Slide 1 ---\nA\n=== Tờ ===\n2\n3\n4\n5"), "• Slide 1\nA\n• Tờ\n2\n3\n4");
}

#[test]
fn a_search_does_not_mind_capital_letters() {
    let file = document("a.csv", "Tên,Số\nĐỗ Ánh,1\nBình,22\n");
    assert_eq!(file.measures(0), "1 sheet · 3 dòng · 24 ký tự");
    let (rows, columns) = search(" đỗ ánh ").rows(&file.sheets()[0]);
    assert_eq!((rows.len(), rows[0].0, columns), (1, 2, 2));
    assert_eq!(search("").rows(&file.sheets()[0]).0.len(), 3);
    assert_eq!(search("SỐ").lines("một\nhai số").collect::<Vec<_>>(), [(2, "hai số")]);
}

#[test]
fn the_files_of_an_archive_are_listed() {
    let text = "=== [Archive: a.zip] ===\nDIR\t-\t-\tẢnh/\nFILE\t2 KB\t1 KB\tẢnh/biển.jpg\n… và 3 mục nữa";
    let file = document("a.zip", text);
    assert_eq!(file.body, Body::Archive);
    let all = search("");
    let (heading, rows) = archive(&file.text, &all);
    assert_eq!((heading, rows.len()), ("Archive: a.zip", 3));
    let entry = ArchiveRow::Entry { is_folder: false, size: "2 KB", packed: "1 KB", path: "Ảnh/biển.jpg" };
    assert_eq!(rows[1..], [entry, ArchiveRow::Note("… và 3 mục nữa")]);
    assert_eq!(archive(&file.text, &search("BIỂN")).1, [entry]);
    assert_eq!(document("a.zip", "không đọc được").body, Body::Text);
}

#[test]
fn lines_of_code_are_told_apart() {
    assert_eq!(document("a.PATCH", "+a").body, Body::Code { is_patch: true });
    assert_eq!(document("a.rs", "+a").body, Body::Code { is_patch: false });
    let kinds = ["  // a", "+a", "-a", "  \"a\": 1", "a"].map(|line| LineKind::of(line, true));
    let all = [LineKind::Comment, LineKind::Added, LineKind::Removed, LineKind::Named, LineKind::Plain];
    assert_eq!(kinds, all);
    assert_eq!(LineKind::of("+a", false), LineKind::Plain);
}
