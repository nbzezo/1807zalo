//! The application icon as embedded PNG files.

pub const APP_ICON_PNG: &[u8] = include_bytes!("../assets/app_icon.png");
/// Single-letter "Z" glyph of the icon for sizes where the "Zalo" wordmark would be unreadable (title bar, tray).
pub const APP_ICON_SMALL_PNG: &[u8] = include_bytes!("../assets/app_icon_small.png");

/// Picture for the icon of a window, four bytes a pixel.
pub struct WindowIcon {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Render a dynamic 64x64 RGBA window/taskbar icon with a crisp anti-aliased red unread badge
/// (`1`..`99+`) using a 3x5 bitmap pixel font renderer, or the plain icon when nothing is unread.
#[must_use]
pub fn window_icon(unread_count: usize) -> Option<WindowIcon> {
    let base = image::load_from_memory(APP_ICON_PNG).ok()?;
    if unread_count == 0 {
        let base = base.into_rgba8();
        let (width, height) = base.dimensions();
        return Some(WindowIcon { rgba: base.into_raw(), width, height });
    }
    let size: u32 = 64;
    let mut rgba = image::imageops::resize(
        &base.to_rgba8(),
        size,
        size,
        image::imageops::FilterType::Lanczos3,
    )
    .into_raw();

    let label = if unread_count > 99 {
        "99+".to_string()
    } else {
        unread_count.to_string()
    };
    let chars: Vec<char> = label.chars().collect();

    let blend_pixel = |buf: &mut [u8], x: i32, y: i32, r: u8, g: u8, b: u8, alpha: u8| {
        if x < 0 || y < 0 || x >= size as i32 || y >= size as i32 || alpha == 0 {
            return;
        }
        let idx = ((y as u32 * size + x as u32) * 4) as usize;
        let src_a = alpha as f32 / 255.0;
        let dst_a = buf[idx + 3] as f32 / 255.0;
        let out_a = src_a + dst_a * (1.0 - src_a);
        if out_a <= 0.0 {
            return;
        }
        buf[idx] = (((r as f32) * src_a + (buf[idx] as f32) * dst_a * (1.0 - src_a)) / out_a)
            .round()
            .clamp(0.0, 255.0) as u8;
        buf[idx + 1] = (((g as f32) * src_a + (buf[idx + 1] as f32) * dst_a * (1.0 - src_a))
            / out_a)
            .round()
            .clamp(0.0, 255.0) as u8;
        buf[idx + 2] = (((b as f32) * src_a + (buf[idx + 2] as f32) * dst_a * (1.0 - src_a))
            / out_a)
            .round()
            .clamp(0.0, 255.0) as u8;
        buf[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    };

    let scale: f32 = 2.0;
    let badge_radius: f32 = 6.5 * scale;
    let half_span: f32 = if chars.len() >= 3 {
        4.0 * scale
    } else if chars.len() == 2 {
        2.0 * scale
    } else {
        0.0
    };
    let border_w: f32 = 1.2 * scale;
    let cx: f32 = (size as f32) - badge_radius - half_span - border_w.ceil();
    let cy: f32 = badge_radius + border_w.floor();

    let min_y = ((cy - badge_radius - border_w - 1.0).floor() as i32).max(0);
    let max_y = ((cy + badge_radius + border_w + 2.0).ceil() as i32).min(size as i32);
    let min_x = ((cx - half_span - badge_radius - border_w - 1.0).floor() as i32).max(0);
    let max_x = ((cx + half_span + badge_radius + border_w + 2.0).ceil() as i32).min(size as i32);

    for y in min_y..max_y {
        for x in min_x..max_x {
            let fx = x as f32;
            let fy = y as f32;
            let lo_x = cx - half_span;
            let hi_x = (cx + half_span).max(lo_x);
            let clamped_x = fx.clamp(lo_x, hi_x);
            let dist = (fx - clamped_x).hypot(fy - cy);
            if dist <= badge_radius + border_w + 0.6 {
                if dist <= badge_radius - 0.5 {
                    blend_pixel(&mut rgba, x, y, 239, 56, 56, 255);
                } else if dist <= badge_radius + 0.5 {
                    let t = dist - (badge_radius - 0.5);
                    let r = (239.0 * (1.0 - t) + 255.0 * t).round() as u8;
                    let g = (56.0 * (1.0 - t) + 255.0 * t).round() as u8;
                    let b = (56.0 * (1.0 - t) + 255.0 * t).round() as u8;
                    blend_pixel(&mut rgba, x, y, r, g, b, 255);
                } else if dist <= badge_radius + border_w - 0.3 {
                    blend_pixel(&mut rgba, x, y, 255, 255, 255, 255);
                } else {
                    let a = ((badge_radius + border_w + 0.6 - dist) * 255.0)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    blend_pixel(&mut rgba, x, y, 255, 255, 255, a);
                }
            }
        }
    }

    let glyph_rows = |ch: char| -> [u8; 5] {
        match ch {
            '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
            '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
            '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
            '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
            '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
            '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
            '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
            '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
            '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
            '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
            '+' => [0b000, 0b010, 0b111, 0b010, 0b000],
            _ => [0; 5],
        }
    };

    let px_scale: i32 = 2;
    let glyph_w: i32 = 3 * px_scale;
    let glyph_h: i32 = 5 * px_scale;
    let gap: i32 = px_scale;
    let total_w: i32 = (chars.len() as i32) * glyph_w + ((chars.len() as i32 - 1).max(0)) * gap;
    let start_x: i32 = (cx - (total_w as f32) * 0.5).round() as i32;
    let start_y: i32 = (cy - (glyph_h as f32) * 0.5).round() as i32;

    for (idx, ch) in chars.iter().enumerate() {
        let rows = glyph_rows(*ch);
        let gx = start_x + (idx as i32) * (glyph_w + gap);
        for (r, mask) in rows.iter().enumerate() {
            for c in 0..3_i32 {
                if (mask >> (2 - c)) & 1 == 1 {
                    for dy in 0..px_scale {
                        for dx in 0..px_scale {
                            blend_pixel(
                                &mut rgba,
                                gx + c * px_scale + dx,
                                start_y + (r as i32) * px_scale + dy,
                                255,
                                255,
                                255,
                                255,
                            );
                        }
                    }
                }
            }
        }
    }

    Some(WindowIcon {
        rgba,
        width: size,
        height: size,
    })
}

/// Round red mark with the number of unread messages, `size` pixels wide, that Windows lays over the
/// button on the taskbar. As in Zalo for PC it counts to five: more digits are unreadable that small.
#[must_use]
pub fn unread_badge(unread_count: usize, size: u32) -> Option<WindowIcon> {
    if unread_count == 0 {
        return None;
    }
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="32" cy="32" r="32" fill="#e81123"/><path fill="#fff" d="{}"/></svg>"##,
        badge_digits(unread_count)
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default(), &resvg::usvg::Resolvers::default())
        .ok()?;
    let mut picture = resvg::tiny_skia::Pixmap::new(size, size)?;
    let scale = size as f32 / 64.0;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut picture.as_mut());
    let pixels = picture.pixels().iter().map(|pixel| pixel.demultiply());
    let rgba = pixels.flat_map(|pixel| [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]).collect();
    Some(WindowIcon { rgba, width: size, height: size })
}

/// `1`..`5` and `5+` of Be Vietnam Pro SemiBold as outlines, centered in a square of 64.
fn badge_digits(unread_count: usize) -> &'static str {
    match unread_count {
        1 => "M37.7 16.4V47.2H32.1V24.6H26.3V21.2L27.2 20.9Q29.7 20.2 31.2 19.3Q32.8 18.4 34.1 16.8L34.5 16.4Z",
        2 => "M21 47.2V43.3L26.8 38.2Q29.9 35.5 32.2 33.5Q34.5 31.5 35.8 29.8Q37 28 37 25.9Q37 24.3 36.2 23.2Q35.5 22.1 34.3 21.5Q33.1 20.9 31.8 20.9Q30 20.9 28.9 21.6Q27.8 22.3 27.2 23.3Q26.7 24.3 26.4 25.3Q26.2 26.2 26.2 26.7H20.8Q20.8 25.8 21.1 24.4Q21.5 23.1 22.2 21.6Q23 20.1 24.2 18.9Q25.4 17.6 27.4 16.8Q29.3 16 31.9 16Q34.8 16 37.2 17.1Q39.7 18.3 41.2 20.5Q42.6 22.6 42.6 25.7Q42.6 28.5 41.2 30.8Q39.8 33 37.4 35.2Q35 37.4 31.9 39.9L29.4 42.2H43.2V47.2Z",
        3 => "M32 47.6Q28.8 47.6 26.7 46.6Q24.5 45.7 23.2 44.2Q21.9 42.7 21.3 41Q20.7 39.3 20.7 37.8H26.1Q26.1 39.1 26.7 40.3Q27.3 41.4 28.7 42.2Q30 42.9 32 42.9Q34.4 42.9 36 41.6Q37.7 40.4 37.7 38.1Q37.7 36.1 36.3 34.9Q34.9 33.6 32.4 33.6H28.3V29.3H32.5Q34.5 29.3 35.9 28.1Q37.2 26.9 37.2 25.1Q37.2 23.1 35.7 21.9Q34.2 20.6 32 20.6Q30.2 20.6 29 21.4Q27.8 22.2 27.1 23.4Q26.5 24.6 26.5 25.9H21.3Q21.3 24.4 21.9 22.7Q22.4 21 23.7 19.5Q25 17.9 27 17Q29.1 16 32 16Q34.8 16 37.2 17Q39.7 18 41.2 20Q42.7 21.9 42.7 24.6Q42.7 26.3 42 27.7Q41.3 29.1 40.3 30Q39.2 30.8 38 31.3V31.5Q40.2 32.2 41.7 34Q43.3 35.7 43.3 38.4Q43.3 41.3 41.7 43.4Q40.2 45.4 37.6 46.5Q35 47.6 32 47.6Z",
        4 => "M34.2 47.2V40.6L19.2 40.6V35.6L32.8 16.4H39.8V35.8H44.8V40.6H39.8V47.2ZM24.8 35.8H34.2V22.6Z",
        5 => "M31.9 47.6Q29.2 47.6 27.2 46.9Q25.3 46.1 24 44.9Q22.7 43.7 21.9 42.4Q21.2 41 20.9 39.8Q20.6 38.6 20.5 37.9H25.8Q25.8 37.9 25.9 38.4Q26 38.9 26.3 39.7Q26.6 40.4 27.2 41.2Q27.9 41.9 29 42.4Q30.1 42.9 31.8 42.9Q33.9 42.9 35.3 42.1Q36.6 41.2 37.3 39.8Q37.9 38.4 37.9 36.9Q37.9 35.4 37.3 34Q36.6 32.6 35.3 31.7Q34 30.8 32 30.8Q30.4 30.8 29.4 31.3Q28.4 31.8 27.8 32.4Q27.2 33 27 33.5Q26.7 34 26.7 34H21.1L23.8 16.4H41.4V21.4H27.7L26.6 29H26.7Q27 28.6 27.7 28Q28.4 27.4 29.7 26.9Q31 26.4 33.1 26.4Q36.5 26.4 38.8 27.9Q41.1 29.4 42.3 31.8Q43.5 34.2 43.5 36.8Q43.5 38.8 42.8 40.7Q42 42.6 40.6 44.2Q39.2 45.8 37 46.7Q34.8 47.6 31.9 47.6Z",
        _ => "M23.4 46.4Q20.8 46.4 19 45.7Q17.2 45 16 43.9Q14.8 42.8 14.1 41.6Q13.5 40.3 13.2 39.2Q12.9 38.1 12.8 37.4H17.7Q17.7 37.4 17.8 37.9Q17.9 38.4 18.2 39.1Q18.4 39.8 19 40.5Q19.6 41.2 20.7 41.6Q21.7 42.1 23.3 42.1Q25.2 42.1 26.5 41.3Q27.7 40.5 28.3 39.2Q28.9 38 28.9 36.5Q28.9 35.1 28.3 33.8Q27.7 32.5 26.5 31.7Q25.2 30.8 23.4 30.8Q22 30.8 21 31.3Q20.1 31.8 19.6 32.3Q19 32.9 18.8 33.4Q18.6 33.8 18.6 33.8H13.4L15.8 17.6H32.1V22.2H19.4L18.4 29.2H18.6Q18.8 28.9 19.5 28.3Q20.1 27.7 21.3 27.3Q22.5 26.8 24.4 26.8Q27.5 26.8 29.7 28.2Q31.8 29.6 32.9 31.8Q34 34 34 36.5Q34 38.3 33.4 40.1Q32.7 41.8 31.4 43.3Q30 44.7 28 45.6Q26 46.4 23.4 46.4ZM38.8 36.4V33.2H43.3V28.6H46.6V33.2H51.2V36.4H46.6V41H43.3V36.4Z",
    }
}
