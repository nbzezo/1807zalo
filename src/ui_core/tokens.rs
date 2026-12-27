//! Built-in color tokens for the dark and light palettes, plus the WCAG 2.x contrast math the
//! regression suite uses to keep them readable. Pure data and arithmetic: no UI framework dependency, so
//! `tests/theme_contrast_regressions.rs` can check every promised pair directly.

use super::appearance::ThemeStyle;

/// An opaque sRGB color as `[r, g, b]`.
pub type Rgb = [u8; 3];
/// An sRGB color with straight (unmultiplied) alpha as `[r, g, b, a]`.
pub type Rgba = [u8; 4];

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
    /// Context menus, hover toolbars and other floating popovers.
    pub bg_popover: Rgb,
    /// Dimming layer behind modal dialogs and the lock screen.
    pub scrim: Rgba,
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
    /// Warning banner fill, border and text (e.g. the scheduling notice).
    pub warning_bg: Rgb,
    pub warning_border: Rgb,
    pub warning_fg: Rgb,
    /// Fill of confirm/success buttons; white text on it stays >= 4.5:1.
    pub success: Rgb,
    pub reaction_star: Rgb,
    pub code_bg: Rgb,
    pub link_text: Rgb,
    pub primary_fg: Rgb,
    pub bubble_out_bg: Rgb,
    pub bubble_out_text: Rgb,
    pub bubble_out_meta: Rgb,
    /// Mark of a message the other side has read.
    pub bubble_out_read: Rgb,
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
    bg_popover: [0x21, 0x25, 0x2B],
    scrim: [0x06, 0x09, 0x10, 0xB2],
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
    warning_bg: [0x34, 0x29, 0x16],
    warning_border: [0xF5, 0x9E, 0x0B],
    warning_fg: [0xFE, 0xF3, 0xC7],
    success: [0x15, 0x80, 0x3D],
    reaction_star: [0xFB, 0xBF, 0x24],
    code_bg: [0x16, 0x17, 0x1A],
    link_text: [0x60, 0xA5, 0xFA],
    primary_fg: [0xFF, 0xFF, 0xFF],
    bubble_out_bg: [0x1A, 0x62, 0xD6],
    bubble_out_text: [0xFF, 0xFF, 0xFF],
    bubble_out_meta: [0xE3, 0xEE, 0xFF],
    bubble_out_read: [0x8F, 0xF0, 0xFF],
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
    bg_popover: [0xFF, 0xFF, 0xFF],
    scrim: [0x0F, 0x17, 0x2A, 0x84],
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
    warning_bg: [0xFF, 0xFB, 0xEB],
    warning_border: [0xD9, 0x77, 0x06],
    warning_fg: [0x92, 0x40, 0x0E],
    success: [0x15, 0x80, 0x3D],
    reaction_star: [0x9A, 0x5B, 0x00],
    code_bg: [0xF1, 0xF3, 0xF6],
    link_text: [0x00, 0x55, 0xD4],
    primary_fg: [0xFF, 0xFF, 0xFF],
    bubble_out_bg: [0x00, 0x5F, 0xE8],
    bubble_out_text: [0xFF, 0xFF, 0xFF],
    bubble_out_meta: [0xE3, 0xEE, 0xFF],
    bubble_out_read: [0x8F, 0xF0, 0xFF],
    bubble_in_bg: [0xEB, 0xEE, 0xF2],
    bubble_in_border: [0xC4, 0xCA, 0xD3],
    bubble_in_text: [0x1D, 0x1D, 0x1F],
    bubble_in_meta: [0x5C, 0x64, 0x70],
};

/// Dark palette of the depth style: blue-tinted surfaces that get lighter toward the user.
pub const DEPTH_DARK: PaletteTokens = PaletteTokens {
    bg_app: [0x1D, 0x25, 0x32],
    bg_sidebar: [0x1D, 0x25, 0x32],
    bg_chat_canvas: [0x17, 0x19, 0x1E],
    bg_elevated: [0x2F, 0x34, 0x3E],
    bg_hover: [0x33, 0x3B, 0x49],
    bg_selected: [0x1C, 0x3D, 0x6B],
    bg_input: [0x29, 0x2D, 0x35],
    bg_input_track: [0x2B, 0x31, 0x3C],
    bg_popover: [0x27, 0x2B, 0x33],
    scrim: [0x06, 0x09, 0x10, 0xB2],
    border: [0x47, 0x50, 0x60],
    text_primary: [0xF1, 0xF3, 0xF6],
    text_secondary: [0xC3, 0xC9, 0xD3],
    text_muted: [0xA4, 0xAC, 0xB9],
    text_on_selected_muted: [0xC3, 0xC9, 0xD3],
    primary: [0x00, 0x68, 0xFF],
    primary_text: [0x7A, 0xB7, 0xFF],
    primary_hover: [0x60, 0xA5, 0xFA],
    accent_online: [0x4A, 0xDE, 0x80],
    danger: [0xDC, 0x26, 0x26],
    danger_text: [0xFC, 0x85, 0x85],
    warning: [0xFB, 0xBF, 0x24],
    warning_bg: [0x34, 0x29, 0x16],
    warning_border: [0xF5, 0x9E, 0x0B],
    warning_fg: [0xFE, 0xF3, 0xC7],
    success: [0x15, 0x80, 0x3D],
    reaction_star: [0xFB, 0xBF, 0x24],
    code_bg: [0x12, 0x15, 0x1A],
    link_text: [0x6A, 0xAE, 0xFC],
    primary_fg: [0xFF, 0xFF, 0xFF],
    bubble_out_bg: [0x00, 0x5F, 0xE8],
    bubble_out_text: [0xFF, 0xFF, 0xFF],
    bubble_out_meta: [0xE3, 0xEE, 0xFF],
    bubble_out_read: [0x8F, 0xF0, 0xFF],
    bubble_in_bg: [0x29, 0x2D, 0x35],
    bubble_in_border: [0x29, 0x2D, 0x35],
    bubble_in_text: [0xF1, 0xF3, 0xF6],
    bubble_in_meta: [0xAE, 0xB5, 0xC1],
};

/// Light palette of the depth style: white content on a cool, tinted window.
pub const DEPTH_LIGHT: PaletteTokens = PaletteTokens {
    bg_app: [0xE0, 0xE7, 0xF2],
    bg_sidebar: [0xE0, 0xE7, 0xF2],
    bg_chat_canvas: [0xFF, 0xFF, 0xFF],
    bg_elevated: [0xFF, 0xFF, 0xFF],
    bg_hover: [0xD3, 0xDD, 0xEB],
    bg_selected: [0xCF, 0xE0, 0xFB],
    bg_input: [0xED, 0xF0, 0xF5],
    bg_input_track: [0xD9, 0xE1, 0xEC],
    bg_popover: [0xFD, 0xFD, 0xFE],
    scrim: [0x0F, 0x17, 0x2A, 0x84],
    border: [0xC9, 0xD3, 0xE1],
    text_primary: [0x1B, 0x1D, 0x22],
    text_secondary: [0x47, 0x4E, 0x5C],
    text_muted: [0x56, 0x5E, 0x6D],
    text_on_selected_muted: [0x47, 0x4E, 0x5C],
    primary: [0x00, 0x68, 0xFF],
    primary_text: [0x00, 0x4F, 0xC6],
    primary_hover: [0x00, 0x55, 0xD4],
    accent_online: [0x07, 0x60, 0x3E],
    danger: [0xC3, 0x18, 0x18],
    danger_text: [0xB0, 0x14, 0x14],
    warning: [0x7F, 0x4A, 0x00],
    warning_bg: [0xFF, 0xFB, 0xEB],
    warning_border: [0xD9, 0x77, 0x06],
    warning_fg: [0x92, 0x40, 0x0E],
    success: [0x15, 0x80, 0x3D],
    reaction_star: [0x7F, 0x4A, 0x00],
    code_bg: [0xF1, 0xF4, 0xF8],
    link_text: [0x00, 0x50, 0xC8],
    primary_fg: [0xFF, 0xFF, 0xFF],
    bubble_out_bg: [0x00, 0x5F, 0xE8],
    bubble_out_text: [0xFF, 0xFF, 0xFF],
    bubble_out_meta: [0xE3, 0xEE, 0xFF],
    bubble_out_read: [0x8F, 0xF0, 0xFF],
    bubble_in_bg: [0xED, 0xF0, 0xF5],
    bubble_in_border: [0xC4, 0xCD, 0xD9],
    bubble_in_text: [0x1B, 0x1D, 0x22],
    bubble_in_meta: [0x56, 0x60, 0x70],
};

impl PaletteTokens {
    /// Every opaque color token as `(field name, rgb)`, in declaration order; `scrim` (the only
    /// translucent token) is read directly. Used by the design-doc sync test.
    pub fn opaque_entries(&self) -> [(&'static str, Rgb); 37] {
        [
            ("bg_app", self.bg_app),
            ("bg_sidebar", self.bg_sidebar),
            ("bg_chat_canvas", self.bg_chat_canvas),
            ("bg_elevated", self.bg_elevated),
            ("bg_hover", self.bg_hover),
            ("bg_selected", self.bg_selected),
            ("bg_input", self.bg_input),
            ("bg_input_track", self.bg_input_track),
            ("bg_popover", self.bg_popover),
            ("border", self.border),
            ("text_primary", self.text_primary),
            ("text_secondary", self.text_secondary),
            ("text_muted", self.text_muted),
            ("text_on_selected_muted", self.text_on_selected_muted),
            ("primary", self.primary),
            ("primary_text", self.primary_text),
            ("primary_hover", self.primary_hover),
            ("accent_online", self.accent_online),
            ("danger", self.danger),
            ("danger_text", self.danger_text),
            ("warning", self.warning),
            ("warning_bg", self.warning_bg),
            ("warning_border", self.warning_border),
            ("warning_fg", self.warning_fg),
            ("success", self.success),
            ("reaction_star", self.reaction_star),
            ("code_bg", self.code_bg),
            ("link_text", self.link_text),
            ("primary_fg", self.primary_fg),
            ("bubble_out_bg", self.bubble_out_bg),
            ("bubble_out_text", self.bubble_out_text),
            ("bubble_out_meta", self.bubble_out_meta),
            ("bubble_out_read", self.bubble_out_read),
            ("bubble_in_bg", self.bubble_in_bg),
            ("bubble_in_border", self.bubble_in_border),
            ("bubble_in_text", self.bubble_in_text),
            ("bubble_in_meta", self.bubble_in_meta),
        ]
    }
}

/// Colors that are deliberately the same in both modes and are not user-themable: OS window
/// controls, third-party brand/file-type hues, label categories, map rendering and the dark
/// chrome of the photo/video/map viewers. Every hard-coded color outside `theme.rs` and
/// `palette.rs` lives here.
pub mod fixed {
    use super::{Rgb, Rgba};

    pub const WINDOW_CLOSE_MAC: Rgb = [0xFF, 0x5F, 0x57];
    pub const WINDOW_MINIMIZE_MAC: Rgb = [0xFE, 0xBC, 0x2E];
    pub const WINDOW_ZOOM_MAC: Rgb = [0x28, 0xC8, 0x40];
    pub const WINDOW_CLOSE_HOVER_WIN: Rgb = [0xE8, 0x11, 0x23];

    /// Window backdrop of the depth style, from the top left to the bottom right. Text has to read
    /// on all three; `bg_app` is the solid color that stands in for them.
    pub const DEPTH_DARK_BACKDROP: [Rgb; 3] = [[0x1A, 0x2D, 0x42], [0x1D, 0x25, 0x32], [0x32, 0x27, 0x2C]];
    pub const DEPTH_LIGHT_BACKDROP: [Rgb; 3] = [[0xCF, 0xE1, 0xF0], [0xE0, 0xE7, 0xF2], [0xF7, 0xE5, 0xD8]];

    /// A deadline of a saved message that has passed.
    pub const OVERDUE: Rgb = [0xFF, 0x00, 0x00];
    pub const REACTION_PINK: Rgb = [0xEC, 0x48, 0x99];

    /// Group picture made of members' photos: the disc behind them and the count of the others.
    pub const GROUP_PICTURE: Rgb = [26, 30, 38];
    pub const GROUP_MORE: Rgb = [52, 60, 76];
    pub const GROUP_MORE_TEXT: Rgb = [220, 228, 242];

    /// Conversation label categories, in menu order; unknown labels use the last hue.
    pub const LABELS: [(&str, Rgb); 6] = crate::labels::DEFAULT_LABELS;

    /// Dot color of a conversation label.
    pub fn label_color(name: &str) -> Rgb {
        LABELS
            .iter()
            .find(|(label, _)| *label == name)
            .map_or(LABELS[LABELS.len() - 1].1, |(_, rgb)| *rgb)
    }

    /// Note paper: (background, text) for light theme, then for dark theme. Pastel pairs
    /// whose text stays readable at 4.5:1 or better on its own background in both themes.
    pub struct NotePaper {
        pub light_bg: Rgb,
        pub light_text: Rgb,
        pub dark_bg: Rgb,
        pub dark_text: Rgb,
    }

    /// Paper for a note color; `None` for the neutral default (theme surface).
    pub fn note_paper(color: crate::personal_notes::NoteColor) -> Option<NotePaper> {
        use crate::personal_notes::NoteColor as C;
        let (light_bg, light_text, dark_bg, dark_text) = match color {
            C::Default => return None,
            C::Yellow => ([0xF8, 0xE6, 0xA0], [0x4E, 0x3D, 0x13], [0x51, 0x45, 0x1F], [0xF7, 0xE7, 0xA9]),
            C::Lime => ([0xD7, 0xE8, 0xA2], [0x34, 0x40, 0x1B], [0x3B, 0x48, 0x22], [0xE4, 0xF1, 0xB9]),
            C::Green => ([0xBF, 0xE3, 0xC0], [0x17, 0x3D, 0x25], [0x24, 0x4A, 0x2C], [0xD2, 0xEB, 0xCF]),
            C::Teal => ([0xB7, 0xE3, 0xDD], [0x14, 0x3C, 0x38], [0x23, 0x49, 0x45], [0xCD, 0xEE, 0xE8]),
            C::Blue => ([0xBE, 0xDA, 0xF4], [0x17, 0x3A, 0x58], [0x24, 0x46, 0x5F], [0xD7, 0xE9, 0xF8]),
            C::Indigo => ([0xCD, 0xD2, 0xF6], [0x29, 0x31, 0x5D], [0x35, 0x3B, 0x67], [0xE1, 0xE4, 0xFA]),
            C::Purple => ([0xDD, 0xCB, 0xF0], [0x43, 0x26, 0x5C], [0x49, 0x34, 0x5D], [0xEB, 0xDD, 0xFA]),
            C::Pink => ([0xF2, 0xC9, 0xDE], [0x5B, 0x29, 0x43], [0x59, 0x34, 0x48], [0xF7, 0xDD, 0xEC]),
            C::Red => ([0xF1, 0xC6, 0xC2], [0x60, 0x2A, 0x25], [0x60, 0x36, 0x33], [0xF8, 0xDD, 0xDA]),
            C::Orange => ([0xF6, 0xD2, 0xB1], [0x5C, 0x35, 0x1C], [0x5F, 0x41, 0x2C], [0xFA, 0xE3, 0xCE]),
            C::Brown => ([0xDD, 0xCC, 0xBC], [0x49, 0x34, 0x26], [0x4E, 0x40, 0x34], [0xEB, 0xDD, 0xD0]),
            C::Gray => ([0xD8, 0xDD, 0xE3], [0x30, 0x39, 0x41], [0x3E, 0x45, 0x4C], [0xE5, 0xE9, 0xED]),
        };
        Some(NotePaper { light_bg, light_text, dark_bg, dark_text })
    }

    pub const FILE_WORD: Rgb = [0x25, 0x63, 0xEB];
    pub const FILE_EXCEL: Rgb = [0x16, 0xA3, 0x4A];
    pub const FILE_POWERPOINT: Rgb = [0xEA, 0x58, 0x0C];
    pub const FILE_PDF: Rgb = [0xDC, 0x26, 0x26];
    pub const FILE_VIDEO: Rgb = [0x7C, 0x3A, 0xED];
    pub const FILE_ARCHIVE: Rgb = [0xD9, 0x77, 0x06];
    pub const FILE_OTHER: Rgb = [0x64, 0x74, 0x8B];

    pub const ATTACH_PDF: Rgb = [0xEB, 0x57, 0x57];
    pub const ATTACH_WORD: Rgb = [0x2D, 0x78, 0xF0];
    pub const ATTACH_EXCEL: Rgb = [0x27, 0xAE, 0x60];
    pub const ATTACH_POWERPOINT: Rgb = [0xF2, 0x99, 0x4A];
    pub const ATTACH_ARCHIVE: Rgb = [0xF2, 0xC9, 0x4C];

    /// Accent presets offered in Cài đặt → Giao diện: (name, hex, color).
    pub const ACCENT_SWATCHES: [(&str, &str, Rgb); 7] = [
        ("Zalo Blue", "#0068FF", [0x00, 0x68, 0xFF]),
        ("Atom Blue", "#528BFF", [0x52, 0x8B, 0xFF]),
        ("Emerald", "#059669", [0x05, 0x96, 0x69]),
        ("Violet", "#7C3AED", [0x7C, 0x3A, 0xED]),
        ("Rose", "#E11D48", [0xE1, 0x1D, 0x48]),
        ("Amber", "#D97706", [0xD9, 0x77, 0x06]),
        ("Slate", "#475569", [0x47, 0x55, 0x69]),
    ];

    /// Theme picker preview cards (they show the other mode, so they cannot follow the palette).
    pub const PREVIEW_LIGHT_SURFACE: Rgb = [0xF1, 0xF6, 0xFF];
    pub const PREVIEW_DARK_SURFACE: Rgb = [0x1A, 0x1D, 0x23];
    pub const PREVIEW_DARK_BUBBLE: Rgb = [0x28, 0x2D, 0x34];
    pub const PREVIEW_LIGHT_BUBBLE: Rgb = [0xE8, 0xEE, 0xF6];
    /// Custom-bubble preview text, picked by the bubble's luminance.
    pub const PREVIEW_TEXT_ON_LIGHT: Rgb = [0x0F, 0x17, 0x2A];
    pub const PREVIEW_IN_TEXT_ON_DARK: Rgb = [0xD7, 0xDA, 0xE0];
    pub const PREVIEW_IN_META_ON_LIGHT: Rgb = [0x64, 0x74, 0x8B];
    pub const PREVIEW_IN_META_ON_DARK: Rgb = [0x8E, 0x96, 0xA5];
    pub const PREVIEW_OUT_TEXT_ON_DARK: Rgb = [0xEB, 0xF0, 0xF6];
    pub const PREVIEW_OUT_META_ON_LIGHT: Rgb = [0x47, 0x5C, 0x7A];
    pub const PREVIEW_OUT_META_ON_DARK: Rgb = [0x9A, 0xAB, 0xC0];

    /// OpenStreetMap-style fallback grid and map chrome.
    pub const MAP_DARK_BG: Rgb = [0x21, 0x29, 0x36];
    pub const MAP_DARK_MINOR_ROAD: Rgb = [0x2F, 0x3A, 0x4A];
    pub const MAP_DARK_MAJOR_ROAD: Rgb = [0x40, 0x4F, 0x63];
    pub const MAP_DARK_PARK: Rgba = [0x22, 0x5A, 0x3E, 0x6E];
    pub const MAP_LIGHT_BG: Rgb = [0xEE, 0xF2, 0xF7];
    pub const MAP_LIGHT_MINOR_ROAD: Rgb = [0xDA, 0xE2, 0xEC];
    pub const MAP_LIGHT_MAJOR_ROAD: Rgb = [0xFD, 0xE6, 0x8A];
    pub const MAP_LIGHT_PARK: Rgba = [0xBB, 0xF7, 0xD0, 0x96];
    pub const MAP_PLACEHOLDER: Rgb = [0xE2, 0xE8, 0xF0];
    pub const MAP_ATTRIBUTION_TEXT: Rgb = [0x1E, 0x29, 0x3B];
    pub const MAP_PIN: Rgb = [0xEF, 0x44, 0x44];
    pub const MAP_PIN_BORDER: Rgb = [0xB9, 0x1C, 0x1C];

    /// Dark chrome of the call stage and the photo/video/map viewers.
    pub const MEDIA_STAGE: Rgb = [0x0F, 0x14, 0x1E];
    pub const MEDIA_TILE: Rgb = [0x0A, 0x0E, 0x16];
    pub const MEDIA_TILE_EDGE: Rgb = [0x08, 0x0B, 0x12];
    pub const MEDIA_TILE_STROKE: Rgba = [0x94, 0xA3, 0xB8, 0x46];
    pub const MEDIA_BACKDROP_DARK: Rgba = [0x18, 0x1A, 0x1F, 0xF4];
    pub const MEDIA_BACKDROP_LIGHT: Rgba = [0x18, 0x1C, 0x24, 0xE4];
    pub const MEDIA_VIEWER_BG: Rgba = [0x0C, 0x0E, 0x12, 0xF8];
    pub const MEDIA_CONTROLS_BG: Rgba = [0x1A, 0x1D, 0x24, 0xF0];
    pub const MEDIA_TOOLBAR_BG: Rgba = [0x0F, 0x17, 0x2A, 0xF0];
    pub const MEDIA_META_TEXT: Rgb = [0xBA, 0xC8, 0xDC];
    /// Label on the green "accept call" button in dark mode.
    pub const CALL_ACCEPT_FG_DARK: Rgb = [0x0A, 0x14, 0x0E];
}

/// Built-in tokens for the requested mode in the classic style.
pub fn palette(dark: bool) -> &'static PaletteTokens {
    styled(dark, ThemeStyle::Classic)
}

/// Built-in tokens for the requested mode and style.
pub fn styled(dark: bool, style: ThemeStyle) -> &'static PaletteTokens {
    match (style, dark) {
        (ThemeStyle::Classic, true) => &DARK,
        (ThemeStyle::Classic, false) => &LIGHT,
        (ThemeStyle::Depth, true) => &DEPTH_DARK,
        (ThemeStyle::Depth, false) => &DEPTH_LIGHT,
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
