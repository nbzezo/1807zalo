//! egui baseline for the GPUI spike: same text, input and buttons.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use eframe::egui;

#[derive(Default)]
struct Spike {
    text: String,
}

impl eframe::App for Spike {
    fn ui(&mut self, root: &mut egui::Ui, _: &mut eframe::Frame) {
        egui::CentralPanel::default().show(root, |ui| {
            ui.label("Dấu tiếng Việt: ắ ằ ẳ ẵ ặ ữ ự ỹ ỵ");
            ui.label("Gõ thử bằng Unikey/EVKey (Telex, VNI), cả nhiều dòng:");
            ui.add(egui::TextEdit::multiline(&mut self.text).desired_width(f32::INFINITY));
            ui.label(format!("Số ký tự đã nhận: {}", self.text.chars().count()));
            ui.horizontal(|ui| {
                let _ = ui.button("Thu xuống tray");
                let _ = ui.button("Mở cửa sổ phụ");
                let _ = ui.button("Mở popup");
            });
        });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1020.0, 700.0]),
        ..Default::default()
    };
    eframe::run_native("1807zalo egui", options, Box::new(|_| Ok(Box::<Spike>::default())))
}
