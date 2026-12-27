//! Words and measures of the window that prints a photo, and the page it shows.

use crate::app_core::model::print_work::PrintWork;
use crate::image_print::{
    compute_page_tiles, effective_print_dpi, page_size_mm, transformed_dimensions, PrintAlignment, PrintColorMode,
    PrintFitMode, PrintGridLayout, PrintLayoutRect, PrintMarginPreset, PrintOptions, PrintOrientation, PrintQuality,
    PrinterInfo, MULTI_UP_GUTTER_MM,
};

/// Size of the window in points when it opens, and the least one.
pub const SIZE: (f32, f32) = (960.0, 640.0);
pub const LEAST_SIZE: (f32, f32) = (740.0, 520.0);

pub const PRINTING: &str = "Đang gửi lệnh tới máy in…";
pub const EXPORTING: &str = "Đang xuất trang in PNG…";
pub const LOADING: &str = "Đang tải ảnh gốc…";
pub const SAVE_HINT: &str = "Lưu trang in đã bố cục thành ảnh PNG";
pub const REFRESH_HINT: &str = "Tải lại danh sách máy in & ảnh";
pub const PRINTER_OFFLINE: &str = "Máy in đang ở chế độ ngoại tuyến — lệnh in sẽ chờ khi có kết nối.";
pub const NO_PRINTER: &str =
    "Chưa phát hiện máy in nào. Hãy bật máy in hoặc Microsoft Print to PDF rồi bấm làm mới.";
pub const FEW_PIXELS: &str =
    "Độ phân giải thực tế khi in hơi thấp (< 120 DPI), cân nhắc thu nhỏ hoặc chọn giấy nhỏ hơn.";
/// Below this many dots per inch the print looks coarse.
const COARSE_DPI: u32 = 120;

pub const TURN_LEFT: &str = "Xoay trái 90° ([)";
pub const TURN_RIGHT: &str = "Xoay phải 90° (])";
pub const FLIP_ACROSS: &str = "Lật ngang";
pub const FLIP_DOWN: &str = "Lật dọc";
pub const MARGIN_GUIDE: &str = "Hiện hoặc ẩn khung căn lề in";
pub const RESET: &str = "Đặt lại chỉnh sửa và bố cục mặc định";

/// Percents the photo can be scaled to.
pub const SCALES: std::ops::RangeInclusive<u16> = 25..=200;
pub const SCALE_STEP: u16 = 5;

/// Text of the choices, and of those of [`fit_modes`].
pub const CHOICE_TEXT: f32 = 11.5;
pub const FIT_TEXT: f32 = 12.5;

/// One of a few choices beside each other: its value, name and hint.
pub type Choice<T> = (T, &'static str, &'static str);

pub const ORIENTATIONS: [Choice<PrintOrientation>; 3] = [
    (PrintOrientation::Auto, "Tự động", "Tự xoay dọc hoặc ngang theo ảnh"),
    (PrintOrientation::Portrait, "Dọc", "Cố định khổ giấy đứng"),
    (PrintOrientation::Landscape, "Ngang", "Cố định khổ giấy ngang"),
];
pub const COLOR_MODES: [Choice<PrintColorMode>; 3] = [
    (PrintColorMode::Color, "In màu", "Giữ nguyên màu sắc gốc của ảnh"),
    (PrintColorMode::Grayscale, "Đen trắng", "Chuyển thang xám tiết kiệm mực"),
    (PrintColorMode::DocumentEnhance, "Tài liệu", "Làm trắng nền giấy, rõ nét chữ chụp"),
];
pub const GRIDS: [Choice<PrintGridLayout>; 4] = [
    (PrintGridLayout::One, "1 ảnh", "In 1 ảnh lớn trên mỗi trang"),
    (PrintGridLayout::Two, "2 ảnh", "Xếp 2 bản ảnh cạnh nhau trên 1 trang"),
    (PrintGridLayout::Four, "4 ảnh", "Lưới 2 × 2 ảnh trên 1 trang"),
    (PrintGridLayout::Nine, "9 ảnh", "Lưới 3 × 3 ảnh nhỏ trên 1 trang"),
];
pub const MARGINS: [Choice<PrintMarginPreset>; 4] = [
    (PrintMarginPreset::None, "0 mm", "Không chừa lề giấy"),
    (PrintMarginPreset::Narrow, "5 mm", "Lề hẹp 5 mm mỗi cạnh"),
    (PrintMarginPreset::Normal, "10 mm", "Lề chuẩn 10 mm mỗi cạnh"),
    (PrintMarginPreset::Wide, "15 mm", "Lề rộng 15 mm mỗi cạnh"),
];
pub const ALIGNMENTS: [Choice<PrintAlignment>; 3] = [
    (PrintAlignment::Start, "Đầu", "Căn về mép trên hoặc mép trái"),
    (PrintAlignment::Center, "Giữa", "Căn giữa cân đối trong khung"),
    (PrintAlignment::End, "Cuối", "Căn về mép dưới hoặc mép phải"),
];
pub const QUALITIES: [Choice<PrintQuality>; 3] = [
    (PrintQuality::Draft, "Nháp", "In nhanh tiết kiệm mực (180 DPI)"),
    (PrintQuality::Standard, "Tiêu chuẩn", "Cân bằng tốc độ và độ nét (240 DPI)"),
    (PrintQuality::High, "Cao", "Sắc nét tối đa cho ảnh (300 DPI)"),
];

pub fn fit_modes() -> [Choice<PrintFitMode>; 2] {
    PrintFitMode::ALL.map(|mode| (mode, mode.label(), mode.description()))
}

pub fn window_title(photo: &str) -> String {
    format!("In ảnh · {photo} — 1807zalo")
}

/// Width of the settings in a window of this width.
pub fn sidebar_width(window: f32) -> f32 {
    if window < 820.0 {
        316.0
    } else {
        356.0
    }
}

/// How far along its slider the scale is, from 0 to 1.
pub fn scale_part(percent: u16) -> f32 {
    f32::from(percent.saturating_sub(*SCALES.start())) / f32::from(SCALES.end() - SCALES.start())
}

/// How much of the way one step is.
pub fn scale_step() -> f32 {
    f32::from(SCALE_STEP) / f32::from(SCALES.end() - SCALES.start())
}

/// The scale at that place, in whole steps.
pub fn scale_at(part: f32) -> u16 {
    let percent = f32::from(*SCALES.start()) + part * f32::from(SCALES.end() - SCALES.start());
    (percent / f32::from(SCALE_STEP)).round() as u16 * SCALE_STEP
}

pub fn printer_label(printer: &PrinterInfo) -> String {
    let name = &printer.name;
    match (printer.is_default, printer.is_offline) {
        (true, true) => format!("{name} (Mặc định · Ngoại tuyến)"),
        (true, false) => format!("{name} (Mặc định)"),
        (false, true) => format!("{name} (Ngoại tuyến)"),
        (false, false) => name.clone(),
    }
}

/// What the closed list of printers shows.
pub fn chosen_printer_label(work: &PrintWork) -> String {
    match work.printer() {
        Some(printer) => printer_label(printer),
        None if work.loading => "Đang dò máy in…".to_owned(),
        None => "Không tìm thấy máy in".to_owned(),
    }
}

/// Size of the photo after turning it; that of a common photo while there is none.
fn turned_size(work: &PrintWork, options: &PrintOptions) -> (u32, u32) {
    let (width, height) = work.photo.as_ref().map_or((4, 3), |photo| photo.size);
    transformed_dimensions(width, height, options.normalized_rotation())
}

fn paper_mm(options: &PrintOptions, (width, height): (u32, u32)) -> (f32, f32) {
    page_size_mm(options.paper_size, options.orientation, width, height)
}

/// Beside "Cỡ giấy".
pub fn paper_hint(work: &PrintWork) -> String {
    let (width, height) = paper_mm(&work.options, turned_size(work, &work.options));
    format!("{width:.0} × {height:.0} mm")
}

/// Beside "Hướng giấy": what "Tự động" comes to.
pub fn orientation_hint(work: &PrintWork) -> Option<String> {
    let is_auto = work.options.orientation == PrintOrientation::Auto && work.photo.is_some();
    let (width, height) = turned_size(work, &work.options);
    is_auto.then(|| format!("→ {}", work.options.orientation.resolve(width, height).label()))
}

/// Beside "Số ảnh trên trang".
pub fn grid_hint(work: &PrintWork) -> Option<String> {
    let (width, height) = paper_mm(&work.options, turned_size(work, &work.options));
    let (columns, rows) = work.options.grid_layout.grid_dims(width > height);
    (work.options.grid_layout != PrintGridLayout::One).then(|| format!("{columns} × {rows}"))
}

/// Beside "Tùy chọn nâng cao".
pub fn advanced_hint(options: &PrintOptions) -> String {
    format!("{} · {}", options.alignment.label(), options.quality.label())
}

/// Size of the photo and how fine it prints, and whether that is coarse.
pub fn resolution(work: &PrintWork) -> Option<(String, bool)> {
    let (width, height) = work.photo.as_ref()?.size;
    let dpi = effective_print_dpi(width, height, &work.options);
    let (across, down) = turned_size(work, &work.options);
    let fine = dpi.map(|dpi| format!(" · ~{dpi} DPI")).unwrap_or_default();
    Some((format!("{across} × {down} px{fine}"), dpi.is_some_and(|dpi| dpi < COARSE_DPI)))
}

/// Line under the page.
pub fn summary(work: &PrintWork) -> String {
    if work.loading {
        return LOADING.to_owned();
    }
    let options = &work.options;
    let photo = turned_size(work, options);
    let (width, height) = paper_mm(options, photo);
    let printer = match options.printer_name.trim() {
        "" => String::new(),
        name => format!(" · {name}"),
    };
    format!(
        "{} ({width:.0} × {height:.0} mm) · {} · {} · {} bản{printer}",
        options.paper_size.short_label(),
        options.orientation.resolve(photo.0, photo.1).label(),
        options.grid_layout.short_label(),
        options.clamped_copies(),
    )
}

/// A rectangle in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    /// The same with this much less on every side.
    pub fn shrunk(self, across: f32, down: f32) -> Self {
        let (width, height) = (self.width - 2.0 * across, self.height - 2.0 * down);
        Self { x: self.x + across, y: self.y + down, width, height }
    }
}

/// The page as the preview draws it.
pub struct Page {
    pub paper: Area,
    /// Each place of the photo. All of them show the same part of it.
    pub tiles: Vec<Area>,
    /// That part, from 0 to 1 of the width and height of the turned photo.
    pub part: Area,
    /// Edge of the margins.
    pub guide: Option<Area>,
}

/// Lay out the page in the middle of a stage of this width and height.
pub fn page(work: &PrintWork, options: &PrintOptions, (width, height): (f32, f32)) -> Page {
    const STAGE_PAD: f32 = 12.0;
    const LEAST_PAPER: f32 = 24.0;
    /// Units of the page grid in a millimetre.
    const UNITS: f32 = 10.0;
    let photo = turned_size(work, options);
    let (paper_w, paper_h) = paper_mm(options, photo);
    let room = |side: f32| (side - 2.0 * STAGE_PAD).max(LEAST_PAPER);
    let scale = (room(width) / paper_w).min(room(height) / paper_h);
    let (across, down) = ((paper_w * scale).max(LEAST_PAPER), (paper_h * scale).max(LEAST_PAPER));
    let paper = Area { x: (width - across) * 0.5, y: (height - down) * 0.5, width: across, height: down };

    let units = |mm: f32| (mm * UNITS).round().max(0.0) as u32;
    let (grid_w, grid_h) = (units(paper_w).max(1), units(paper_h).max(1));
    let (margin, gutter) = (units(options.margin_preset.mm()), units(MULTI_UP_GUTTER_MM));
    let tiles =
        compute_page_tiles(photo.0, photo.1, grid_w, grid_h, margin, margin, gutter, gutter, options);
    let (x_unit, y_unit) = (across / grid_w as f32, down / grid_h as f32);
    let place = |tile: &PrintLayoutRect| Area {
        x: paper.x + tile.dst_x as f32 * x_unit,
        y: paper.y + tile.dst_y as f32 * y_unit,
        width: tile.dst_w as f32 * x_unit,
        height: tile.dst_h as f32 * y_unit,
    };
    let (photo_w, photo_h) = (photo.0.max(1) as f32, photo.1.max(1) as f32);
    let part = tiles.first().map_or(Area { x: 0.0, y: 0.0, width: 1.0, height: 1.0 }, |tile| Area {
        x: tile.src_x as f32 / photo_w,
        y: tile.src_y as f32 / photo_h,
        width: tile.src_w as f32 / photo_w,
        height: tile.src_h as f32 / photo_h,
    });
    let margin = options.margin_preset.mm() * scale;
    let edge = |side: f32| margin.min((side * 0.32).max(1.0));
    let guide = (work.show_margin_guide && margin > 0.0).then(|| paper.shrunk(edge(across), edge(down)));
    Page { paper, tiles: tiles.iter().map(place).collect(), part, guide }
}
