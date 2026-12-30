//! The full palette of a frontend: the built-in tokens, the user's `theme.json` and accent
//! overrides, and the variants for selected rows and outgoing bubbles.
//!
//! All decisions are made on [`Rgba`] values; [`ThemePalette::convert`] turns the result into the
//! color type a frontend draws with.

use super::appearance::ThemeStyle;
use super::tokens::{self, PaletteTokens, Rgb, Rgba};

/// A color type a frontend draws with.
pub trait PaletteColor: Copy {
    fn from_rgba(color: Rgba) -> Self;
}

impl PaletteColor for Rgba {
    fn from_rgba(color: Rgba) -> Self {
        color
    }
}

const fn opaque([r, g, b]: Rgb) -> Rgba {
    [r, g, b, u8::MAX]
}

const fn unchanged(color: Rgba) -> Rgba {
    color
}

macro_rules! palette {
    ($($field:ident: $read:ident,)+) => {
        /// Every named color of the interface, in the color type `C`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct ThemePalette<C> {
            pub is_dark: bool,
            /// The colors are those of [`ThemeStyle::Depth`], which also draws a backdrop and shadows.
            pub is_deep: bool,
            /// Outgoing bubbles are dark enough that light text reads better on them.
            pub is_out_dark: bool,
            $(pub $field: C,)+
        }

        impl ThemePalette<Rgba> {
            fn from_tokens(is_dark: bool, style: ThemeStyle, t: &PaletteTokens) -> Self {
                Self {
                    is_dark,
                    is_deep: matches!(style, ThemeStyle::Depth),
                    is_out_dark: takes_light_text(opaque(t.bubble_out_bg)),
                    $($field: $read(t.$field),)+
                }
            }

            /// The same palette in the colors of a frontend.
            pub fn convert<C: PaletteColor>(&self) -> ThemePalette<C> {
                ThemePalette {
                    is_dark: self.is_dark,
                    is_deep: self.is_deep,
                    is_out_dark: self.is_out_dark,
                    $($field: C::from_rgba(self.$field),)+
                }
            }

            /// Every color by its name.
            fn named(&mut self) -> Vec<(&'static str, &mut Rgba)> {
                vec![$((stringify!($field), &mut self.$field),)+]
            }
        }
    };
}

palette! {
    bg_app: opaque,
    bg_sidebar: opaque,
    bg_chat_canvas: opaque,
    bg_elevated: opaque,
    bg_hover: opaque,
    bg_selected: opaque,
    bg_input: opaque,
    bg_input_track: opaque,
    bg_popover: opaque,
    scrim: unchanged,
    border: opaque,
    text_primary: opaque,
    text_secondary: opaque,
    text_muted: opaque,
    text_on_selected_muted: opaque,
    primary: opaque,
    primary_text: opaque,
    primary_hover: opaque,
    accent_online: opaque,
    danger: opaque,
    danger_text: opaque,
    warning: opaque,
    warning_bg: opaque,
    warning_border: opaque,
    warning_fg: opaque,
    success: opaque,
    reaction_star: opaque,
    code_bg: opaque,
    link_text: opaque,
    primary_fg: opaque,
    bubble_out_bg: opaque,
    bubble_out_text: opaque,
    bubble_out_meta: opaque,
    bubble_out_read: opaque,
    bubble_in_bg: opaque,
    bubble_in_border: opaque,
    bubble_in_text: opaque,
    bubble_in_meta: opaque,
}

/// The one color `theme.json` neither lists nor changes: it follows the accent.
const NOT_IN_THEME_FILE: &str = "primary_fg";

/// Name in `theme.json` of the colors of a mode and style.
const fn theme_file_map(dark: bool, style: ThemeStyle) -> &'static str {
    match (style, dark) {
        (ThemeStyle::Classic, true) => "dark",
        (ThemeStyle::Classic, false) => "light",
        (ThemeStyle::Depth, true) => "depth_dark",
        (ThemeStyle::Depth, false) => "depth_light",
    }
}

pub const DARK_INK: Rgba = [15, 23, 42, u8::MAX];
pub const WHITE: Rgba = [u8::MAX; 4];

/// Channels multiplied by the alpha. The readability checks below are made on these, so a
/// translucent custom color counts as darker than it is written.
fn weighted([r, g, b, a]: Rgba) -> Rgb {
    let weigh = |v: u8| (f32::from(v) * f32::from(a) / 255.0).round() as u8;
    [weigh(r), weigh(g), weigh(b)]
}

fn contrast(a: Rgba, b: Rgba) -> f32 {
    tokens::contrast_ratio(weighted(a), weighted(b))
}

/// Whichever of two text colors reads better on `background`; the first one on a tie.
fn more_readable(first: Rgba, second: Rgba, background: Rgba) -> Rgba {
    if contrast(first, background) >= contrast(second, background) {
        first
    } else {
        second
    }
}

/// `share` of `color` over `background`, both opaque.
fn tint(color: Rgba, background: Rgba, share: f32) -> Rgba {
    let mix = |at: usize| (f32::from(color[at]) * share + f32::from(background[at]) * (1.0 - share)).round() as u8;
    [mix(0), mix(1), mix(2), u8::MAX]
}

/// A bubble color of the user for the dark mode. One color is stored for both modes, and a pale
/// one glares there and takes the pale links of that mode, so it gives way to a dark tone of its
/// hue, or to `built_in` when it is nearly grey.
fn bubble_in_the_dark(color: Rgba, built_in: Rgba, canvas: Rgba) -> Rgba {
    const PALE: f32 = 2.0;
    const NEARLY_GREY: u8 = 24;
    const DARK_ENOUGH: f32 = 12.0;
    let shown = blend_over(color, canvas);
    if contrast(shown, WHITE) >= PALE {
        return color;
    }
    let [r, g, b, _] = shown;
    let (least, most) = (r.min(g).min(b), r.max(g).max(b));
    let spread = most - least;
    if spread < NEARLY_GREY {
        return built_in;
    }
    let pure = |v: u8| (f32::from(v - least) / f32::from(spread) * 255.0).round() as u8;
    let hue = [pure(r), pure(g), pure(b), u8::MAX];
    // The strongest tone on which the time of a message still reads.
    let mut tones = [0.2, 0.17, 0.14, 0.11].map(|share| tint(hue, canvas, share)).into_iter();
    tones.find(|tone| contrast(*tone, WHITE) >= DARK_ENOUGH).unwrap_or(built_in)
}

fn takes_light_text(fill: Rgba) -> bool {
    more_readable(DARK_INK, WHITE, fill) == WHITE
}

fn blend_over(color: Rgba, background: Rgba) -> Rgba {
    if color[3] == u8::MAX {
        return color;
    }
    let a = f32::from(color[3]) / 255.0;
    let ([r, g, b], under) = (weighted(color), weighted(background));
    let mix = |over: u8, under: u8| (f32::from(over) * a + f32::from(under) * (1.0 - a)).round() as u8;
    [mix(r, under[0]), mix(g, under[1]), mix(b, under[2]), u8::MAX]
}

/// Read `#RRGGBB` or `#RRGGBBAA`.
pub fn parse_hex_color(s: &str) -> Option<Rgba> {
    let hex = s.trim().trim_start_matches('#');
    if !hex.is_ascii() || !matches!(hex.len(), 6 | 8) {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    let alpha = if hex.len() == 8 { channel(6)? } else { u8::MAX };
    Some([channel(0)?, channel(2)?, channel(4)?, alpha])
}

pub fn format_hex_color([r, g, b, a]: Rgba) -> String {
    if a == u8::MAX {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

impl<C: PaletteColor> ThemePalette<C> {
    /// Built-in palette of a mode in the classic style, without the user's changes.
    pub fn built_in(dark: bool) -> Self {
        Self::built_in_styled(dark, ThemeStyle::Classic)
    }

    /// Built-in palette of a mode and style, without the user's changes.
    pub fn built_in_styled(dark: bool, style: ThemeStyle) -> Self {
        ThemePalette::<Rgba>::from_tokens(dark, style, tokens::styled(dark, style)).convert()
    }

    pub(crate) fn stranger_fg(&self) -> C {
        C::from_rgba(if self.is_dark { [251, 146, 60, 255] } else { [180, 60, 10, 255] })
    }

    /// Palette for the row of the open conversation (`bg_selected` fill): secondary text steps up
    /// so it stays readable on the tint.
    pub fn on_selected_row(&self) -> Self {
        Self { text_secondary: self.text_on_selected_muted, text_muted: self.text_on_selected_muted, ..*self }
    }

    /// Palette for a hovered list row (`bg_hover` fill): secondary text steps up to
    /// `text_on_selected_muted` so it keeps WCAG AA contrast on the darker/lighter fill.
    pub fn on_hovered_row(&self) -> Self {
        Self {
            text_muted: self.text_on_selected_muted,
            ..*self
        }
    }

    /// Palette for widgets painted *inside* an outgoing bubble: every surface and text token is
    /// re-based on the bubble fill so links, statuses, chips and cards stay legible.
    pub fn on_outgoing_bubble(&self) -> Self {
        let fg = self.bubble_out_text;
        let meta = self.bubble_out_meta;
        if !self.is_out_dark {
            let shade = |a: u8| C::from_rgba([0, 0, 0, a]);
            // The accent and status colors of the dark mode are too pale for a light bubble.
            let ink = |color: C, dark: Rgb| if self.is_dark { C::from_rgba(opaque(dark)) } else { color };
            let accent = |color: C| if self.is_dark { fg } else { color };
            let light = &tokens::LIGHT;
            return Self {
                is_dark: false,
                bg_elevated: C::from_rgba([255, 255, 255, 190]),
                bg_hover: shade(18),
                bg_selected: shade(26),
                bg_input: C::from_rgba([255, 255, 255, 150]),
                bg_input_track: shade(18),
                border: shade(30),
                text_primary: fg,
                text_secondary: meta,
                text_muted: meta,
                text_on_selected_muted: meta,
                primary: accent(self.primary),
                primary_text: accent(self.primary_text),
                primary_hover: accent(self.primary_hover),
                primary_fg: if self.is_dark { self.bubble_out_bg } else { self.primary_fg },
                link_text: accent(self.link_text),
                danger_text: ink(self.danger_text, light.danger_text),
                warning: ink(self.warning, light.warning),
                warning_fg: ink(self.warning_fg, light.warning_fg),
                reaction_star: ink(self.reaction_star, light.reaction_star),
                code_bg: shade(14),
                ..*self
            };
        }
        let veil = |a: u8| C::from_rgba([255, 255, 255, a]);
        Self {
            is_dark: true,
            bg_elevated: veil(40),
            bg_hover: veil(60),
            bg_selected: veil(70),
            bg_input: veil(30),
            bg_input_track: veil(30),
            border: veil(90),
            text_primary: fg,
            text_secondary: meta,
            text_muted: meta,
            text_on_selected_muted: meta,
            primary: fg,
            primary_text: fg,
            primary_hover: fg,
            primary_fg: self.bubble_out_bg,
            link_text: fg,
            danger_text: C::from_rgba([255, 214, 214, 255]),
            warning: C::from_rgba([255, 230, 160, 255]),
            warning_fg: C::from_rgba([255, 230, 160, 255]),
            reaction_star: C::from_rgba([255, 230, 160, 255]),
            code_bg: C::from_rgba([0, 0, 0, 46]),
            ..*self
        }
    }
}

impl ThemePalette<Rgba> {
    pub fn dark() -> Self {
        Self::from_tokens(true, ThemeStyle::Classic, &tokens::DARK)
    }

    pub fn light() -> Self {
        Self::from_tokens(false, ThemeStyle::Classic, &tokens::LIGHT)
    }

    /// Accent variant of `accent` that reads as text (>= 4.5:1) on every main surface,
    /// mixing it toward white (dark mode) or black (light mode) until it does.
    fn readable_accent_text(&self, accent: Rgba) -> Rgba {
        let target = if self.is_dark { 255.0_f32 } else { 0.0_f32 };
        let surfaces = [self.bg_app, self.bg_sidebar, self.bg_chat_canvas, self.bg_hover, self.bg_selected];
        let [r, g, b] = weighted(accent);
        let mut candidate = opaque([r, g, b]);
        for step in 0..=20_u8 {
            let t = f32::from(step) / 20.0;
            let mix = |v: u8| (f32::from(v) + (target - f32::from(v)) * t).round().clamp(0.0, 255.0) as u8;
            candidate = opaque([mix(r), mix(g), mix(b)]);
            if surfaces.iter().all(|s| contrast(candidate, *s) >= 4.5) {
                break;
            }
        }
        candidate
    }

    /// The built-in palette of a mode and style with the changes from `theme.json` (#7).
    pub(crate) fn load_with_custom_override(dark: bool, style: ThemeStyle) -> Self {
        let mut base = Self::built_in_styled(dark, style);
        if let Ok(raw) = std::fs::read_to_string("theme.json") {
            base.apply_json_overrides(&raw, style);
        }
        base
    }

    /// Apply any `#RRGGBB` color overrides from a JSON string (`theme.json`) (#7). Colors outside
    /// the maps, as in files older than the styles, belong to the classic style alone.
    pub fn apply_json_overrides(&mut self, json_text: &str, style: ThemeStyle) {
        let Ok(val) = serde_json::from_str::<serde_json::Value>(json_text) else {
            return;
        };
        let sub = val.get(theme_file_map(self.is_dark, style));
        let Some(sub) = sub.or_else(|| (style == ThemeStyle::Classic).then_some(&val)) else {
            return;
        };
        for (key, target) in self.named() {
            if key == NOT_IN_THEME_FILE {
                continue;
            }
            if let Some(c) = sub.get(key).and_then(|v| v.as_str()).and_then(parse_hex_color) {
                *target = c;
            }
        }
        // A bubble without a border of its own has none, whatever its color.
        if sub.get("bubble_in_border").is_none() {
            self.bubble_in_border = self.bubble_in_bg;
        }
        self.is_out_dark = takes_light_text(blend_over(self.bubble_out_bg, self.bg_chat_canvas));
    }

    /// Export a sample `theme.json` with the token maps of every mode and style (#7).
    pub fn export_template(path: &str) -> std::io::Result<()> {
        let to_map = |mut p: Self| -> serde_json::Map<String, serde_json::Value> {
            let colors = p.named().into_iter().filter(|(key, _)| *key != NOT_IN_THEME_FILE);
            colors.map(|(key, color)| (key.to_owned(), format_hex_color(*color).into())).collect()
        };
        let comment = "1807zalo custom theme file (#7). Edit hex colors (#RRGGBB) under dark/light, or depth_dark/depth_light for the depth style, and reload in Settings.";
        let mut doc = serde_json::json!({ "_comment": comment });
        for style in ThemeStyle::ALL {
            for dark in [true, false] {
                doc[theme_file_map(dark, style)] = to_map(Self::built_in_styled(dark, style)).into();
            }
        }
        let text = serde_json::to_string_pretty(&doc).unwrap_or_default();
        std::fs::write(path, text)
    }

    /// Apply custom color overrides (primary, accent, outbound/inbound bubble backgrounds) (#7, R2).
    pub fn apply_custom_colors(
        &mut self,
        primary_hex: Option<&str>,
        accent_hex: Option<&str>,
        bubble_out_hex: Option<&str>,
        bubble_in_hex: Option<&str>,
    ) {
        let color = |hex: Option<&str>| hex.and_then(parse_hex_color).filter(|c| c[3] > 0);
        if let Some(c) = color(primary_hex) {
            let effective = blend_over(c, self.bg_app);
            let [r, g, b] = weighted(c).map(|v| v.saturating_add(25));
            self.primary = c;
            self.bg_selected = tint(effective, self.bg_elevated, if self.is_dark { 0.27 } else { 0.17 });
            self.primary_text = self.readable_accent_text(effective);
            self.primary_hover = [r, g, b, c[3]];
            self.primary_fg = more_readable(WHITE, DARK_INK, effective);
        }
        if let Some(c) = color(accent_hex) {
            self.accent_online = c;
        }
        let bubble = |hex, built_in| {
            let own = color(hex)?;
            Some(if self.is_dark { bubble_in_the_dark(own, built_in, self.bg_chat_canvas) } else { own })
        };
        let (bubble_out, bubble_in) = (bubble(bubble_out_hex, self.bubble_out_bg), bubble(bubble_in_hex, self.bubble_in_bg));
        if let Some(c) = bubble_out {
            let effective = blend_over(c, self.bg_chat_canvas);
            self.bubble_out_bg = c;
            self.is_out_dark = takes_light_text(effective);
            self.bubble_out_text = more_readable(DARK_INK, opaque([235, 240, 246]), effective);
            self.bubble_out_meta = more_readable(opaque([67, 88, 117]), opaque([157, 178, 204]), effective);
            self.bubble_out_read = more_readable(opaque([0, 85, 204]), self.bubble_out_read, effective);
        }
        if let Some(c) = bubble_in {
            let effective = blend_over(c, self.bg_chat_canvas);
            self.bubble_in_bg = c;
            self.bubble_in_border = c;
            self.bubble_in_text = more_readable(DARK_INK, opaque([230, 233, 238]), effective);
            self.bubble_in_meta = more_readable(opaque([92, 100, 112]), opaque([150, 159, 174]), effective);
        }
    }

    /// Contrast ratios of the text/surface pairs the macOS-style palette promises to keep at
    /// WCAG 2.1 AA (>= 4.5:1), for the regression suite.
    pub fn built_in_text_contrasts(dark: bool, style: ThemeStyle) -> Vec<(&'static str, f32)> {
        let p = Self::built_in_styled(dark, style);
        let row = p.on_selected_row();
        vec![
            ("text_primary/bg_app", contrast(p.text_primary, p.bg_app)),
            ("text_muted/bg_app", contrast(p.text_muted, p.bg_app)),
            ("text_muted/bg_sidebar", contrast(p.text_muted, p.bg_sidebar)),
            ("text_muted/bg_chat_canvas", contrast(p.text_muted, p.bg_chat_canvas)),
            ("bubble_out_text/bubble_out_bg", contrast(p.bubble_out_text, p.bubble_out_bg)),
            ("bubble_out_meta/bubble_out_bg", contrast(p.bubble_out_meta, p.bubble_out_bg)),
            ("bubble_in_text/bubble_in_bg", contrast(p.bubble_in_text, p.bubble_in_bg)),
            ("bubble_in_meta/bubble_in_bg", contrast(p.bubble_in_meta, p.bubble_in_bg)),
            ("selected_row_text/selected_row_bg", contrast(row.text_primary, row.bg_selected)),
            ("primary_fg/primary", contrast(p.primary_fg, p.primary)),
            ("primary_text/bg_chat_canvas", contrast(p.primary_text, p.bg_chat_canvas)),
            ("primary_text/bg_selected", contrast(p.primary_text, p.bg_selected)),
            ("text_on_selected_muted/bg_selected", contrast(p.text_on_selected_muted, p.bg_selected)),
            ("hovered_row_muted/bg_hover", contrast(p.on_hovered_row().text_muted, p.bg_hover)),
        ]
    }
}
