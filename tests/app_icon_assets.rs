//! Regression checks for the embedded application icon assets (`src/assets/app_icon*`):
//! dimensions, the ICO frame set the Windows resource embedder relies on, and the orange
//! brand palette (copper-orange tile, white bubble).

use image::{GenericImageView, RgbaImage};

const ICON_PNG: &[u8] = include_bytes!("../src/assets/app_icon.png");
const ICON_SMALL_PNG: &[u8] = include_bytes!("../src/assets/app_icon_small.png");
const ICON_ICO: &[u8] = include_bytes!("../src/assets/app_icon.ico");

fn decode(bytes: &[u8]) -> RgbaImage {
    match image::load_from_memory(bytes) {
        Ok(img) => img.into_rgba8(),
        Err(err) => panic!("icon asset does not decode: {err}"),
    }
}

/// Hue in degrees of an RGB pixel, or `None` for a grey pixel.
fn hue(r: u8, g: u8, b: u8) -> Option<f32> {
    let (r, g, b) = (r as f32, g as f32, b as f32);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    if delta < 1.0 {
        return None;
    }
    let h = if max == r {
        ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    Some(h * 60.0)
}

/// Share of strongly coloured opaque pixels whose hue falls in the orange band, plus the
/// share of opaque pixels that are near-white.
fn palette_stats(img: &RgbaImage) -> (f32, f32) {
    let (mut coloured, mut orange, mut opaque, mut white) = (0u32, 0u32, 0u32, 0u32);
    for px in img.pixels() {
        let [r, g, b, a] = px.0;
        if a < 250 {
            continue;
        }
        opaque += 1;
        if r > 240 && g > 240 && b > 240 {
            white += 1;
        }
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        if max < 60 || (max - min) < 120 {
            continue;
        }
        coloured += 1;
        if hue(r, g, b).is_some_and(|h| (8.0..=40.0).contains(&h)) {
            orange += 1;
        }
    }
    assert!(opaque > 0 && coloured > 0, "icon has no opaque coloured pixels");
    (orange as f32 / coloured as f32, white as f32 / opaque as f32)
}

#[test]
fn app_icon_png_is_256_square_with_transparent_corners() {
    let img = decode(ICON_PNG);
    assert_eq!(img.dimensions(), (256, 256));
    for (x, y) in [(0, 0), (255, 0), (0, 255), (255, 255)] {
        assert_eq!(img.get_pixel(x, y).0[3], 0, "corner ({x},{y}) must be transparent");
    }
}

#[test]
fn app_icon_small_png_is_128_square() {
    let img = decode(ICON_SMALL_PNG);
    assert_eq!(img.dimensions(), (128, 128));
}

#[test]
fn app_icon_ico_carries_every_windows_frame_size() {
    assert!(ICON_ICO.len() >= 6, "ICO header truncated");
    assert_eq!(u16::from_le_bytes([ICON_ICO[0], ICON_ICO[1]]), 0);
    assert_eq!(u16::from_le_bytes([ICON_ICO[2], ICON_ICO[3]]), 1, "not an icon resource");
    let count = u16::from_le_bytes([ICON_ICO[4], ICON_ICO[5]]) as usize;
    assert!(ICON_ICO.len() >= 6 + count * 16, "ICO directory truncated");
    let mut sizes: Vec<u32> = (0..count)
        .map(|i| {
            let w = ICON_ICO[6 + i * 16];
            if w == 0 {
                256
            } else {
                u32::from(w)
            }
        })
        .collect();
    sizes.sort_unstable();
    assert_eq!(sizes, vec![16, 24, 32, 48, 64, 128, 256]);

    let decoded = match image::load_from_memory_with_format(ICON_ICO, image::ImageFormat::Ico) {
        Ok(img) => img,
        Err(err) => panic!("ICO does not decode: {err}"),
    };
    assert_eq!(decoded.dimensions(), (256, 256));
}

#[test]
fn app_icon_uses_orange_brand_palette() {
    for (name, bytes) in [("app_icon.png", ICON_PNG), ("app_icon_small.png", ICON_SMALL_PNG)] {
        let (orange_share, white_share) = palette_stats(&decode(bytes));
        assert!(orange_share > 0.9, "{name}: only {orange_share:.2} of coloured pixels are orange");
        assert!(white_share > 0.3, "{name}: white bubble covers only {white_share:.2} of the tile");
    }
}

#[test]
fn ico_large_frame_matches_png_palette() {
    let decoded = match image::load_from_memory_with_format(ICON_ICO, image::ImageFormat::Ico) {
        Ok(img) => img.into_rgba8(),
        Err(err) => panic!("ICO does not decode: {err}"),
    };
    let (orange_share, _) = palette_stats(&decoded);
    assert!(orange_share > 0.9, "ICO 256 frame is not the orange icon ({orange_share:.2})");
}

/// The number of unread messages stands on a red mark in the upper right corner of the icon.
#[test]
fn the_window_icon_tells_how_much_is_unread() {
    use zalo_rust::app_core::app_icon::window_icon;
    let red = |count: usize| {
        let icon = window_icon(count).unwrap();
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
        let marks = icon.rgba.as_chunks::<4>().0.iter().enumerate().filter(|(_, px)| **px == [239, 56, 56, 255]);
        let half = icon.width as usize / 2;
        let places: Vec<usize> = marks.map(|(at, _)| at).collect();
        assert!(places.iter().all(|at| at / icon.width as usize <= half), "in the upper half");
        places.len()
    };
    assert_eq!(red(0), 0);
    assert!(red(7) > 100);
    assert!(red(150) > red(7), "99+ needs more room");
    assert_eq!(window_icon(100).unwrap().rgba, window_icon(5000).unwrap().rgba);
    assert_ne!(window_icon(1).unwrap().rgba, window_icon(2).unwrap().rgba);
}

/// The badge of the taskbar is a red disc that counts to five, sharp at the size it is shown in.
#[test]
fn the_taskbar_badge_counts_to_five() {
    use zalo_rust::app_core::app_icon::unread_badge;
    assert!(unread_badge(0, 16).is_none());
    for size in [16, 20, 24, 32] {
        let badge = |count: usize| unread_badge(count, size).unwrap().rgba;
        let shown: Vec<_> = (1..=6).map(badge).collect();
        for (at, one) in shown.iter().enumerate() {
            assert_eq!(one.len(), (size * size * 4) as usize);
            assert!(shown[at + 1..].iter().all(|other| other != one), "{} at {size}", at + 1);
        }
        assert_eq!(badge(6), badge(5000));
        let pixels = shown[0].as_chunks::<4>().0;
        assert_eq!(pixels[0][3], 0, "the corners are clear");
        assert!(pixels.contains(&[232, 17, 35, 255]) && pixels.contains(&[255, 255, 255, 255]));
    }
}
