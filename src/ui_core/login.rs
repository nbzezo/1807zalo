//! Layout and wording of the login screen.

use super::lucide;

/// Produces an optically blurred, camera-unscannable copy of a QR image using a 3-pass separable box blur.
pub fn blur_qr_image(src: &image::RgbaImage) -> image::RgbaImage {
    let (w, h) = (src.width() as usize, src.height() as usize);
    if w == 0 || h == 0 {
        return image::RgbaImage::default();
    }
    let radius = ((w.min(h) as f32 * 0.085).round() as usize).max(3).clamp(3, 18);
    let mut buf: Vec<[f32; 3]> = src
        .pixels()
        .map(|c| [c[0] as f32, c[1] as f32, c[2] as f32])
        .collect();
    let mut tmp = vec![[0.0_f32; 3]; buf.len()];
    let r_i = radius as isize;
    let win = (radius * 2 + 1) as f32;

    for _ in 0..3 {
        let w_max = (w - 1) as isize;
        for y in 0..h {
            let row = y * w;
            let mut acc = [0.0_f32; 3];
            for k in -r_i..=r_i {
                let sx = k.max(0).min(w_max) as usize;
                let p = buf[row + sx];
                acc[0] += p[0];
                acc[1] += p[1];
                acc[2] += p[2];
            }
            for x in 0..w {
                tmp[row + x] = [acc[0] / win, acc[1] / win, acc[2] / win];
                let x_i = x as isize;
                let sub_x = (x_i - r_i).max(0).min(w_max) as usize;
                let add_x = (x_i + r_i + 1).max(0).min(w_max) as usize;
                let p_sub = buf[row + sub_x];
                let p_add = buf[row + add_x];
                acc[0] += p_add[0] - p_sub[0];
                acc[1] += p_add[1] - p_sub[1];
                acc[2] += p_add[2] - p_sub[2];
            }
        }

        let h_max = (h - 1) as isize;
        for x in 0..w {
            let mut acc = [0.0_f32; 3];
            for k in -r_i..=r_i {
                let sy = k.max(0).min(h_max) as usize;
                let p = tmp[sy * w + x];
                acc[0] += p[0];
                acc[1] += p[1];
                acc[2] += p[2];
            }
            for y in 0..h {
                buf[y * w + x] = [acc[0] / win, acc[1] / win, acc[2] / win];
                let y_i = y as isize;
                let sub_y = (y_i - r_i).max(0).min(h_max) as usize;
                let add_y = (y_i + r_i + 1).max(0).min(h_max) as usize;
                let p_sub = tmp[sub_y * w + x];
                let p_add = tmp[add_y * w + x];
                acc[0] += p_add[0] - p_sub[0];
                acc[1] += p_add[1] - p_sub[1];
                acc[2] += p_add[2] - p_sub[2];
            }
        }
    }

    image::RgbaImage::from_fn(src.width(), src.height(), |x, y| {
        let p = buf[y as usize * w + x as usize];
        let r = (p[0] * 0.72 + 248.0 * 0.28).round().max(0.0).clamp(0.0, 255.0) as u8;
        let g = (p[1] * 0.72 + 250.0 * 0.28).round().max(0.0).clamp(0.0, 255.0) as u8;
        let b = (p[2] * 0.72 + 252.0 * 0.28).round().max(0.0).clamp(0.0, 255.0) as u8;
        image::Rgba([r, g, b, 255])
    })
}

/// Classifies a raw QR error into a calm overlay headline, subtitle, and clean detail line.
pub fn format_qr_error_summary(raw: &str) -> (&'static str, &'static str, String) {
    let stripped = raw.trim().trim_start_matches("⚠️").trim();
    let stripped = stripped
        .strip_prefix("Quét QR thất bại hoặc hết hạn:")
        .or_else(|| stripped.strip_prefix("Xác nhận đăng nhập QR thất bại:"))
        .unwrap_or(stripped)
        .trim();
    let detail = if stripped.is_empty() {
        "Mã QR không còn hiệu lực.".to_string()
    } else {
        let mut chars = stripped.chars();
        match chars.next() {
            Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
            None => "Mã QR không còn hiệu lực.".to_string(),
        }
    };
    let lower = detail.to_lowercase();
    if lower.contains("18012") || lower.contains("giới hạn") || lower.contains("quá nhiều") {
        ("Tạm giới hạn tạo mã", "Vui lòng đợi rồi thử lại", detail)
    } else if lower.contains("hết thời gian")
        || lower.contains("hết hạn")
        || lower.contains("hết hiệu lực")
        || lower.contains("timeout")
        || lower.contains("expired")
    {
        ("Mã QR đã hết hạn", "Tải mã mới để tiếp tục quét", detail)
    } else {
        ("Không thể quét mã QR", "Tải mã mới để thử lại", detail)
    }
}

/// Formats remaining QR validity seconds as `MM:SS`.
pub fn format_qr_remaining(secs: u64) -> String {
    let mins = secs / 60;
    let rem = secs % 60;
    format!("{mins:02}:{rem:02}")
}

/// Pure layout geometry for the login screen across desktop 2-column and narrow 1-column widths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoginLayoutMetrics {
    pub two_column: bool,
    pub shell_w: f32,
    pub left_w: f32,
    pub right_w: f32,
    pub pane_pad_x: f32,
    pub pane_pad_y: f32,
    pub qr_img_side: f32,
    pub qr_box_side: f32,
    pub top_pad: f32,
}

/// Computes responsive geometry for the login split shell without unchecked dynamic clamps.
pub fn compute_login_layout(avail_w: f32, avail_h: f32) -> LoginLayoutMetrics {
    let w = if avail_w.is_finite() && avail_w > 0.0 {
        avail_w
    } else {
        480.0
    };
    let h = if avail_h.is_finite() && avail_h > 0.0 {
        avail_h
    } else {
        360.0
    };
    let two_column = w >= 740.0;
    if two_column {
        let max_shell = (w - 48.0).max(320.0);
        let shell_w = max_shell.min(820.0).max(660.0_f32.min(max_shell));
        let left_w = (shell_w * 0.45).round().max(260.0);
        let right_w = (shell_w - left_w - 1.0).max(280.0);
        let pane_pad_x = if shell_w < 740.0 { 22.0 } else { 28.0 };
        let pane_pad_y = 26.0;
        let right_inner_w = (right_w - pane_pad_x * 2.0).max(180.0);
        let qr_box_side = (right_inner_w - 16.0).min(244.0).clamp(176.0, 244.0);
        let qr_img_side = (qr_box_side - 24.0).max(152.0);
        let top_pad = ((h - 470.0) * 0.42).max(18.0);
        LoginLayoutMetrics {
            two_column: true,
            shell_w,
            left_w,
            right_w,
            pane_pad_x,
            pane_pad_y,
            qr_img_side,
            qr_box_side,
            top_pad,
        }
    } else {
        let outer_margin = if w < 420.0 { 16.0 } else { 32.0 };
        let max_shell = (w - outer_margin).max(180.0);
        let shell_w = max_shell.min(420.0);
        let pane_pad_x = if shell_w < 340.0 { 16.0 } else { 24.0 };
        let pane_pad_y = 20.0;
        let inner_w = (shell_w - pane_pad_x * 2.0).max(140.0);
        let qr_box_side = (inner_w - 8.0).min(244.0).clamp(140.0, 244.0);
        let qr_img_side = (qr_box_side - 24.0).max(116.0);
        let top_pad = ((h - 520.0) * 0.30).max(14.0);
        LoginLayoutMetrics {
            two_column: false,
            shell_w,
            left_w: shell_w,
            right_w: shell_w,
            pane_pad_x,
            pane_pad_y,
            qr_img_side,
            qr_box_side,
            top_pad,
        }
    }
}

/// Heading and steps beside the QR code, or beside the password form. Each step has a badge: its
/// number or an icon.
pub fn quick_guide(qr: bool) -> (&'static str, [(&'static str, &'static str); 3]) {
    if qr {
        let steps = [
            ("1", "Mở ứng dụng Zalo trên điện thoại."),
            ("2", "Chọn biểu tượng quét mã QR ở thanh tìm kiếm."),
            ("3", "Hướng camera vào mã QR bên phải và xác nhận."),
        ];
        ("Cách đăng nhập nhanh", steps)
    } else {
        let steps = [
            (lucide::SHIELD_CHECK, "Khóa phiên lưu mã hóa cục bộ trên máy này."),
            (lucide::CLOUD, "Đồng bộ tin nhắn, media và nhóm thời gian thực."),
            (lucide::LOCK, "Mật khẩu chỉ gửi xác thực, không lưu dạng văn bản."),
        ];
        ("Bảo mật phiên cục bộ", steps)
    }
}
