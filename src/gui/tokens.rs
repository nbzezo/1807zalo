//! Built-in color tokens for the dark and light palettes, plus the WCAG 2.x contrast math the
//! regression suite uses to keep them readable. Pure data and arithmetic: no egui dependency, so
//! `tests/theme_contrast_regressions.rs` can check every promised pair directly.

/// An opaque sRGB color as `[r, g, b]`.
pub type Rgb = [u8; 3];

/// Every named color of one built-in palette. `ThemePalette::dark()` / `light()` read from here;
/// `theme.json` overrides are applied on top afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaletteTokens {
    pub bg_app: Rgb,
    pub bg_sidebar: Rgb,
    pub bg_chat_canvas: Rgb,
    pub bg_elevated: Rgb,
    pub bg_hover: Rgb,
    pub bg_selected: Rgb,
    pub bg_input: Rgb,
    pub bg_input_track: Rgb,
    pub border: Rgb,
    pub text_primary: Rgb,
    pub text_secondary: Rgb,
    pub text_muted: Rgb,
    /// Secondary text drawn on a highlighted (`bg_selected` / `bg_hover`) row.
    pub text_on_selected_muted: Rgb,
    /// Accent fill for buttons, badges and selection strokes; not meant for text.
    pub primary: Rgb,
    /// Accent used as a text color on canvas, sidebar and highlighted rows.
    pub primary_text: Rgb,
    /// Hover accent; also the keyboard focus ring color.
    pub primary_hover: Rgb,
    pub accent_online: Rgb,
    pub danger: Rgb,
    pub danger_text: Rgb,
    pub warning: Rgb,
    pub reaction_star: Rgb,
    pub code_bg: Rgb,
    pub link_text: Rgb,
    pub primary_fg: Rgb,
    pub bubble_out_bg: Rgb,
    pub bubble_out_text: Rgb,
    pub bubble_out_meta: Rgb,
    pub bubble_in_bg: Rgb,
    pub bubble_in_border: Rgb,
    pub bubble_in_text: Rgb,
    pub bubble_in_meta: Rgb,
}

/// macOS-style graphite dark palette.
pub const DARK: PaletteTokens = PaletteTokens {
    bg_app: [0x26, 0x27, 0x2B],
    bg_sidebar: [0x20, 0x21, 0x25],
    bg_chat_canvas: [0x1B, 0x1C, 0x1F],
    bg_elevated: [0x2A, 0x2B, 0x30],
    bg_hover: [0x30, 0x32, 0x37],
    bg_selected: [0x1F, 0x3A, 0x63],
    bg_input: [0x1A, 0x1B, 0x1E],
    bg_input_track: [0x2C, 0x2E, 0x33],
    border: [0x38, 0x3A, 0x40],
    text_primary: [0xEC, 0xED, 0xEF],
    text_secondary: [0xB8, 0xBC, 0xC4],
    text_muted: [0x9C, 0xA1, 0xAA],
    text_on_selected_muted: [0xB8, 0xBC, 0xC4],
    primary: [0x25, 0x63, 0xEB],
    primary_text: [0x6A, 0xAE, 0xFC],
    primary_hover: [0x60, 0xA5, 0xFA],
    accent_online: [0x4A, 0xDE, 0x80],
    danger: [0xDC, 0x26, 0x26],
    danger_text: [0xF8, 0x71, 0x71],
    warning: [0xFB, 0xBF, 0x24],
    reaction_star: [0xFB, 0xBF, 0x24],
    code_bg: [0x16, 0x17, 0x1A],
    link_text: [0x60, 0xA5, 0xFA],
    primary_fg: [0xFF, 0xFF, 0xFF],
    bubble_out_bg: [0x1A, 0x62, 0xD6],
    bubble_out_text: [0xFF, 0xFF, 0xFF],
    bubble_out_meta: [0xE3, 0xEE, 0xFF],
    bubble_in_bg: [0x32, 0x34, 0x3A],
    bubble_in_border: [0x32, 0x34, 0x3A],
    bubble_in_text: [0xEC, 0xED, 0xEF],
    bubble_in_meta: [0xA3, 0xA8, 0xB1],
};

/// macOS-style light palette with the Zalo blue accent.
pub const LIGHT: PaletteTokens = PaletteTokens {
    bg_app: [0xEC, 0xEE, 0xF2],
    bg_sidebar: [0xF7, 0xF8, 0xFA],
    bg_chat_canvas: [0xFF, 0xFF, 0xFF],
    bg_elevated: [0xFF, 0xFF, 0xFF],
    bg_hover: [0xE8, 0xEA, 0xEE],
    bg_selected: [0xDD, 0xE9, 0xFF],
    bg_input: [0xFF, 0xFF, 0xFF],
    bg_input_track: [0xE8, 0xEA, 0xEE],
    border: [0xD9, 0xDD, 0xE4],
    text_primary: [0x1D, 0x1D, 0x1F],
    text_secondary: [0x4B, 0x51, 0x60],
    text_muted: [0x64, 0x6B, 0x78],
    text_on_selected_muted: [0x4B, 0x51, 0x60],
    primary: [0x00, 0x68, 0xFF],
    primary_text: [0x00, 0x55, 0xD4],
    primary_hover: [0x00, 0x55, 0xD4],
    accent_online: [0x04, 0x78, 0x57],
    danger: [0xC3, 0x18, 0x18],
    danger_text: [0xC3, 0x18, 0x18],
    warning: [0x9A, 0x5B, 0x00],
    reaction_star: [0x9A, 0x5B, 0x00],
    code_bg: [0xF1, 0xF3, 0xF6],
    link_text: [0x00, 0x55, 0xD4],
    primary_fg: [0xFF, 0xFF, 0xFF],
    bubble_out_bg: [0x00, 0x5F, 0xE8],
    bubble_out_text: [0xFF, 0xFF, 0xFF],
    bubble_out_meta: [0xE3, 0xEE, 0xFF],
    bubble_in_bg: [0xEB, 0xEE, 0xF2],
    bubble_in_border: [0xC4, 0xCA, 0xD3],
    bubble_in_text: [0x1D, 0x1D, 0x1F],
    bubble_in_meta: [0x5C, 0x64, 0x70],
};

/// Built-in tokens for the requested mode.
pub fn palette(dark: bool) -> &'static PaletteTokens {
    if dark {
        &DARK
    } else {
        &LIGHT
    }
}

fn srgb_channel_to_linear(v: u8) -> f32 {
    let vf = f32::from(v) / 255.0;
    if vf <= 0.04045 {
        vf / 12.92
    } else {
        ((vf + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG 2.x relative luminance of an sRGB color, in `0.0..=1.0`.
pub fn relative_luminance(c: Rgb) -> f32 {
    0.2126 * srgb_channel_to_linear(c[0])
        + 0.7152 * srgb_channel_to_linear(c[1])
        + 0.0722 * srgb_channel_to_linear(c[2])
}

/// WCAG 2.x contrast ratio between two colors, in `1.0..=21.0` (order does not matter).
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}
