//! Previews of files sent by other people: no outside access, no gigabytes from a small file.

use std::io::{Cursor, Write};

use zalo_rust::doc_preview::{extract_text, render_visual_pages};

fn zip_of(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    out.write_all(bytes).unwrap();
    out.finish().unwrap()
}

fn svg(body: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="40" height="40">{body}</svg>"#)
}

fn red_png() -> Vec<u8> {
    let mut png = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(40, 40, image::Rgb([255, 0, 0])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    png.into_inner()
}

#[test]
fn an_svg_shows_embedded_images_but_opens_no_path() {
    use base64::Engine;
    let blank = render_visual_pages(svg("").as_bytes(), "svg", 1);
    assert_eq!(blank.len(), 1);

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("x.png");
    std::fs::write(&file, red_png()).unwrap();
    let image = |href: &str| svg(&format!(r#"<image width="40" height="40" xlink:href="{href}"/>"#));
    assert_eq!(render_visual_pages(image(file.to_str().unwrap()).as_bytes(), "svg", 1), blank, "the path was opened");

    let data = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(red_png()));
    assert_ne!(render_visual_pages(image(&data).as_bytes(), "svg", 1), blank, "embedded images still show");
}

#[test]
fn an_svgz_is_unpacked_up_to_a_limit() {
    assert_eq!(render_visual_pages(&gzip(svg("").as_bytes()), "svgz", 1).len(), 1);
    let bomb = svg(&" ".repeat(17 * 1024 * 1024));
    assert!(render_visual_pages(&gzip(bomb.as_bytes()), "svgz", 1).is_empty());
}

#[test]
fn a_huge_pdf_page_is_drawn_at_preview_size() {
    let page = |size: &str| {
        format!("%PDF-1.4\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 {size}] >> endobj\ntrailer << /Size 4 /Root 1 0 R >>\n%%EOF\n")
    };
    let pages = render_visual_pages(page("20000 10000").as_bytes(), "pdf", 1);
    let (w, h) = image::load_from_memory(&pages[0]).map(|i| (i.width(), i.height())).unwrap();
    assert!((890..=900).contains(&w) && (440..=450).contains(&h), "{w}x{h}");
}

fn xlsx(rows: &str) -> Vec<u8> {
    zip_of(&[
        ("[Content_Types].xml", r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#),
        ("_rels/.rels", r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#),
        ("xl/workbook.xml", r#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="S" sheetId="1" r:id="r1"/></sheets></workbook>"#),
        ("xl/_rels/workbook.xml.rels", r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#),
        ("xl/worksheets/sheet1.xml", &format!(r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#)),
    ])
}

#[test]
fn a_sheet_keeps_its_columns_and_far_apart_cells_cost_nothing() {
    let text = extract_text(
        &xlsx(r#"<row r="2"><c r="B2"><v>1</v></c><c r="D2"><v>3</v></c></row><row r="1000000"><c r="C1000000"><v>9</v></c><c r="CV1000000"><v>8</v></c></row>"#),
        "xlsx",
    )
    .unwrap();
    assert_eq!(text, "=== [Sheet: S] ===\n1\t\t3\n\t9");
}

fn ods(rows: &str) -> Vec<u8> {
    zip_of(&[
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        ("META-INF/manifest.xml", r#"<?xml version="1.0"?><manifest:manifest xmlns:manifest="m"/>"#),
        ("content.xml", &format!(r#"<?xml version="1.0"?><office:document-content xmlns:office="o" xmlns:table="t" xmlns:text="x"><office:body><office:spreadsheet><table:table table:name="S">{rows}</table:table></office:spreadsheet></office:body></office:document-content>"#)),
    ])
}

#[test]
fn an_ods_with_a_huge_grid_is_refused_and_empty_tails_are_fine() {
    let cell = r#"<table:table-cell office:value-type="float" office:value="5"><text:p>5</text:p></table:table-cell>"#;
    let tail = r#"<table:table-row table:number-rows-repeated="1048000"><table:table-cell table:number-columns-repeated="16384"/></table:table-row>"#;
    let row = |cells: &str| format!("<table:table-row>{cells}</table:table-row>");
    let normal = ods(&format!("{}{tail}", row(&format!(r#"{cell}<table:table-cell table:number-columns-repeated="16383"/>"#))));
    assert_eq!(extract_text(&normal, "ods").unwrap(), "=== [Sheet: S] ===\n5");

    let gap = r#"<table:table-row table:number-rows-repeated="90000"><table:table-cell/></table:table-row>"#;
    let far = row(&format!(r#"<table:table-cell table:number-columns-repeated="1000"/>{cell}"#));
    let error = extract_text(&ods(&format!("{}{gap}{far}", row(cell))), "ods").unwrap_err();
    assert!(error.contains("quá lớn"), "{error}");
}

#[cfg(unix)]
#[test]
fn a_converter_that_hangs_is_stopped() {
    let run = |script: &str| {
        zalo_rust::doc_preview::finishes_in_time(std::process::Command::new("sh").args(["-c", script]), std::time::Duration::from_millis(300))
    };
    assert!(run("exit 0"));
    assert!(!run("exit 1"));
    let start = std::time::Instant::now();
    assert!(!run("exec sleep 20"));
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn a_preview_is_fetched_from_servers_of_zalo_only() {
    let session = zalo_rust::session::Session::new(false, false, false).unwrap();
    for url in ["https://b-f1-zpc.zdn.vn/a/b.pdf", "https://files-1.dlfl.vn/x/report.docx"] {
        assert!(session.build_preview_request(url).is_ok(), "{url}");
    }
    for url in [
        "http://b-f1-zpc.zdn.vn/a/b.pdf",
        "https://example.com/a.pdf",
        "https://zdn.vn.example.com/a.pdf",
        "https://zdn.vn@example.com/a.pdf",
        "http://127.0.0.1:8765/a.pdf",
        "file:///etc/passwd",
        "",
    ] {
        assert!(session.build_preview_request(url).is_err(), "{url}");
    }
}
