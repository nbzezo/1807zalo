//! State of the print window, its words and the page it shows, which both frontends share.

use std::cell::RefCell;
use std::sync::Arc;

use zalo_rust::app_core::events::GuiEvent;
use zalo_rust::app_core::model::downloads::Told;
use zalo_rust::app_core::model::print_work::{came, PrintAsk, PrintWork};
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::image_print::{
    PaperSize, PrintGridLayout, PrintMarginPreset, PrintOptions, PrintOrientation, PrinterInfo,
};
use zalo_rust::ui_core::print_window as words;

fn ask(title: &str) -> PrintAsk {
    PrintAsk { url: "https://photo.zdn.vn/1.jpg".into(), fallback_url: None, title: title.into() }
}

fn printer(name: &str, is_default: bool, is_offline: bool) -> PrinterInfo {
    PrinterInfo { name: name.into(), is_default, is_offline }
}

fn opened(options: &PrintOptions) -> PrintWork {
    PrintWork::open(ask("Biển"), options, |_| true)
}

fn photo_came(work: &mut PrintWork, printers: Vec<PrinterInfo>, image_dims: (u32, u32)) {
    let (request_id, image_bytes) = (work.request_id(), Arc::new(vec![1, 2, 3]));
    let preview = image::RgbaImage::new(4, 3);
    let event = GuiEvent::PrintImageReady { request_id, printers, image_bytes, image_dims, preview };
    assert!(came(Some(work), event).told.is_none());
}

#[test]
fn a_photo_is_loaded_and_printed_with_the_options_used_last() {
    let used = PrintOptions {
        printer_name: "hp".into(),
        copies: 0,
        scale_percent: 900,
        rotation_quarter_turns: 1,
        flip_vertical: true,
        paper_size: PaperSize::A5,
        ..PrintOptions::default()
    };
    let sent = RefCell::new(None);
    let send = |command| sent.replace(Some(command)).is_none();
    let mut work = PrintWork::open(ask("  "), &used, send);
    let Some(WorkerCmd::LoadPrintPreview { request_id, url, fallback_url: None, .. }) = sent.take() else {
        panic!("the photo is asked for")
    };
    assert_eq!((request_id, url.as_str(), work.title()), (work.request_id(), "https://photo.zdn.vn/1.jpg", "Hình ảnh"));
    assert_eq!((work.options.copies, work.options.scale_percent), (1, 200));
    assert_eq!((work.options.rotation_quarter_turns, work.options.flip_vertical), (0, false), "of another photo");
    assert!(work.loading && !work.can_edit() && !work.can_print() && !work.can_export());

    photo_came(&mut work, vec![printer("Canon", true, false), printer("HP", false, true)], (1600, 900));
    assert_eq!(work.options.printer_name, "HP", "the one used last, as the system spells it");
    assert!(work.can_print() && work.can_export());
    work.print(send);
    let Some(WorkerCmd::ExecuteImagePrint { request_id, image_bytes, doc_name, options }) = sent.take() else {
        panic!("the page is sent")
    };
    assert_eq!((request_id, doc_name.as_str()), (work.request_id(), "Hình ảnh"));
    assert_eq!((*image_bytes).as_slice(), [1, 2, 3]);
    assert_eq!(options, work.options);
    assert!(work.printing && !work.can_print() && !work.can_export() && !work.can_edit());
    work.print(send);
    work.export(String::new(), send);
    assert!(sent.take().is_none(), "one at a time");

    let end = came(Some(&mut work), GuiEvent::ImagePrintFinished { request_id, result: Ok("HP".into()) });
    assert!(end.closes);
    assert_eq!(end.told, Some(Told::Info("Đã gửi lệnh in tới HP".into())));
}

#[test]
fn the_user_hears_how_it_ended_also_when_the_window_is_gone() {
    let mut other = opened(&PrintOptions::default());
    let request_id = other.request_id() + 1000;
    let end = came(Some(&mut other), GuiEvent::ImagePrintFinished { request_id, result: Ok("HP".into()) });
    assert!(!end.closes && other.loading, "another photo is shown");
    assert_eq!(end.told, Some(Told::Info("Đã gửi lệnh in tới HP".into())));
    let end = came(None, GuiEvent::PrintPageExported { request_id, result: Ok(("a.png".into(), "/tmp/a.png".into())) });
    let text = "Đã lưu trang in \"a.png\" tại /tmp/a.png".to_owned();
    assert_eq!(end.told, Some(Told::Saved { text, path: "/tmp/a.png".into() }));
}

#[test]
fn what_fails_is_said_in_the_window_and_can_be_tried_again() {
    let mut work = PrintWork::open(ask("Biển"), &PrintOptions::default(), |_| false);
    assert!(!work.loading);
    assert_eq!(work.error.as_deref(), Some("Không thể khởi động tác vụ nạp ảnh để in"));

    work.load(|_| true);
    let before = work.request_id();
    let error = "Máy chủ trả về mã HTTP 404".to_owned();
    let printers = vec![printer("Canon", false, false), printer("HP", true, false)];
    came(Some(&mut work), GuiEvent::PrintImageFailed { request_id: before, printers, error: error.clone() });
    assert_eq!(work.error, Some(error));
    assert_eq!(words::chosen_printer_label(&work), "HP (Mặc định)", "a printer is chosen without a photo too");
    assert!(work.can_edit() && !work.can_print() && !work.can_export());

    work.options.rotate_cw();
    work.show_advanced = true;
    work.load(|_| true);
    assert!(work.loading && work.error.is_none() && work.printers.is_empty());
    assert_eq!((work.options.rotation_quarter_turns, work.show_advanced), (1, true), "the same photo stays turned");
    came(Some(&mut work), GuiEvent::PrintImageFailed { request_id: before, printers: Vec::new(), error: "cũ".into() });
    assert!(work.loading, "an answer to the first try comes too late");

    photo_came(&mut work, vec![printer("HP", true, false)], (800, 600));
    work.print(|_| false);
    assert_eq!((work.printing, work.error.as_deref()), (false, Some("Không thể gửi lệnh tới luồng in ảnh")));
    work.export(String::new(), |_| false);
    assert_eq!((work.exporting, work.error.as_deref()), (false, Some("Không thể gửi lệnh xuất trang in PNG")));
    work.export("/tmp/anh".into(), |command| {
        matches!(command, WorkerCmd::ExportPrintPagePng { download_dir, .. } if download_dir == "/tmp/anh")
    });
    assert!(work.exporting && work.error.is_none());
    let (request_id, result) = (work.request_id(), Err("hết chỗ".to_owned()));
    let end = came(Some(&mut work), GuiEvent::PrintPageExported { request_id, result });
    assert_eq!(end.told, Some(Told::Failed("Lỗi lưu trang in: hết chỗ".into())));
    assert_eq!((work.exporting, work.error.as_deref()), (false, Some("hết chỗ")));
}

#[test]
fn the_words_follow_the_options() {
    let mut work = opened(&PrintOptions::default());
    assert_eq!(words::chosen_printer_label(&work), "Đang dò máy in…");
    assert_eq!(words::summary(&work), "Đang tải ảnh gốc…");
    assert_eq!((words::resolution(&work), words::orientation_hint(&work)), (None, None));
    photo_came(&mut work, Vec::new(), (1600, 900));
    assert_eq!(words::chosen_printer_label(&work), "Không tìm thấy máy in");
    assert_eq!(words::orientation_hint(&work).as_deref(), Some("→ Ngang"));
    assert_eq!(words::paper_hint(&work), "297 × 210 mm");
    assert_eq!(words::summary(&work), "A4 (297 × 210 mm) · Ngang · 1 ảnh · 1 bản");
    assert_eq!(words::resolution(&work), Some(("1600 × 900 px · ~147 DPI".into(), false)));

    work.options.rotate_cw();
    work.options.grid_layout = PrintGridLayout::Two;
    (work.options.copies, work.options.printer_name) = (3, "HP".into());
    assert_eq!(words::grid_hint(&work).as_deref(), Some("1 × 2"));
    assert_eq!(words::summary(&work), "A4 (210 × 297 mm) · Dọc · 2 ảnh · 3 bản · HP");
    work.options.orientation = PrintOrientation::Landscape;
    assert_eq!((words::grid_hint(&work).as_deref(), words::orientation_hint(&work)), (Some("2 × 1"), None));

    work.photo = None;
    photo_came(&mut work, Vec::new(), (300, 200));
    assert!(words::resolution(&work).is_some_and(|(_, coarse)| coarse));
    let labels = [(true, true), (true, false), (false, true), (false, false)]
        .map(|(usual, offline)| words::printer_label(&printer("X", usual, offline)));
    assert_eq!(labels, ["X (Mặc định · Ngoại tuyến)", "X (Mặc định)", "X (Ngoại tuyến)", "X"]);
    for percent in (25..=200).step_by(5) {
        assert_eq!(words::scale_at(words::scale_part(percent)), percent);
    }
    assert_eq!(words::scale_at(0.4296), 100, "to the next step");
}

#[test]
fn the_page_lies_in_the_middle_of_the_stage_with_its_photos_inside_the_margins() {
    let mut work = opened(&PrintOptions::default());
    photo_came(&mut work, Vec::new(), (1000, 1000));
    work.options.orientation = PrintOrientation::Portrait;
    work.show_margin_guide = true;
    let stage = (600.0, 618.0);
    let near = |a: f32, b: f32| (a - b).abs() < 0.6;

    let page = words::page(&work, &work.options, stage);
    assert!(near(page.paper.height, 594.0) && near(page.paper.width, 420.0), "{:?}", page.paper);
    assert!(near(page.paper.x, 90.0) && near(page.paper.y, 12.0), "{:?}", page.paper);
    let guide = page.guide.expect("the margins are shown");
    assert!(near(guide.x, 110.0) && near(guide.width, 380.0), "10 mm on each side: {guide:?}");
    let [tile] = page.tiles[..] else { panic!("one photo") };
    assert!(near(tile.x, guide.x) && near(tile.width, 380.0) && near(tile.height, 380.0), "{tile:?}");
    assert!(near(tile.y + tile.height * 0.5, stage.1 * 0.5));

    work.options.grid_layout = PrintGridLayout::Nine;
    work.options.margin_preset = PrintMarginPreset::None;
    work.options.scale_percent = 200;
    let page = words::page(&work, &work.options, stage);
    assert_eq!((page.tiles.len(), page.guide), (9, None));
    assert!(page.part.width < 0.51 && near(page.part.x, 0.25), "the middle of the photo: {:?}", page.part);
    let tiny = words::page(&work, &work.options, (0.0, 0.0));
    assert!(tiny.paper.width >= 24.0 && tiny.paper.height >= 24.0);
}
