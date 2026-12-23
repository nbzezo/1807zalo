use super::*;

// ---------------------------------------------------------------------------
// Semantic Design System Tokens (UI/UX Pro Max — Minimalism & Swiss Style)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub(super) struct ThemePalette {
    pub(super) is_dark: bool,
    pub(super) bg_app: Color32,
    pub(super) bg_sidebar: Color32,
    pub(super) bg_chat_canvas: Color32,
    pub(super) bg_elevated: Color32,
    pub(super) bg_hover: Color32,
    pub(super) bg_selected: Color32,
    pub(super) bg_input: Color32,
    pub(super) bg_input_track: Color32,
    pub(super) bg_popover: Color32,
    pub(super) scrim: Color32,
    pub(super) border: Color32,
    pub(super) text_primary: Color32,
    pub(super) text_secondary: Color32,
    pub(super) text_muted: Color32,
    pub(super) text_on_selected_muted: Color32,
    pub(super) primary: Color32,
    pub(super) primary_text: Color32,
    pub(super) primary_hover: Color32,
    pub(super) accent_online: Color32,
    pub(super) danger: Color32,
    pub(super) danger_text: Color32,
    pub(super) warning: Color32,
    pub(super) warning_bg: Color32,
    pub(super) warning_border: Color32,
    pub(super) warning_fg: Color32,
    pub(super) success: Color32,
    pub(super) reaction_star: Color32,
    pub(super) code_bg: Color32,
    pub(super) link_text: Color32,
    pub(super) primary_fg: Color32,
    pub(super) bubble_out_bg: Color32,
    pub(super) bubble_out_text: Color32,
    pub(super) bubble_out_meta: Color32,
    pub(super) bubble_in_bg: Color32,
    pub(super) bubble_in_border: Color32,
    pub(super) bubble_in_text: Color32,
    pub(super) bubble_in_meta: Color32,
}

/// egui temp-memory key holding the live width of the left navigation column, so popovers
/// anchored to it (account menu, sync center) open just right of it at every breakpoint.
pub(super) const LEFT_NAV_WIDTH_KEY: &str = "left_nav_width";

/// X position for popovers that open beside the left navigation column.
pub(super) fn nav_popover_x(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(Id::unique(LEFT_NAV_WIDTH_KEY)))
        .unwrap_or(62.0)
        + 6.0
}

/// Write the sample `theme.json` (both modes, every overridable key) to `path`.
pub fn export_theme_template(path: &str) -> std::io::Result<()> {
    ThemePalette::export_template(path)
}

/// Contrast ratios of the text/surface pairs the macOS-style palette promises to keep at
/// WCAG 2.1 AA (>= 4.5:1), for the regression suite.
pub fn palette_text_contrasts(dark: bool) -> Vec<(&'static str, f32)> {
    let p = if dark { ThemePalette::dark() } else { ThemePalette::light() };
    let row = p.on_selected_row();
    vec![
        ("text_primary/bg_app", contrast_ratio(p.text_primary, p.bg_app)),
        ("text_muted/bg_app", contrast_ratio(p.text_muted, p.bg_app)),
        ("text_muted/bg_sidebar", contrast_ratio(p.text_muted, p.bg_sidebar)),
        ("text_muted/bg_chat_canvas", contrast_ratio(p.text_muted, p.bg_chat_canvas)),
        ("bubble_out_text/bubble_out_bg", contrast_ratio(p.bubble_out_text, p.bubble_out_bg)),
        ("bubble_out_meta/bubble_out_bg", contrast_ratio(p.bubble_out_meta, p.bubble_out_bg)),
        ("bubble_in_text/bubble_in_bg", contrast_ratio(p.bubble_in_text, p.bubble_in_bg)),
        ("bubble_in_meta/bubble_in_bg", contrast_ratio(p.bubble_in_meta, p.bubble_in_bg)),
        ("selected_row_text/selected_row_bg", contrast_ratio(row.text_primary, row.bg_selected)),
        ("primary_fg/primary", contrast_ratio(p.primary_fg, p.primary)),
        ("primary_text/bg_chat_canvas", contrast_ratio(p.primary_text, p.bg_chat_canvas)),
        ("primary_text/bg_selected", contrast_ratio(p.primary_text, p.bg_selected)),
        ("text_on_selected_muted/bg_selected", contrast_ratio(p.text_on_selected_muted, p.bg_selected)),
        ("hovered_row_muted/bg_hover", contrast_ratio(p.on_hovered_row().text_muted, p.bg_hover)),
    ]
}

pub(crate) fn contrast_ratio(c1: Color32, c2: Color32) -> f32 {
    super::tokens::contrast_ratio([c1.r(), c1.g(), c1.b()], [c2.r(), c2.g(), c2.b()])
}

impl ThemePalette {
    /// Soft elevation under a chat bubble, so bubbles read as layered on the canvas.
    /// Outgoing bubbles cast an accent-tinted shadow; incoming ones a neutral one.
    pub(super) fn bubble_shadow(&self, outgoing: bool) -> egui::epaint::Shadow {
        let color = match (self.is_dark, outgoing) {
            (true, _) => Color32::from_black_alpha(90),
            (false, true) => self.bubble_out_bg.gamma_multiply(0.22),
            (false, false) => Color32::from_black_alpha(20),
        };
        egui::epaint::Shadow {
            offset: [0, 1],
            blur: if self.is_dark { 4 } else { 6 },
            spread: 0,
            color,
        }
    }

    pub(super) fn soft_tint(&self, accent: Color32) -> Color32 {
        accent.gamma_multiply(if self.is_dark { 0.14 } else { 0.08 })
    }

    pub(super) fn soft_stroke(&self, accent: Color32) -> Color32 {
        accent.gamma_multiply(if self.is_dark { 0.42 } else { 0.30 })
    }

    pub(super) fn stranger_fg(&self) -> Color32 {
        if self.is_dark {
            Color32::from_rgb(251, 146, 60)
        } else {
            Color32::from_rgb(180, 60, 10)
        }
    }

    pub(super) fn dark() -> Self {
        Self::from_tokens(true, &super::tokens::DARK)
    }

    pub(super) fn light() -> Self {
        Self::from_tokens(false, &super::tokens::LIGHT)
    }

    /// Build a palette from built-in tokens (`gui::tokens`), the single source of RGB values.
    fn from_tokens(is_dark: bool, t: &super::tokens::PaletteTokens) -> Self {
        let c = |rgb: super::tokens::Rgb| Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        Self {
            is_dark,
            bg_app: c(t.bg_app),
            bg_sidebar: c(t.bg_sidebar),
            bg_chat_canvas: c(t.bg_chat_canvas),
            bg_elevated: c(t.bg_elevated),
            bg_hover: c(t.bg_hover),
            bg_selected: c(t.bg_selected),
            bg_input: c(t.bg_input),
            bg_input_track: c(t.bg_input_track),
            bg_popover: c(t.bg_popover),
            scrim: rgba(t.scrim),
            border: c(t.border),
            text_primary: c(t.text_primary),
            text_secondary: c(t.text_secondary),
            text_muted: c(t.text_muted),
            text_on_selected_muted: c(t.text_on_selected_muted),
            primary: c(t.primary),
            primary_text: c(t.primary_text),
            primary_hover: c(t.primary_hover),
            accent_online: c(t.accent_online),
            danger: c(t.danger),
            danger_text: c(t.danger_text),
            warning: c(t.warning),
            warning_bg: c(t.warning_bg),
            warning_border: c(t.warning_border),
            warning_fg: c(t.warning_fg),
            success: c(t.success),
            reaction_star: c(t.reaction_star),
            code_bg: c(t.code_bg),
            link_text: c(t.link_text),
            primary_fg: c(t.primary_fg),
            bubble_out_bg: c(t.bubble_out_bg),
            bubble_out_text: c(t.bubble_out_text),
            bubble_out_meta: c(t.bubble_out_meta),
            bubble_in_bg: c(t.bubble_in_bg),
            bubble_in_border: c(t.bubble_in_border),
            bubble_in_text: c(t.bubble_in_text),
            bubble_in_meta: c(t.bubble_in_meta),
        }
    }

    /// Palette for a list row drawn as a macOS-style selection (solid accent fill): text and
    /// accents turn into the accent's foreground so they stay readable on the fill.
    pub(super) fn on_selected_row(&self) -> Self {
        let fg = self.primary_fg;
        Self {
            bg_selected: self.primary,
            text_primary: fg,
            text_secondary: fg,
            text_muted: fg,
            text_on_selected_muted: fg,
            primary: fg,
            primary_text: fg,
            primary_hover: fg,
            primary_fg: self.primary,
            ..*self
        }
    }

    /// Palette for a hovered list row (`bg_hover` fill): secondary text steps up to
    /// `text_on_selected_muted` so it keeps WCAG AA contrast on the darker/lighter fill.
    pub(super) fn on_hovered_row(&self) -> Self {
        Self {
            text_muted: self.text_on_selected_muted,
            ..*self
        }
    }

    /// Secondary-text color for a list row, picking the highlighted variant when the row is
    /// selected (`bg_selected` fill) or hovered.
    pub(super) fn row_muted(&self, highlighted: bool) -> Color32 {
        if highlighted {
            self.text_on_selected_muted
        } else {
            self.text_muted
        }
    }

    /// Accent variant of `accent` that reads as text (>= 4.5:1) on every main surface,
    /// mixing it toward white (dark mode) or black (light mode) until it does.
    fn readable_accent_text(&self, accent: Color32) -> Color32 {
        let target = if self.is_dark { 255.0_f32 } else { 0.0_f32 };
        let surfaces = [self.bg_app, self.bg_sidebar, self.bg_chat_canvas, self.bg_hover, self.bg_selected];
        let mut candidate = Color32::from_rgb(accent.r(), accent.g(), accent.b());
        for step in 0..=20_u8 {
            let t = f32::from(step) / 20.0;
            let mix = |v: u8| (f32::from(v) + (target - f32::from(v)) * t).round().clamp(0.0, 255.0) as u8;
            candidate = Color32::from_rgb(mix(accent.r()), mix(accent.g()), mix(accent.b()));
            if surfaces.iter().all(|s| contrast_ratio(candidate, *s) >= 4.5) {
                break;
            }
        }
        candidate
    }

    /// Palette for widgets painted *inside* a solid outgoing bubble: every surface and text
    /// token is re-based on the bubble fill so links, statuses, chips and cards stay legible.
    pub(super) fn on_outgoing_bubble(&self) -> Self {
        let fg = self.bubble_out_text;
        let meta = self.bubble_out_meta;
        let veil = |a: u8| Color32::from_rgba_unmultiplied(255, 255, 255, a);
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
            danger_text: Color32::from_rgb(255, 214, 214),
            warning: Color32::from_rgb(255, 230, 160),
            reaction_star: Color32::from_rgb(255, 230, 160),
            code_bg: Color32::from_black_alpha(46),
            ..*self
        }
    }

    pub(super) fn apply_to_ctx_with_anim(
        &self,
        ctx: &egui::Context,
        animations_enabled: bool,
        animation_speed: f32,
    ) {
        let target_theme = if self.is_dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        let mut style = (*ctx.style_of(target_theme)).clone();
        let mut visuals = if self.is_dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.dark_mode = self.is_dark;

        visuals.panel_fill = self.bg_app;
        visuals.window_fill = self.bg_elevated;
        visuals.extreme_bg_color = self.bg_input;
        visuals.faint_bg_color = self.bg_hover;
        visuals.override_text_color = Some(self.text_primary);
        visuals.widgets.noninteractive.weak_bg_fill = self.bg_app;
        visuals.selection.bg_fill = self.bg_selected;
        visuals.selection.stroke = Stroke::new(1.5_f32, self.primary);

        let r = CornerRadius::same(8);
        // The outline counts as button size, so a wider state would resize the button.
        visuals.widgets.noninteractive.bg_fill = self.bg_app;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, self.border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, self.text_primary);
        visuals.widgets.noninteractive.corner_radius = r;

        visuals.widgets.inactive.bg_fill = self.bg_elevated;
        visuals.widgets.inactive.weak_bg_fill = self.bg_elevated;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, self.border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, self.text_primary);
        visuals.widgets.inactive.corner_radius = r;

        visuals.widgets.hovered.bg_fill = self.bg_hover;
        visuals.widgets.hovered.weak_bg_fill = self.bg_hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, self.primary);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.2_f32, self.text_primary);
        visuals.widgets.hovered.corner_radius = r;

        visuals.widgets.active.bg_fill = self.bg_selected;
        visuals.widgets.active.weak_bg_fill = self.bg_selected;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, self.primary);
        visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, self.text_primary);
        visuals.widgets.active.corner_radius = r;

        visuals.widgets.open.bg_fill = self.bg_hover;
        visuals.widgets.open.weak_bg_fill = self.bg_hover;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, self.primary);
        visuals.widgets.open.fg_stroke = Stroke::new(1.2_f32, self.text_primary);
        visuals.widgets.open.corner_radius = r;

        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.window_stroke = Stroke::new(1.0_f32, self.border);
        visuals.popup_shadow = egui::epaint::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(if self.is_dark { 130 } else { 32 }),
        };

        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 6.0);
        style.spacing.scroll = egui::style::ScrollStyle::solid();
        style.spacing.scroll.bar_width = 6.0;
        // The chat list anchors rows to the stored offset; springing past the edge moves it.
        style.spacing.scroll.kinetic.rubber_band = false;
        style.spacing.scroll.fade.strength = 0.0;
        style.animation_time = if animations_enabled {
            (0.12 / animation_speed.clamp(0.5, 2.0)).clamp(0.03, 0.35)
        } else {
            0.0
        };
        style.text_styles.insert(egui::TextStyle::Body, role_font(TextRole::Body));
        style.text_styles.insert(egui::TextStyle::Button, role_font(TextRole::Body));
        style.text_styles.insert(egui::TextStyle::Small, role_font(TextRole::Caption));
        style.text_styles.insert(egui::TextStyle::Heading, role_font(TextRole::Heading));
        style.text_styles.insert(egui::TextStyle::Monospace, role_font(TextRole::Mono));
        style.visuals = visuals;

        // Bind active egui::Theme, style slot, and current style so OS theme/persistence
        // never reverts widgets (Buttons, TextEdits) back to default Light visuals.
        ctx.set_theme(target_theme);
        ctx.set_style_of(target_theme, style.clone());
        ctx.set_global_style(style);
    }

    /// Load either the built-in dark/light palette or apply custom overrides from `theme.json` (#7).
    pub(super) fn load_with_custom_override(dark_mode: bool) -> Self {
        let mut base = if dark_mode {
            Self::dark()
        } else {
            Self::light()
        };
        if let Ok(raw) = std::fs::read_to_string("theme.json") {
            base.apply_json_overrides(&raw);
        }
        base
    }

    /// Apply any `#RRGGBB` color overrides from a JSON string (`theme.json`) (#7).
    pub(super) fn apply_json_overrides(&mut self, json_text: &str) {
        let Ok(val) = serde_json::from_str::<serde_json::Value>(json_text) else {
            return;
        };
        let sub = if self.is_dark {
            val.get("dark").unwrap_or(&val)
        } else {
            val.get("light").unwrap_or(&val)
        };
        for (key, target) in [
            ("bg_app", &mut self.bg_app),
            ("bg_sidebar", &mut self.bg_sidebar),
            ("bg_chat_canvas", &mut self.bg_chat_canvas),
            ("bg_elevated", &mut self.bg_elevated),
            ("bg_hover", &mut self.bg_hover),
            ("bg_selected", &mut self.bg_selected),
            ("bg_input", &mut self.bg_input),
            ("bg_input_track", &mut self.bg_input_track),
            ("bg_popover", &mut self.bg_popover),
            ("scrim", &mut self.scrim),
            ("border", &mut self.border),
            ("text_primary", &mut self.text_primary),
            ("text_secondary", &mut self.text_secondary),
            ("text_muted", &mut self.text_muted),
            ("text_on_selected_muted", &mut self.text_on_selected_muted),
            ("primary", &mut self.primary),
            ("primary_text", &mut self.primary_text),
            ("primary_hover", &mut self.primary_hover),
            ("accent_online", &mut self.accent_online),
            ("danger", &mut self.danger),
            ("danger_text", &mut self.danger_text),
            ("warning", &mut self.warning),
            ("warning_bg", &mut self.warning_bg),
            ("warning_border", &mut self.warning_border),
            ("warning_fg", &mut self.warning_fg),
            ("success", &mut self.success),
            ("reaction_star", &mut self.reaction_star),
            ("code_bg", &mut self.code_bg),
            ("link_text", &mut self.link_text),
            ("bubble_out_bg", &mut self.bubble_out_bg),
            ("bubble_out_text", &mut self.bubble_out_text),
            ("bubble_out_meta", &mut self.bubble_out_meta),
            ("bubble_in_bg", &mut self.bubble_in_bg),
            ("bubble_in_border", &mut self.bubble_in_border),
            ("bubble_in_text", &mut self.bubble_in_text),
            ("bubble_in_meta", &mut self.bubble_in_meta),
        ] {
            if let Some(hex) = sub.get(key).and_then(|v| v.as_str()) {
                if let Some(c) = parse_hex_color(hex) {
                    *target = c;
                }
            }
        }
    }

    /// Export a sample `theme.json` containing both `dark` and `light` token maps (#7).
    pub(super) fn export_template(path: &str) -> std::io::Result<()> {
        let d = Self::dark();
        let l = Self::light();
        let to_map = |p: &Self| {
            serde_json::json!({
                "bg_app": format_hex_color(p.bg_app),
                "bg_sidebar": format_hex_color(p.bg_sidebar),
                "bg_chat_canvas": format_hex_color(p.bg_chat_canvas),
                "bg_elevated": format_hex_color(p.bg_elevated),
                "bg_hover": format_hex_color(p.bg_hover),
                "bg_selected": format_hex_color(p.bg_selected),
                "bg_input": format_hex_color(p.bg_input),
                "bg_input_track": format_hex_color(p.bg_input_track),
                "bg_popover": format_hex_color(p.bg_popover),
                "scrim": format_hex_color(p.scrim),
                "border": format_hex_color(p.border),
                "text_primary": format_hex_color(p.text_primary),
                "text_secondary": format_hex_color(p.text_secondary),
                "text_muted": format_hex_color(p.text_muted),
                "text_on_selected_muted": format_hex_color(p.text_on_selected_muted),
                "primary": format_hex_color(p.primary),
                "primary_text": format_hex_color(p.primary_text),
                "primary_hover": format_hex_color(p.primary_hover),
                "accent_online": format_hex_color(p.accent_online),
                "danger": format_hex_color(p.danger),
                "danger_text": format_hex_color(p.danger_text),
                "warning": format_hex_color(p.warning),
                "warning_bg": format_hex_color(p.warning_bg),
                "warning_border": format_hex_color(p.warning_border),
                "warning_fg": format_hex_color(p.warning_fg),
                "success": format_hex_color(p.success),
                "reaction_star": format_hex_color(p.reaction_star),
                "code_bg": format_hex_color(p.code_bg),
                "link_text": format_hex_color(p.link_text),
                "bubble_out_bg": format_hex_color(p.bubble_out_bg),
                "bubble_out_text": format_hex_color(p.bubble_out_text),
                "bubble_out_meta": format_hex_color(p.bubble_out_meta),
                "bubble_in_bg": format_hex_color(p.bubble_in_bg),
                "bubble_in_border": format_hex_color(p.bubble_in_border),
                "bubble_in_text": format_hex_color(p.bubble_in_text),
                "bubble_in_meta": format_hex_color(p.bubble_in_meta),
            })
        };
        let doc = serde_json::json!({
            "_comment": "1807zalo custom theme file (#7). Edit hex colors (#RRGGBB) under dark/light and reload in Settings.",
            "dark": to_map(&d),
            "light": to_map(&l),
        });
        let text = serde_json::to_string_pretty(&doc).unwrap_or_default();
        std::fs::write(path, text)
    }

    /// Apply custom color overrides (primary, accent, outbound/inbound bubble backgrounds) (#7, R2).
    pub(super) fn apply_custom_colors(
        &mut self,
        primary_hex: Option<&str>,
        accent_hex: Option<&str>,
        bubble_out_hex: Option<&str>,
        bubble_in_hex: Option<&str>,
    ) {
        let blend_over = |fg: Color32, bg: Color32| -> Color32 {
            if fg.a() == u8::MAX {
                return fg;
            }
            let a = fg.a() as f32 / 255.0;
            let mix = |f: u8, b: u8| -> u8 {
                ((f as f32 * a) + (b as f32 * (1.0 - a))).round().clamp(0.0, 255.0) as u8
            };
            Color32::from_rgb(mix(fg.r(), bg.r()), mix(fg.g(), bg.g()), mix(fg.b(), bg.b()))
        };

        if let Some(hex) = primary_hex {
            if let Some(c) = parse_hex_color(hex).filter(|c| c.a() > 0) {
                let effective = blend_over(c, self.bg_app);
                self.primary = c;
                self.primary_text = self.readable_accent_text(effective);
                self.primary_hover = Color32::from_rgba_unmultiplied(
                    c.r().saturating_add(25),
                    c.g().saturating_add(25),
                    c.b().saturating_add(25),
                    c.a(),
                );
                self.primary_fg = if contrast_ratio(Color32::WHITE, effective)
                    >= contrast_ratio(Color32::from_rgb(15, 23, 42), effective)
                {
                    Color32::WHITE
                } else {
                    Color32::from_rgb(15, 23, 42)
                };
            }
        }
        if let Some(hex) = accent_hex {
            if let Some(c) = parse_hex_color(hex).filter(|c| c.a() > 0) {
                self.accent_online = c;
            }
        }
        if let Some(hex) = bubble_out_hex {
            if let Some(c) = parse_hex_color(hex).filter(|c| c.a() > 0) {
                let effective = blend_over(c, self.bg_chat_canvas);
                self.bubble_out_bg = c;
                let dark_text = Color32::from_rgb(15, 23, 42);
                let light_text = Color32::from_rgb(235, 240, 246);
                self.bubble_out_text =
                    if contrast_ratio(dark_text, effective) >= contrast_ratio(light_text, effective)
                    {
                        dark_text
                    } else {
                        light_text
                    };

                let dark_meta = Color32::from_rgb(67, 88, 117);
                let light_meta = Color32::from_rgb(157, 178, 204);
                self.bubble_out_meta =
                    if contrast_ratio(dark_meta, effective) >= contrast_ratio(light_meta, effective)
                    {
                        dark_meta
                    } else {
                        light_meta
                    };
            }
        }
        if let Some(hex) = bubble_in_hex {
            if let Some(c) = parse_hex_color(hex).filter(|c| c.a() > 0) {
                let effective = blend_over(c, self.bg_chat_canvas);
                self.bubble_in_bg = c;
                let dark_text = Color32::from_rgb(15, 23, 42);
                let light_text = Color32::from_rgb(230, 233, 238);
                self.bubble_in_text =
                    if contrast_ratio(dark_text, effective) >= contrast_ratio(light_text, effective)
                    {
                        dark_text
                    } else {
                        light_text
                    };

                let dark_meta = Color32::from_rgb(92, 100, 112);
                let light_meta = Color32::from_rgb(150, 159, 174);
                self.bubble_in_meta =
                    if contrast_ratio(dark_meta, effective) >= contrast_ratio(light_meta, effective)
                    {
                        dark_meta
                    } else {
                        light_meta
                    };
            }
        }
    }
}

/// Animate a scalar `0.0..=1.0` smoothly when animations are enabled, or jump immediately when disabled.
pub(super) fn animate_value_scaled(
    ctx: &egui::Context,
    id: egui::Id,
    target: f32,
    base_secs: f32,
    animations_enabled: bool,
    animation_speed: f32,
) -> f32 {
    if !animations_enabled {
        ctx.animate_value_with_time(id, target, 0.0)
    } else {
        let speed = if animation_speed.is_finite() {
            animation_speed.clamp(0.5, 2.0)
        } else {
            1.0
        };
        let duration = (base_secs / speed).clamp(0.02, 0.45);
        ctx.animate_value_with_time(id, target, duration)
    }
}

/// Animate a boolean transition (`0.0` / `1.0`) respecting user animation settings.
pub(super) fn animate_bool_scaled(
    ctx: &egui::Context,
    id: egui::Id,
    value: bool,
    base_secs: f32,
    animations_enabled: bool,
    animation_speed: f32,
) -> f32 {
    animate_value_scaled(
        ctx,
        id,
        if value { 1.0 } else { 0.0 },
        base_secs,
        animations_enabled,
        animation_speed,
    )
}

/// Keeps a frame's outline from changing its layout.
///
/// egui counts the stroke width as part of a frame's padding. The app's margins were chosen
/// with the outline drawn over the padding, so this takes the stroke back out of the inner
/// margin. Call it last, after `stroke` and `inner_margin`.
pub(super) trait FrameStrokeExt {
    fn stroke_inside(self) -> Self;
}

impl FrameStrokeExt for egui::Frame {
    fn stroke_inside(mut self) -> Self {
        self.inner_margin -= self.stroke.width.round() as i8;
        self
    }
}

/// Frame of a text field that draws no box of its own.
pub(super) const fn plain_text_frame(margin: Margin) -> egui::Frame {
    egui::Frame { inner_margin: margin, ..egui::Frame::NONE }
}

/// Outline of a button that shows none. The transparent point keeps the button as large as an
/// outlined one, because egui counts the outline as part of the button.
pub(super) const NO_BUTTON_OUTLINE: Stroke = Stroke { width: 1.0, color: Color32::TRANSPARENT };

/// [`plain_text_frame`] with egui's usual text field margin.
pub(super) const PLAIN_TEXT_FRAME: egui::Frame = plain_text_frame(Margin::symmetric(4, 2));

/// Shared styled `egui::Frame` wrapper for standard text inputs (`Radius-Ladder` 8px).
pub(super) fn styled_input_frame(pal: &ThemePalette, focused: bool) -> egui::Frame {
    egui::Frame::new()
        .fill(pal.bg_input)
        .stroke(Stroke::new(
            if focused { 1.4_f32 } else { 1.0_f32 },
            if focused { pal.primary } else { pal.border },
        ))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 6))
        .stroke_inside()
}

/// Font family identifier for SemiBold headings/labels (backed by `BeVietnamPro-SemiBold.ttf`).
pub(super) fn font_family_semibold() -> egui::FontFamily {
    egui::FontFamily::Name("semibold".into())
}

/// Screen-reader naming for responses (PR-11).
pub(super) trait ResponseA11yExt: Sized {
    /// Give the widget an accessible name unless egui already set one (text buttons and
    /// labels name themselves); click-sensing custom widgets also get the Button role.
    fn named(self, name: &str) -> Self;
    /// Tooltip that doubles as the accessible name, for icon-only buttons.
    fn on_hover_text_named(self, text: impl Into<String>) -> Self;
}

impl ResponseA11yExt for egui::Response {
    fn named(self, name: &str) -> Self {
        use egui::accesskit::Role;
        let missing = self.ctx.accesskit_node_builder(self.id, |builder| {
            let unnamed = builder.label().is_none_or(str::is_empty);
            let typed = !matches!(builder.role(), Role::Unknown | Role::Button);
            if unnamed && typed {
                builder.set_label(name);
            }
            unnamed && !typed
        });
        if missing == Some(true) {
            let typ = if self.sense.senses_click() {
                egui::Role::Button
            } else {
                egui::Role::Label
            };
            let enabled = self.enabled();
            self.widget_info(|| egui::WidgetInfo::labeled(typ, enabled, name));
        }
        self
    }

    fn on_hover_text_named(self, text: impl Into<String>) -> Self {
        let text = text.into();
        self.named(&text).on_hover_text(text)
    }
}

/// Checkbox whose empty box keeps a visible outline. Menus drop the default stroke, which
/// leaves an unchecked box the same colour as the popup behind it.
pub(super) fn outlined_checkbox(
    ui: &mut egui::Ui,
    checked: &mut bool,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    ui.scope(|ui| {
        let stroke = Stroke::new(1.5_f32, ui.visuals().text_color().gamma_multiply(0.6));
        let widgets = &mut ui.visuals_mut().widgets;
        for state in [&mut widgets.inactive, &mut widgets.hovered] {
            state.bg_stroke = stroke;
            state.corner_radius = CornerRadius::same(4);
        }
        widgets.active.corner_radius = CornerRadius::same(4);
        ui.checkbox(checked, text)
    })
    .inner
}

/// Checkbox that paints `checked` as given and never flips it: the caller decides what a click
/// means. Used where the new value may only be shown once it is stored.
pub(super) fn committed_checkbox(ui: &mut egui::Ui, checked: bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    let text: egui::WidgetText = text.into();
    let icon_width = ui.spacing().icon_width;
    let icon_spacing = ui.spacing().icon_spacing;
    let wrap_width = ui.available_width() - icon_width - icon_spacing;
    let galley = text.into_galley(ui, None, wrap_width, egui::TextStyle::Button);
    let mut desired = egui::vec2(icon_width + icon_spacing, 0.0) + galley.size();
    desired = desired.max(ui.spacing().interact_size);
    desired.y = desired.y.max(icon_width);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), checked, galley.text())
    });
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        let (small, big) = ui.spacing().icon_rectangles(rect);
        ui.painter().add(egui::epaint::RectShape::new(
            big.expand(visuals.expansion),
            visuals.corner_radius,
            visuals.bg_fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        ));
        if checked {
            ui.painter().add(egui::Shape::line(
                vec![
                    egui::pos2(small.left(), small.center().y),
                    egui::pos2(small.center().x, small.bottom()),
                    egui::pos2(small.right(), small.top()),
                ],
                visuals.fg_stroke,
            ));
        }
        let text_pos = egui::pos2(rect.min.x + icon_width + icon_spacing, rect.center().y - 0.5 * galley.size().y);
        ui.painter().galley(text_pos, galley, visuals.text_color());
    }
    response
}

/// Pointer-target sizing for small controls (PR-12).
pub(super) trait HitTargetExt: Sized {
    /// Widen the clickable area to `MIN_HIT_TARGET` without changing what is painted.
    fn widen_hit(self, ui: &egui::Ui) -> Self;
}

impl HitTargetExt for egui::Response {
    fn widen_hit(self, ui: &egui::Ui) -> Self {
        let hit = super::responsive::min_hit_rect(self.rect);
        if hit == self.rect || !self.sense.senses_click() {
            return self;
        }
        let extra = ui.interact(hit, self.id.with("min_hit_target"), Sense::click());
        if extra.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        self | extra
    }
}

/// Mark `id` as a live region so screen readers announce `text` when it appears or changes;
/// `urgent` interrupts (errors), otherwise it waits for a pause.
pub(super) fn announce_live(ctx: &egui::Context, id: Id, text: &str, urgent: bool) {
    use egui::accesskit::{Live, Role};
    ctx.accesskit_node_builder(id, |builder| {
        builder.set_role(if urgent { Role::Alert } else { Role::Status });
        builder.set_live(if urgent { Live::Assertive } else { Live::Polite });
        builder.set_label(text.to_string());
    });
}

/// Opaque color from a `tokens` RGB triple.
pub(super) fn rgb(c: super::tokens::Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Color from a `tokens` RGBA quadruple (straight alpha).
pub(super) fn rgba(c: super::tokens::Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

/// `color` with its alpha replaced by `alpha` (straight alpha), e.g. a translucent surface.
pub(super) fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

/// egui temp-memory key: whether the most recent navigation input came from the keyboard.
const KEYBOARD_MODALITY_KEY: &str = "focus_last_input_keyboard";
/// egui temp-memory key: widget that already painted its own ring this frame.
const FOCUS_RING_PAINTED_KEY: &str = "focus_ring_painted_id";

/// Record this frame's input modality (keyboard navigation vs pointer press).
pub(super) fn note_input_modality(ctx: &egui::Context) {
    let (keyboard_nav, pointer_pressed) = ctx.input(|i| {
        let mut keyboard_nav = false;
        let mut pointer_pressed = false;
        for event in &i.events {
            match event {
                egui::Event::Key { key, pressed: true, .. } => {
                    if matches!(
                        key,
                        egui::Key::Tab
                            | egui::Key::ArrowUp
                            | egui::Key::ArrowDown
                            | egui::Key::ArrowLeft
                            | egui::Key::ArrowRight
                            | egui::Key::Enter
                            | egui::Key::Space
                    ) {
                        keyboard_nav = true;
                    }
                }
                egui::Event::PointerButton { pressed: true, .. } | egui::Event::Touch { .. } => {
                    pointer_pressed = true;
                }
                _ => {}
            }
        }
        (keyboard_nav, pointer_pressed)
    });
    let id = Id::unique(KEYBOARD_MODALITY_KEY);
    ctx.data_mut(|d| {
        let prev = d.get_temp::<bool>(id).unwrap_or(false);
        d.insert_temp(
            id,
            super::focus::next_input_modality(prev, keyboard_nav, pointer_pressed),
        );
    });
}

/// Whether the most recent navigation input came from the keyboard.
pub(super) fn last_input_was_keyboard(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(Id::unique(KEYBOARD_MODALITY_KEY)))
        .unwrap_or(false)
}

/// Keyboard focus ring around `rect`: 2px `primary_hover`, offset 2px outside, drawn only while
/// `response` has focus and the user is navigating by keyboard.
pub(super) fn paint_focus_ring(
    ui: &egui::Ui,
    response: &egui::Response,
    rect: Rect,
    rounding: CornerRadius,
    pal: &ThemePalette,
) {
    if !super::focus::should_show_focus_ring(response.has_focus(), last_input_was_keyboard(ui.ctx())) {
        return;
    }
    paint_focus_ring_shape(&ui.painter().with_clip_rect(ui.ctx().content_rect()), rect, rounding, pal);
    ui.ctx()
        .data_mut(|d| d.insert_temp(Id::unique(FOCUS_RING_PAINTED_KEY), Some(response.id)));
}

fn paint_focus_ring_shape(painter: &egui::Painter, rect: Rect, rounding: CornerRadius, pal: &ThemePalette) {
    let offset = super::focus::FOCUS_RING_OFFSET;
    let grow = |r: u8| r.saturating_add(offset.round() as u8);
    painter.rect_stroke(
        rect.expand(offset),
        CornerRadius {
            nw: grow(rounding.nw),
            ne: grow(rounding.ne),
            sw: grow(rounding.sw),
            se: grow(rounding.se),
        },
        Stroke::new(super::focus::FOCUS_RING_WIDTH, pal.primary_hover),
        egui::StrokeKind::Inside,
    );
}

/// One pass per frame that rings whichever widget holds keyboard focus, so every clickable
/// row, icon button and standard egui widget gets the same ring. Text fields are skipped:
/// `styled_input_frame` already highlights them.
pub(super) fn paint_keyboard_focus_ring(ctx: &egui::Context, pal: &ThemePalette) {
    let self_painted = ctx
        .data_mut(|d| d.remove_temp::<Option<Id>>(Id::unique(FOCUS_RING_PAINTED_KEY)))
        .flatten();
    if !last_input_was_keyboard(ctx) {
        return;
    }
    let Some(id) = ctx.memory(|m| m.focused()) else {
        return;
    };
    if self_painted == Some(id) {
        return;
    }
    if egui::TextEdit::load_state(ctx, id).is_some() {
        return;
    }
    let Some(response) = ctx.read_response(id) else {
        return;
    };
    if !response.has_focus() || !response.rect.is_positive() {
        return;
    }
    let painter = ctx.layer_painter(response.layer_id);
    paint_focus_ring_shape(&painter, response.rect, CornerRadius::same(6), pal);
}

/// Diameter of the inline loading spinner.
pub(super) const SPINNER_SIZE: f32 = 13.0;

/// Font weight paired with a `TextRole`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Weight {
    Regular,
    SemiBold,
}

/// `FontId` for a text role at regular weight (monospace for `TextRole::Mono`).
pub(super) fn role_font(role: TextRole) -> FontId {
    role_font_weighted(role, Weight::Regular)
}

/// `FontId` for a text role at the given weight.
pub(super) fn role_font_weighted(role: TextRole, weight: Weight) -> FontId {
    let size = super::type_scale::size(role);
    match (role, weight) {
        (TextRole::Mono, _) => FontId::monospace(size),
        (_, Weight::Regular) => FontId::proportional(size),
        (_, Weight::SemiBold) => FontId::new(size, font_family_semibold()),
    }
}

/// Monospace `FontId` sized by a reading role (e.g. a short ID at `Caption` size).
pub(super) fn mono_font(role: TextRole) -> FontId {
    FontId::monospace(super::type_scale::size(role))
}

/// `FontId` for an icon glyph (Lucide or emoji used as an icon), sized like the icon box it
/// fills rather than by text role.
pub(super) fn icon_font(px: f32) -> FontId {
    FontId::proportional(px)
}

/// Text-role sizing for `RichText`: `RichText::new(t).role(TextRole::Caption)`.
pub(super) trait RichTextRoleExt {
    /// Size the text by its role.
    fn role(self, role: TextRole) -> RichText;
    /// Size an icon-only glyph (Lucide / emoji) to its icon box.
    fn icon_size(self, px: f32) -> RichText;
}

impl RichTextRoleExt for RichText {
    fn role(self, role: TextRole) -> RichText {
        let text = self.size(super::type_scale::size(role));
        if role == TextRole::Mono {
            text.monospace()
        } else {
            text
        }
    }

    fn icon_size(self, px: f32) -> RichText {
        self.size(px)
    }
}

pub(super) fn parse_hex_color(s: &str) -> Option<Color32> {
    let hex = s.trim().trim_start_matches('#');
    if hex.len() == 6 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(Color32::from_rgb(r, g, b))
    } else if hex.len() == 8 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
        Some(Color32::from_rgba_unmultiplied(r, g, b, a))
    } else {
        None
    }
}

pub(super) fn format_hex_color(c: Color32) -> String {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    if a == 255 {
        format!("#{:02X}{:02X}{:02X}", r, g, b)
    } else {
        format!("#{:02X}{:02X}{:02X}{:02X}", r, g, b, a)
    }
}

// ---------------------------------------------------------------------------
// Zero-allocation Vector Icon Painter Primitives (Replaces Emoji Icons)
// ---------------------------------------------------------------------------

pub(super) fn avatar_color_for(name: &str, is_group: bool) -> Color32 {
    const PALETTE: &[Color32] = &[
        Color32::from_rgb(64, 120, 192), // Atom Blue (#4078C0)
        Color32::from_rgb(56, 148, 160), // Atom Cyan (#3894A0)
        Color32::from_rgb(152, 88, 178), // Atom Purple (#9858B2)
        Color32::from_rgb(190, 80, 70),  // Atom Red (#BE5046)
        Color32::from_rgb(184, 118, 62), // Atom Orange (#B8763E)
        Color32::from_rgb(98, 148, 72),  // Atom Green (#629448)
        Color32::from_rgb(82, 116, 196), // Atom Indigo
        Color32::from_rgb(72, 138, 182), // Atom Cerulean
    ];
    let mut hash: usize = if is_group { 3 } else { 0 };
    for b in name.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(b as usize);
    }
    PALETTE[hash % PALETTE.len()]
}

/// Truncate `s` to at most `max_chars` characters, appending `…` when cut.
///
/// The text is composed to NFC first so decomposed (NFD) Vietnamese names render with
/// attached tone marks and are never cut between a base letter and its combining mark.
pub(super) fn truncate_chars<'a>(s: &'a str, max_chars: usize) -> std::borrow::Cow<'a, str> {
    let s = crate::text_norm::nfc(s);
    if let Some((byte_idx, _)) = s.char_indices().nth(max_chars) {
        std::borrow::Cow::Owned(format!("{}…", &s[..byte_idx]))
    } else {
        s
    }
}

/// Extract up to 2 uppercase alphanumeric initials from a display name (e.g. `"Nguyễn An"` -> `"NA"`, `"Hoang"` -> `"H"`).
pub(super) fn avatar_initials(name: &str) -> String {
    let name = crate::text_norm::nfc(name);
    let clean_words: Vec<&str> = name
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .collect();
    if clean_words.len() >= 2 {
        let c1 = clean_words[0].chars().next().unwrap_or('Z').to_uppercase();
        let c2 = clean_words[clean_words.len() - 1]
            .chars()
            .next()
            .unwrap_or('U')
            .to_uppercase();
        format!("{c1}{c2}")
    } else if let Some(first) = clean_words.first() {
        first
            .chars()
            .next()
            .unwrap_or('Z')
            .to_uppercase()
            .to_string()
    } else {
        "Z".to_string()
    }
}

pub(super) use crate::vn_search::{fold_vn_search, matches_vn_query};

fn paint_circular_image(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    tex: &TextureHandle,
) {
    let [tw, th] = tex.resolution();
    let (uv_min, uv_max) = if tw == th || tw == 0 || th == 0 {
        (Pos2::ZERO, Pos2::new(1.0, 1.0))
    } else if tw > th {
        let crop = ((tw - th) as f32 / (2.0 * tw as f32)).clamp(0.0, 0.49);
        (Pos2::new(crop, 0.0), Pos2::new(1.0 - crop, 1.0))
    } else {
        let crop = ((th - tw) as f32 / (2.0 * th as f32)).clamp(0.0, 0.49);
        (Pos2::new(0.0, crop), Pos2::new(1.0, 1.0 - crop))
    };

    painter.add(egui::Shape::mesh(circular_image_mesh(
        tex.id(),
        center,
        radius,
        uv_min,
        uv_max,
        painter.ctx().pixels_per_point(),
    )));
}

/// Textured disc with a one-physical-pixel feathered rim. egui anti-aliases its own shapes
/// but not textured meshes, so without the rim the edge of every avatar is jagged.
fn circular_image_mesh(
    texture: egui::TextureId,
    center: Pos2,
    radius: f32,
    uv_min: Pos2,
    uv_max: Pos2,
    pixels_per_point: f32,
) -> egui::Mesh {
    let feather = 1.0 / pixels_per_point.max(0.5);
    let inner_r = (radius - feather * 0.5).max(0.0);
    let outer_r = radius + feather * 0.5;
    // Enough segments that the polygon stays round on large profile avatars.
    let n_pts = ((radius * pixels_per_point) as u32).clamp(32, 128);

    let mut mesh = egui::Mesh::with_texture(texture);
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: Pos2::new((uv_min.x + uv_max.x) * 0.5, (uv_min.y + uv_max.y) * 0.5),
        color: Color32::WHITE,
    });
    for i in 0..=n_pts {
        let angle = (i as f32) / (n_pts as f32) * std::f32::consts::TAU;
        let (sin_a, cos_a) = angle.sin_cos();
        let uv = Pos2::new(
            uv_min.x + (cos_a * 0.5 + 0.5) * (uv_max.x - uv_min.x),
            uv_min.y + (sin_a * 0.5 + 0.5) * (uv_max.y - uv_min.y),
        );
        for (r, color) in [(inner_r, Color32::WHITE), (outer_r, Color32::TRANSPARENT)] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: Pos2::new(center.x + r * cos_a, center.y + r * sin_a),
                uv,
                color,
            });
        }
    }
    // Vertex layout: 0 = centre, then (inner_i, outer_i) pairs at 1 + 2i and 2 + 2i.
    for i in 0..n_pts {
        let inner = 1 + 2 * i;
        let outer = inner + 1;
        let next_inner = inner + 2;
        let next_outer = inner + 3;
        mesh.indices.extend_from_slice(&[0, inner, next_inner]);
        mesh.indices.extend_from_slice(&[inner, outer, next_outer]);
        mesh.indices.extend_from_slice(&[inner, next_outer, next_inner]);
    }
    mesh
}


fn paint_single_circle_avatar(
    painter: &egui::Painter,
    (center, radius): (Pos2, f32),
    name: &str,
    is_group: bool,
    avatar_url: Option<&str>,
    textures: &HashMap<String, TextureHandle>,
    loading: &mut HashSet<String>,
) {
    if let Some(url) = avatar_url.map(str::trim).filter(|u| {
        !u.is_empty()
            && !u.ends_with("/default")
            && !u.contains("default_avatar")
            && !u.contains("avatar_default")
            && (u.starts_with("http://") || u.starts_with("https://"))
    }) {
        let file_or_base = crate::chat::avatar_file_key(Some(url))
            .unwrap_or_else(|| url.split('?').next().unwrap_or(url).to_string());
        let hash = crate::crypto::md5_hex(&file_or_base);
        // Issue #131: Use `avt_` key prefix so `worker.rs` decodes the full uncropped square
        // avatar instead of applying the legacy `ava_` 160x160 center cutout crop (which zoomed
        // 240x240 / 480x480 Zalo avatars by 1.5x–3x).
        let key = format!("avt_{hash}");
        if let Some(tex) = textures.get(&key) {
            crate::gui::mark_texture_used(&key);
            paint_circular_image(painter, center, radius, tex);
            painter.circle_stroke(
                center,
                radius,
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 34)),
            );
            return;
        }
        if loading.insert(key.clone()) {
            if let Some(tx) = WORKER_TX.get() {
                let scope = super::backup_media_scope();
                let legacy_cache = crate::account_manager::owner_media_cache_dir(&scope.account_id)
                    .map(|dir| (dir.join(format!("ava_{hash}.png")), dir.join(format!("avt_{hash}.png"))))
                    .filter(|(legacy, current)| !current.is_file() && legacy.is_file());
                let fetch_url = match legacy_cache {
                    Some((legacy, _)) => format!("local://{}", legacy.display()),
                    None => url.to_string(),
                };
                let _ = tx.send(WorkerCmd::FetchStickerImage {
                    scope,
                    key,
                    url: fetch_url,
                });
            }
        }
    }

    let av_col = avatar_color_for(name, is_group);
    painter.circle_filled(center, radius, av_col);
    let initial = if radius >= 15.5 {
        avatar_initials(name)
    } else {
        name.trim_matches(|c: char| !c.is_alphanumeric())
            .chars()
            .next()
            .unwrap_or('Z')
            .to_uppercase()
            .to_string()
    };
    painter.text(
        center,
        egui::Align2::CENTER_CENTER,
        initial,
        FontId::proportional((radius * 0.76).max(8.5)),
        Color32::WHITE,
    );
}

/// Paint a circular user or group avatar:
/// - For 1-1 contacts or groups with a custom uploaded group photo (`http(s)://...`), renders the circular image.
/// - For groups without a single custom photo (`multi:...` or `None`), renders Zalo PC's `zavatar-multi`
///   composite layout (3-member triangle or 2x2 member grid with optional member count badge).
pub(super) fn paint_user_avatar(
    painter: &egui::Painter,
    (center, radius): (Pos2, f32),
    name: &str,
    is_group: bool,
    avatar_url: Option<&str>,
    textures: &HashMap<String, TextureHandle>,
    loading: &mut HashSet<String>,
) {
    let raw_ava = avatar_url.map(str::trim).unwrap_or("");
    let has_single_custom_photo = !raw_ava.is_empty()
        && !raw_ava.starts_with("multi:")
        && !raw_ava.ends_with("/default")
        && (raw_ava.starts_with("http://") || raw_ava.starts_with("https://"));

    if !is_group || has_single_custom_photo {
        paint_single_circle_avatar(
            painter,
            (center, radius),
            name,
            is_group,
            avatar_url,
            textures,
            loading,
        );
        return;
    }

    // Parse composite group member slots (`multi:<total>;<name1>|<url1>;<name2>|<url2>;...`)
    let mut slots: Vec<(String, String)> = Vec::new();
    let mut total_members: usize = 0;
    if let Some(rest) = raw_ava.strip_prefix("multi:") {
        for (idx, part) in rest.split(';').enumerate() {
            if idx == 0 && !part.contains('|') {
                total_members = part.trim().parse::<usize>().unwrap_or(0);
                continue;
            }
            if let Some((m_name, m_url)) = part.split_once('|') {
                slots.push((m_name.trim().to_string(), m_url.trim().to_string()));
            } else if !part.trim().is_empty() {
                slots.push((part.trim().to_string(), String::new()));
            }
        }
    }

    // Nếu không có slots hoặc tất cả các slot đều không có ảnh URL:
    // Vẽ avatar nhóm chuẩn đơn với màu sắc và tên viết tắt đẹp mắt, không cắt ghép chữ li ti
    let has_any_photo = slots.iter().any(|(_, u)| !u.is_empty());
    if !has_any_photo {
        paint_single_circle_avatar(
            painter,
            (center, radius),
            name,
            true,
            None,
            textures,
            loading,
        );
        return;
    }

    if total_members < slots.len() {
        total_members = slots.len();
    }

    let border_col = Color32::from_rgb(26, 30, 38);
    // Vẽ vòng tròn nền lớn chuẩn bán kính R để toàn bộ avatar nhóm nằm gọn trong hình tròn
    painter.circle_filled(center, radius, border_col);
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 24)),
    );

    let n_slots = slots.len().min(4);
    if n_slots == 2 {
        let sub_r = radius * 0.46;
        let delta = radius * 0.25;
        let p0 = Pos2::new(center.x - delta, center.y + delta);
        let p1 = Pos2::new(center.x + delta, center.y - delta);
        for &(pos, idx) in &[(p1, 1usize), (p0, 0usize)] {
            if let Some((ref m_name, ref m_url)) = slots.get(idx) {
                painter.circle_filled(pos, sub_r + 1.2, border_col);
                paint_single_circle_avatar(
                    painter,
                    (pos, sub_r),
                    m_name,
                    false,
                    if m_url.is_empty() { None } else { Some(m_url.as_str()) },
                    textures,
                    loading,
                );
            }
        }
    } else if n_slots == 3 && total_members <= 3 {
        // Zalo PC `zavatar-multi.zavatar-3`: 1 top-center, 1 bottom-left, 1 bottom-right
        let sub_r = radius * 0.42;
        let p_top = Pos2::new(center.x, center.y - radius * 0.40);
        let p_bl = Pos2::new(center.x - radius * 0.38, center.y + radius * 0.34);
        let p_br = Pos2::new(center.x + radius * 0.38, center.y + radius * 0.34);
        for &(pos, idx) in &[(p_br, 2usize), (p_bl, 1usize), (p_top, 0usize)] {
            if let Some((ref m_name, ref m_url)) = slots.get(idx) {
                painter.circle_filled(pos, sub_r + 1.2, border_col);
                paint_single_circle_avatar(
                    painter,
                    (pos, sub_r),
                    m_name,
                    false,
                    if m_url.is_empty() { None } else { Some(m_url.as_str()) },
                    textures,
                    loading,
                );
            }
        }
    } else {
        // Zalo PC `zavatar-multi.zavatar-4`: 2x2 grid (với ô đếm số thành viên còn lại ở góc dưới-phải nếu > 4)
        let sub_r = radius * 0.38;
        let delta = radius * 0.38;
        let p_tl = Pos2::new(center.x - delta, center.y - delta);
        let p_tr = Pos2::new(center.x + delta, center.y - delta);
        let p_bl = Pos2::new(center.x - delta, center.y + delta);
        let p_br = Pos2::new(center.x + delta, center.y + delta);

        let show_counter = total_members > 4;
        if show_counter {
            painter.circle_filled(p_br, sub_r + 1.2, border_col);
            painter.circle_filled(p_br, sub_r, Color32::from_rgb(52, 60, 76));
            let cnt_txt = if total_members > 99 {
                "99+".to_string()
            } else {
                format!("+{}", total_members.saturating_sub(3))
            };
            painter.text(
                p_br,
                egui::Align2::CENTER_CENTER,
                cnt_txt,
                FontId::proportional((sub_r * 0.76).max(8.0)),
                Color32::from_rgb(220, 228, 242),
            );
        } else if let Some((ref m_name, ref m_url)) = slots.get(3) {
            painter.circle_filled(p_br, sub_r + 1.2, border_col);
            paint_single_circle_avatar(
                painter,
                (p_br, sub_r),
                m_name,
                false,
                if m_url.is_empty() { None } else { Some(m_url.as_str()) },
                textures,
                loading,
            );
        }

        for &(pos, idx) in &[(p_bl, 2usize), (p_tr, 1usize), (p_tl, 0usize)] {
            if let Some((ref m_name, ref m_url)) = slots.get(idx) {
                painter.circle_filled(pos, sub_r + 1.2, border_col);
                paint_single_circle_avatar(
                    painter,
                    (pos, sub_r),
                    m_name,
                    false,
                    if m_url.is_empty() { None } else { Some(m_url.as_str()) },
                    textures,
                    loading,
                );
            }
        }
    }
}

pub mod lucide {
    pub const SEARCH: &str = "\u{e151}";
    pub const REFRESH: &str = "\u{e145}";
    pub const SMILE: &str = "\u{e164}";
    pub const SEND: &str = "\u{e4f2}";
    pub const SUN: &str = "\u{e178}";
    pub const MOON: &str = "\u{e11e}";
    pub const PHONE: &str = "\u{e133}";
    pub const PHONE_CALL: &str = "\u{e134}";
    pub const PHONE_OFF: &str = "\u{e138}";
    pub const VIDEO: &str = "\u{e1a5}";
    pub const VIDEO_OFF: &str = "\u{e1a6}";
    pub const CAMERA: &str = "\u{e064}";
    pub const IMAGE: &str = "\u{e0f6}";
    pub const PAPERCLIP: &str = "\u{e12d}";
    pub const CHECK: &str = "\u{e06c}";
    pub const CHECK_CHECK: &str = "\u{e38e}";
    pub const MESSAGE_SQUARE: &str = "\u{e117}";
    pub const USERS: &str = "\u{e1a4}";
    pub const USER_PLUS: &str = "\u{e1a2}";
    pub const CLOUD: &str = "\u{e088}";
    pub const SETTINGS: &str = "\u{e154}";
    pub const PANEL_RIGHT: &str = "\u{e431}";
    pub const PIN: &str = "\u{e259}";
    pub const MAXIMIZE_2: &str = "\u{e113}";
    pub const MINIMIZE_2: &str = "\u{e11b}";
    pub const COPY: &str = "\u{e09e}";
    pub const HEART: &str = "\u{e0f2}";
    pub const STAR: &str = "\u{e176}";
    pub const GLOBE: &str = "\u{e0e8}";
    pub const LINK: &str = "\u{e102}";
    pub const EXTERNAL_LINK: &str = "\u{e0b9}";
    pub const EYE: &str = "\u{e0ba}";
    pub const X: &str = "\u{e1b2}";
    pub const ARROW_UP_RIGHT: &str = "\u{e04d}";
    pub const ARROW_DOWN_LEFT: &str = "\u{e043}";
    pub const PLUS: &str = "\u{e13d}";
    pub const MINUS: &str = "\u{e11c}";
    pub const STORE: &str = "\u{e3e4}";
    pub const FLAME: &str = "\u{e0d2}";
    pub const SPARKLES: &str = "\u{e412}";
    pub const BAN: &str = "\u{e051}";
    pub const MIC: &str = "\u{e118}";
    pub const MIC_OFF: &str = "\u{e119}";
    pub const CLOCK: &str = "\u{e087}";
    pub const CALENDAR: &str = "\u{e063}";
    pub const CALENDAR_CLOCK: &str = "\u{e304}";
    pub const REPEAT: &str = "\u{e146}";
    pub const FLAG: &str = "\u{e0d1}";
    pub const LIST_CHECKS: &str = "\u{e1d0}";
    pub const LAYOUT_GRID: &str = "\u{e0ff}";
    pub const LIST: &str = "\u{e106}";
    pub const MAP_PIN: &str = "\u{e111}";
    pub const STICKY_NOTE: &str = "\u{e303}";
    pub const ARCHIVE: &str = "\u{e041}";
    pub const TAG: &str = "\u{e17f}";
    pub const PALETTE: &str = "\u{e1dd}";
    pub const ELLIPSIS_VERTICAL: &str = "\u{e0b7}";
    pub const ELLIPSIS: &str = "\u{e0b6}";
    pub const UNLINK: &str = "\u{e19c}";
    pub const LIST_FILTER: &str = "\u{e460}";
    pub const SQUARE_CHECK: &str = "\u{e16a}";
    pub const PIN_OFF: &str = "\u{e2b6}";
    pub const CIRCLE_DOT: &str = "\u{e345}";
    pub const CHEVRON_UP: &str = "\u{e070}";
    pub const GRIP_VERTICAL: &str = "\u{e0eb}";
    pub const PENCIL: &str = "\u{e1f9}";
    pub const LOG_OUT: &str = "\u{e10e}";
    pub const FILE_TEXT: &str = "\u{e0cc}";
    pub const FILM: &str = "\u{e0d0}";
    pub const ALERT_TRIANGLE: &str = "\u{e193}";
    pub const SHIELD_CHECK: &str = "\u{e1ff}";
    pub const LOCK: &str = "\u{e10b}";
    pub const BELL: &str = "\u{e059}";
    pub const PAINTBRUSH: &str = "\u{e2e7}";
    pub const SLIDERS: &str = "\u{e29a}";
    pub const FOLDER_OPEN: &str = "\u{e247}";
    pub const CHEVRON_LEFT: &str = "\u{e06e}";
    pub const CHEVRON_RIGHT: &str = "\u{e06f}";
    pub const CHEVRON_DOWN: &str = "\u{e06d}";
    pub const USER: &str = "\u{e19f}";
    pub const NEWSPAPER: &str = "\u{e124}";
    pub const QUOTE: &str = "\u{e239}";
    pub const FORWARD: &str = "\u{e229}";
    pub const SHARE_2: &str = "\u{e156}";
    pub const TRASH_2: &str = "\u{e18e}";
    pub const INFO: &str = "\u{e0f9}";
    pub const DOWNLOAD: &str = "\u{e0b2}";
    pub const PRINTER: &str = "\u{e141}";
    pub const ROTATE_CCW: &str = "\u{e148}";
    pub const ROTATE_CW: &str = "\u{e149}";
    pub const FLIP_HORIZONTAL: &str = "\u{e35e}";
    pub const FLIP_VERTICAL: &str = "\u{e360}";
    pub const UNDO_2: &str = "\u{e2a1}";
    pub const FRAME: &str = "\u{e291}";
    pub const EYE_OFF: &str = "\u{e0bb}";
    pub const SAVE: &str = "\u{e14d}";
    pub const TIMER: &str = "\u{e1e0}";
    pub const HISTORY: &str = "\u{e1f5}";
    pub const FOLDER: &str = "\u{e0d7}";
    pub const VOTE: &str = "\u{e3ad}";
}

/// Count pill (unread / "9+" / "99+") centered on `center`, sized from the label so it never
/// clips. `cutout` paints a ring in the surrounding surface color, as on avatar corners.
pub(super) fn paint_count_pill(
    painter: &egui::Painter,
    center: Pos2,
    label: &str,
    fill: Color32,
    fg: Color32,
    cutout: Option<Color32>,
) {
    let font = role_font(TextRole::Caption);
    let galley = painter.layout_no_wrap(label.to_string(), font, fg);
    let h = super::responsive::BADGE_PILL_HEIGHT;
    let rect = Rect::from_center_size(
        center,
        Vec2::new(super::responsive::badge_pill_width(galley.size().x), h),
    );
    if let Some(ring) = cutout {
        painter.rect_filled(rect.expand(1.5), CornerRadius::from(h * 0.5 + 1.5), ring);
    }
    painter.rect_filled(rect, CornerRadius::from(h * 0.5), fill);
    painter.galley(rect.center() - galley.size() * 0.5, galley, fg);
}

pub(super) fn draw_lucide_icon(
    painter: &egui::Painter,
    center: Pos2,
    icon: &str,
    size: f32,
    color: Color32,
) {
    painter.text(
        center,
        egui::Align2::CENTER_CENTER,
        icon,
        FontId::proportional(size),
        color,
    );
}

pub(super) fn draw_icon_search(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::SEARCH, size, color);
}

pub(super) fn draw_icon_refresh(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::REFRESH, size, color);
}

pub(super) fn draw_icon_sticker(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::SMILE, size, color);
}

pub(super) fn draw_icon_send(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::SEND, size, color);
}

pub(super) fn draw_icon_phone(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::PHONE, size, color);
}

pub(super) fn draw_icon_video(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::VIDEO, size, color);
}

pub(super) fn draw_icon_image(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::IMAGE, size, color);
}

pub(super) fn draw_icon_camera(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::CAMERA, size, color);
}

pub(super) fn draw_icon_mic(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::MIC, size, color);
}

pub(super) fn draw_icon_attachment(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    color: Color32,
) {
    draw_lucide_icon(painter, center, lucide::PAPERCLIP, size, color);
}

pub(super) fn draw_icon_chat_nav(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::MESSAGE_SQUARE, size, color);
}

pub(super) fn draw_icon_contacts(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::USERS, size, color);
}

pub(super) fn draw_icon_cloud(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::CLOUD, size, color);
}

pub(super) fn draw_icon_settings(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::SETTINGS, size, color);
}
pub(super) fn draw_icon_feed(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let w = (size * 0.78).max(10.0);
    let h = (size * 0.82).max(10.0);
    let sw = (size * 0.085).clamp(1.3, 1.8);
    let card = Rect::from_center_size(center, Vec2::new(w, h));
    painter.rect_stroke(card, CornerRadius::same(3), Stroke::new(sw, color), egui::StrokeKind::Middle);
    let pad_x = w * 0.20;
    let left = card.left() + pad_x;
    let right = card.right() - pad_x;
    let y1 = card.top() + h * 0.30;
    let y2 = card.top() + h * 0.52;
    let y3 = card.top() + h * 0.74;
    painter.line_segment([Pos2::new(left, y1), Pos2::new(right, y1)], Stroke::new(sw, color));
    painter.line_segment([Pos2::new(left, y2), Pos2::new(right, y2)], Stroke::new(sw, color));
    painter.line_segment(
        [Pos2::new(left, y3), Pos2::new(left + (right - left) * 0.62, y3)],
        Stroke::new(sw, color),
    );
}

pub(super) fn draw_icon_hourglass(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let hw = (size * 0.32).max(4.0);
    let hh = (size * 0.42).max(5.5);
    let sw = (size * 0.095).clamp(1.3, 1.8);
    let top_l = Pos2::new(center.x - hw, center.y - hh);
    let top_r = Pos2::new(center.x + hw, center.y - hh);
    let bot_l = Pos2::new(center.x - hw, center.y + hh);
    let bot_r = Pos2::new(center.x + hw, center.y + hh);
    painter.line_segment([top_l, top_r], Stroke::new(sw, color));
    painter.line_segment([bot_l, bot_r], Stroke::new(sw, color));
    painter.line_segment([top_l, bot_r], Stroke::new(sw, color));
    painter.line_segment([top_r, bot_l], Stroke::new(sw, color));
}

pub(super) fn draw_icon_drawer(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    // Icon ⓘ to rõ thay vì PANEL_RIGHT mờ khó thấy.
    draw_lucide_icon(painter, center, lucide::INFO, size * 1.15, color);
}

pub(super) fn draw_icon_pin(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::PIN, size, color);
}

pub(super) fn draw_icon_copy(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    draw_lucide_icon(painter, center, lucide::COPY, size, color);
}

pub(super) fn draw_icon_user_plus(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    color: Color32,
) {
    draw_lucide_icon(painter, center, lucide::USER_PLUS, size, color);
}

/// Draw a crisp diagonal vector pencil (avoids missing `✎` glyph boxes across system fonts).
pub(super) fn draw_icon_pencil(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    color: Color32,
) {
    let r = (size * 0.38).max(3.0);
    let sw = (size * 0.13).clamp(1.2, 2.0);
    let tip = Pos2::new(center.x - r * 0.85, center.y + r * 0.85);
    let tail = Pos2::new(center.x + r * 0.78, center.y - r * 0.78);
    let body_start = Pos2::new(center.x - r * 0.35, center.y + r * 0.35);
    painter.line_segment([body_start, tail], Stroke::new(sw * 1.35, color));
    painter.line_segment([tip, body_start], Stroke::new(sw * 0.9, color));
    let cap_a = Pos2::new(center.x + r * 0.42, center.y - r * 0.95);
    let cap_b = Pos2::new(center.x + r * 0.95, center.y - r * 0.42);
    painter.line_segment([cap_a, cap_b], Stroke::new(sw * 0.95, color));
}

/// Draw a crisp filled right-pointing play triangle (avoids missing `▶` glyph boxes).
pub(super) fn draw_icon_play(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    color: Color32,
) {
    let r = (size * 0.38).max(3.5);
    let pts = vec![
        Pos2::new(center.x - r * 0.55, center.y - r * 0.85),
        Pos2::new(center.x + r * 0.95, center.y),
        Pos2::new(center.x - r * 0.55, center.y + r * 0.85),
    ];
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Draw a crisp vector clock icon (avoids missing `🕒` glyph boxes).
pub(super) fn draw_icon_clock(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    color: Color32,
) {
    let r = (size * 0.40).max(4.5);
    let sw = (size * 0.10).clamp(1.2, 1.8);
    painter.circle_stroke(center, r, Stroke::new(sw, color));
    painter.line_segment([center, Pos2::new(center.x, center.y - r * 0.52)], Stroke::new(sw, color));
    painter.line_segment(
        [center, Pos2::new(center.x + r * 0.42, center.y + r * 0.18)],
        Stroke::new(sw, color),
    );
}

/// Draw a crisp vector warning triangle with exclamation mark (avoids missing `⚠` glyph boxes).
pub(super) fn draw_icon_warning(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    color: Color32,
) {
    let r = (size * 0.44).max(4.5);
    let sw = (size * 0.11).clamp(1.2, 1.8);
    let top = Pos2::new(center.x, center.y - r * 0.85);
    let left = Pos2::new(center.x - r * 0.92, center.y + r * 0.78);
    let right = Pos2::new(center.x + r * 0.92, center.y + r * 0.78);
    painter.line_segment([top, right], Stroke::new(sw, color));
    painter.line_segment([right, left], Stroke::new(sw, color));
    painter.line_segment([left, top], Stroke::new(sw, color));
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - r * 0.25),
            Pos2::new(center.x, center.y + r * 0.26),
        ],
        Stroke::new(sw, color),
    );
    painter.circle_filled(Pos2::new(center.x, center.y + r * 0.50), sw * 0.55, color);
}

pub const REACTION_LIST: [(&str, &str, &str); 6] = [
    ("👍", "like", "Thích"),
    ("❤️", "heart", "Yêu thích"),
    ("😆", "smile", "Haha"),
    ("😮", "surprised", "Wow"),
    ("😢", "cry", "Buồn"),
    ("😠", "rage", "Phẫn nộ"),
];

/// Further reactions behind the picker's "+" button. Each one looks like Zalo's own drawing of
/// the same reaction type (re-notes/47), so both sides see the same feeling.
pub const MORE_REACTIONS: [(&str, &str); 18] = [
    ("😂", "Cười ra nước mắt"),
    ("😍", "Mê tít"),
    ("😘", "Hôn gió"),
    ("🤔", "Suy nghĩ"),
    ("😋", "Ngon quá"),
    ("😭", "Khóc"),
    ("😎", "Ngầu"),
    ("🥺", "Năn nỉ"),
    ("🙏", "Cảm ơn"),
    ("👏", "Vỗ tay"),
    ("👌", "Đồng ý"),
    ("✌️", "Chiến thắng"),
    ("🤝", "Bắt tay"),
    ("😁", "Cười tươi"),
    ("👎", "Không thích"),
    ("💔", "Tan vỡ"),
    ("🌹", "Hoa hồng"),
    ("🎁", "Quà tặng"),
];

pub fn emoji_to_tex_key(emoji: &str) -> &'static str {
    match emoji.trim() {
        "👍" | "/-strong" => "like",
        "❤️" | "❤" | "/-heart" => "heart",
        "😆" | ":>" => "smile",
        "😮" | ":o" => "surprised",
        "😢" | ":-((" => "cry",
        "😠" | ":-h" => "rage",
        _ => "",
    }
}

pub(super) const APP_ICON_PNG: &[u8] = include_bytes!("../assets/app_icon.png");
/// Single-letter "Z" glyph of the icon for sizes where the "Zalo" wordmark would be unreadable (title bar, tray).
pub(super) const APP_ICON_SMALL_PNG: &[u8] = include_bytes!("../assets/app_icon_small.png");

/// Decode the embedded 256x256 RGBA application icon for the OS window/taskbar (`ViewportBuilder::with_icon`).
pub fn load_app_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

/// Render a dynamic 64x64 RGBA window/taskbar icon with a crisp anti-aliased red unread badge
/// (`1`..`99+`) using a 3x5 bitmap pixel font renderer.
pub fn load_app_icon_with_badge(unread_count: usize) -> Option<egui::IconData> {
    if unread_count == 0 {
        return load_app_icon();
    }
    let base = image::load_from_memory(APP_ICON_PNG).ok()?;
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

    Some(egui::IconData {
        rgba,
        width: size,
        height: size,
    })
}

pub(super) fn load_app_logo_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    load_logo_texture(ctx, APP_ICON_PNG, "zalo_app_logo")
}

/// Small wordmark-free logo for the 20 px title bar mark.
pub(super) fn load_app_logo_small_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    load_logo_texture(ctx, APP_ICON_SMALL_PNG, "zalo_app_logo_small")
}

fn load_logo_texture(ctx: &egui::Context, png: &[u8], name: &str) -> Option<TextureHandle> {
    let img = image::load_from_memory(png).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    let color_img =
        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some(ctx.load_texture(name, color_img, TextureOptions::LINEAR))
}

pub(super) fn load_default_emoji_textures(ctx: &egui::Context) -> HashMap<String, TextureHandle> {
    let raw: [(&str, &[u8]); 6] = [
        ("like", include_bytes!("../assets/emojis/like.png")),
        ("heart", include_bytes!("../assets/emojis/heart.png")),
        ("smile", include_bytes!("../assets/emojis/smile.png")),
        (
            "surprised",
            include_bytes!("../assets/emojis/surprised.png"),
        ),
        ("cry", include_bytes!("../assets/emojis/cry.png")),
        ("rage", include_bytes!("../assets/emojis/rage.png")),
    ];
    let mut map = HashMap::new();
    for (name, bytes) in raw {
        if let Ok(img) = image::load_from_memory(bytes) {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let color_img =
                egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
            let tex = ctx.load_texture(
                format!("zalo_emoji_{name}"),
                color_img,
                TextureOptions::LINEAR,
            );
            map.insert(name.to_string(), tex);
        }
    }
    map
}

/// Render an iOS/Zalo PC style rounded Toggle Switch in pure egui. Screen readers hear a
/// checkbox named `label` with its on/off state.
pub(super) fn render_toggle_switch(
    ui: &mut egui::Ui,
    value: &mut bool,
    label: &str,
    pal: &ThemePalette,
) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(36.0, 20.0), Sense::click());
    resp = resp.widen_hit(ui);
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    super::a11y_widgets::describe_switch(&resp, label, *value);
    resp = resp.on_hover_cursor(CursorIcon::PointingHand);

    let bg = if *value {
        if resp.hovered() {
            pal.primary_hover
        } else {
            pal.primary
        }
    } else if resp.hovered() {
        pal.text_muted.gamma_multiply(0.65)
    } else {
        pal.border
    };
    ui.painter().rect_filled(rect, CornerRadius::same(10), bg);

    let knob_radius = 7.0_f32;
    let knob_x = if *value {
        rect.right() - 10.0
    } else {
        rect.left() + 10.0
    };
    ui.painter().circle_filled(
        Pos2::new(knob_x, rect.center().y),
        knob_radius,
        Color32::WHITE,
    );
    resp
}

static CJK_LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ACTIVE_FONT_CHOICE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub(crate) fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11FF | 0x3040..=0x30FF | 0x3130..=0x318F | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF)
}

/// Load the CJK fallback the first time Han / Kana / Hangul text shows up. msyh.ttc alone is
/// ~20 MB held in memory for the whole run, which a Vietnamese-only user never needs.
pub(super) fn ensure_cjk_font<'a>(ctx: &egui::Context, mut texts: impl Iterator<Item = &'a str>) {
    use std::sync::atomic::Ordering;
    if CJK_LOADED.load(Ordering::Relaxed) || !texts.any(|t| t.chars().any(is_cjk)) {
        return;
    }
    CJK_LOADED.store(true, Ordering::Relaxed);
    let choice = ACTIVE_FONT_CHOICE
        .lock()
        .map(|c| c.clone())
        .unwrap_or_else(|_| "default".into());
    build_fonts(ctx, &choice, true);
}

pub(super) fn setup_custom_fonts_with_choice(ctx: &egui::Context, font_choice: &str) {
    if let Ok(mut active) = ACTIVE_FONT_CHOICE.lock() {
        *active = font_choice.to_string();
    }
    let with_cjk = CJK_LOADED.load(std::sync::atomic::Ordering::Relaxed);
    build_fonts(ctx, font_choice, with_cjk);
}

/// Load an OS / user font so that its own Private Use Area glyphs cannot shadow the Lucide
/// icons further down the fallback chain (see `system_font::without_private_use_glyphs`).
fn icon_safe_font_data(bytes: Vec<u8>, index: u32) -> egui::FontData {
    match crate::system_font::without_private_use_glyphs(&bytes, index) {
        Some(stripped) => egui::FontData::from_owned(stripped),
        None => {
            let mut data = egui::FontData::from_owned(bytes);
            data.index = index;
            data
        }
    }
}

pub(super) fn build_fonts(ctx: &egui::Context, font_choice: &str, with_cjk: bool) {
    let mut fonts = egui::FontDefinitions::default();

    /// 1. Embed official Lucide Icon Font (vector glyphs for all UI icons)
    const LUCIDE_BYTES: &[u8] = include_bytes!("../assets/fonts/lucide.ttf");
    fonts.font_data.insert(
        "lucide_font".to_owned(),
        // Hinting snaps the thin outlines unevenly and squeezes square icons.
        egui::FontData::from_static(LUCIDE_BYTES)
            .tweak(egui::FontTweak {
                hinting: Some(false),
                ..Default::default()
            })
            .into(),
    );

    // 2. Bundled Vietnamese sans-serif (Regular + SemiBold) so diacritics & bold headings
    /// render identically on every OS. System fonts below are only an optional override.
    const BUNDLED_SANS: &[u8] = include_bytes!("../assets/fonts/BeVietnamPro-Regular.ttf");
    const BUNDLED_SANS_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/BeVietnamPro-SemiBold.ttf");
    fonts.font_data.insert(
        "bundled_sans".to_owned(),
        egui::FontData::from_static(BUNDLED_SANS).into(),
    );
    fonts.font_data.insert(
        "bundled_sans_semibold".to_owned(),
        egui::FontData::from_static(BUNDLED_SANS_SEMIBOLD).into(),
    );
    use_bundled_emoji_font(&mut fonts);

    // 3. Optional user-selected system or custom font family (Requirement R2)
    let mut selected_font_loaded = false;
    let choice_norm = font_choice.trim().to_lowercase();
    match choice_norm.as_str() {
        "system" => {
            if let Some(files) = crate::system_font::system_ui_font() {
                if let Ok(bytes) = std::fs::read(&files.regular) {
                    let data = icon_safe_font_data(bytes, files.regular_index);
                    fonts.font_data.insert("selected_font".to_owned(), data.into());
                    selected_font_loaded = true;
                    if let Some(bold) = files.semibold.as_ref().and_then(|p| std::fs::read(p).ok()) {
                        let data = icon_safe_font_data(bold, files.semibold_index);
                        fonts
                            .font_data
                            .insert("selected_font_semibold".to_owned(), data.into());
                    }
                }
            }
        }
        "segoe_ui" | "segoe" => {
            let candidates = [
                "C:\\Windows\\Fonts\\segoeui.ttf",
                "/usr/share/fonts/truetype/segoeui.ttf",
            ];
            for path in candidates {
                if let Ok(font_data) = std::fs::read(path) {
                    fonts.font_data.insert(
                        "selected_font".to_owned(),
                        icon_safe_font_data(font_data, 0).into(),
                    );
                    selected_font_loaded = true;
                    break;
                }
            }
        }
        "arial" => {
            let candidates = [
                "C:\\Windows\\Fonts\\arial.ttf",
                "/System/Library/Fonts/Supplemental/Arial.ttf",
                "/Library/Fonts/Arial.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            ];
            for path in candidates {
                if let Ok(font_data) = std::fs::read(path) {
                    fonts.font_data.insert(
                        "selected_font".to_owned(),
                        icon_safe_font_data(font_data, 0).into(),
                    );
                    selected_font_loaded = true;
                    break;
                }
            }
        }
        "tahoma" => {
            let candidates = [
                "C:\\Windows\\Fonts\\tahoma.ttf",
                "/System/Library/Fonts/Supplemental/Tahoma.ttf",
            ];
            for path in candidates {
                if let Ok(font_data) = std::fs::read(path) {
                    fonts.font_data.insert(
                        "selected_font".to_owned(),
                        icon_safe_font_data(font_data, 0).into(),
                    );
                    selected_font_loaded = true;
                    break;
                }
            }
        }
        "open_sans" => {
            /// Bundled Open Sans (OFL), the face Telegram Desktop uses; covers Vietnamese.
            const OPEN_SANS: &[u8] = include_bytes!("../assets/fonts/OpenSans-Regular.ttf");
            const OPEN_SANS_SEMIBOLD: &[u8] =
                include_bytes!("../assets/fonts/OpenSans-SemiBold.ttf");
            fonts.font_data.insert(
                "selected_font".to_owned(),
                egui::FontData::from_static(OPEN_SANS).into(),
            );
            fonts.font_data.insert(
                "selected_font_semibold".to_owned(),
                egui::FontData::from_static(OPEN_SANS_SEMIBOLD).into(),
            );
            selected_font_loaded = true;
        }
        "default" | "" => {
            // Uses bundled_sans directly at priority index 0
        }
        _custom_path => {
            if let Ok(font_data) = std::fs::read(font_choice.trim()) {
                fonts.font_data.insert(
                    "selected_font".to_owned(),
                    icon_safe_font_data(font_data, 0).into(),
                );
                selected_font_loaded = true;
            }
        }
    }

    // Also load generic system vietnamese_font as supplementary candidate if available
    let font_candidates = [
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
        "C:\\Windows\\Fonts\\tahoma.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/System/Library/Fonts/Supplemental/Tahoma.ttf",
        "/Library/Fonts/Arial.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
        "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    ];

    for path in font_candidates {
        if let Ok(font_data) = std::fs::read(path) {
            fonts.font_data.insert(
                "vietnamese_font".to_owned(),
                icon_safe_font_data(font_data, 0).into(),
            );
            break;
        }
    }

    // 4. Optional CJK (Chinese / Japanese / Korean) system font fallback (#5, #6)
    let cjk_candidates = [
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\simsun.ttc",
        "C:\\Windows\\Fonts\\malgun.ttf",
        "C:\\Windows\\Fonts\\YuGothR.ttc",
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/wqy-zenhei/wqy-zenhei.ttc",
    ];
    for path in cjk_candidates.into_iter().filter(|_| with_cjk) {
        if let Ok(font_data) = std::fs::read(path) {
            fonts
                .font_data
                .insert("cjk_font".to_owned(), icon_safe_font_data(font_data, 0).into());
            break;
        }
    }

    // If a custom or system font is selected, place it at index 0.
    // Index 1 (or 0 for default) is bundled_sans, guaranteeing full Vietnamese diacritic coverage.
    let prop = fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default();
    if selected_font_loaded {
        prop.insert(0, "selected_font".to_owned());
        prop.insert(1, "bundled_sans".to_owned());
    } else {
        prop.insert(0, "bundled_sans".to_owned());
    }
    if fonts.font_data.contains_key("vietnamese_font") && !selected_font_loaded {
        prop.push("vietnamese_font".to_owned());
    }
    if fonts.font_data.contains_key("cjk_font") {
        prop.push("cjk_font".to_owned());
    }
    prop.push("lucide_font".to_owned());

    let mono = fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default();
    mono.push("bundled_sans".to_owned());
    if fonts.font_data.contains_key("vietnamese_font") {
        mono.push("vietnamese_font".to_owned());
    }
    if fonts.font_data.contains_key("cjk_font") {
        mono.push("cjk_font".to_owned());
    }
    mono.push("lucide_font".to_owned());

    let semibold = fonts.families.entry(font_family_semibold()).or_default();
    if fonts.font_data.contains_key("selected_font_semibold") {
        semibold.push("selected_font_semibold".to_owned());
    }
    if selected_font_loaded {
        semibold.push("selected_font".to_owned());
    }
    semibold.push("bundled_sans_semibold".to_owned());
    semibold.push("bundled_sans".to_owned());
    semibold.push(EMOJI_FONT.to_owned());
    if fonts.font_data.contains_key("vietnamese_font") {
        semibold.push("vietnamese_font".to_owned());
    }
    if fonts.font_data.contains_key("cjk_font") {
        semibold.push("cjk_font".to_owned());
    }
    semibold.push("lucide_font".to_owned());

    ctx.set_fonts(fonts);
}

const EMOJI_FONT: &str = "noto_emoji";

/// Replace egui's built-in emoji fallback with the bundled Noto Emoji 3.002.
///
/// The built-in copy stops around Unicode 8, so newer emoji such as 🤣 drew as `◻`.
/// The bundled font also maps the U+FE0F variation selector to an empty glyph;
/// before, every "❤️" sent from a phone ended in a `◻`.
fn use_bundled_emoji_font(fonts: &mut egui::FontDefinitions) {
    // Static Regular instance of google/fonts `ofl/notoemoji/NotoEmoji[wght].ttf`,
    /// with the layout tables dropped: emoji sequences are drawn as images.
    const NOTO_EMOJI: &[u8] = include_bytes!("../assets/fonts/NotoEmoji-Regular.ttf");
    const BUILTIN_EMOJI: &str = "NotoEmoji-Regular";
    fonts.font_data.remove(BUILTIN_EMOJI);
    fonts.font_data.insert(
        EMOJI_FONT.to_owned(),
        egui::FontData::from_static(NOTO_EMOJI).into(),
    );
    for family in fonts.families.values_mut() {
        for name in family.iter_mut().filter(|name| *name == BUILTIN_EMOJI) {
            *name = EMOJI_FONT.to_owned();
        }
    }
}

pub(super) fn style_context_menu(ui: &mut egui::Ui, pal: &ThemePalette, width: f32) {
    ui.set_width(width);
    ui.set_min_width(width);
    ui.set_max_width(width);
    ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
    ui.spacing_mut().button_padding = Vec2::new(8.0, 4.0);
    ui.spacing_mut().interact_size.y = 28.0;
    let v = ui.visuals_mut();
    let r = CornerRadius::same(6);
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.hovered.weak_bg_fill = pal.bg_hover;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.hovered.corner_radius = r;
    v.widgets.open.weak_bg_fill = pal.bg_selected;
    v.widgets.open.bg_stroke = Stroke::NONE;
    v.widgets.open.corner_radius = r;
    v.widgets.active.weak_bg_fill = pal.bg_selected;
    v.widgets.active.bg_stroke = Stroke::NONE;
    v.widgets.active.corner_radius = r;
}

pub(super) fn context_menu_item(
    ui: &mut egui::Ui,
    icon: Option<&str>,
    label: &str,
    pal: &ThemePalette,
    is_danger: bool,
) -> egui::Response {
    let w = ui.available_width().clamp(120.0, ui.max_rect().width().max(120.0));
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
    if resp.hovered() {
        let fill = if is_danger {
            pal.soft_tint(pal.danger)
        } else {
            pal.bg_hover
        };
        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    }
    let text_col = if is_danger {
        pal.danger_text
    } else {
        pal.text_primary
    };
    let text_x = if let Some(ic) = icon {
        let ic_col = if is_danger {
            pal.danger_text
        } else {
            pal.text_secondary
        };
        draw_lucide_icon(
            ui.painter(),
            Pos2::new(rect.left() + 14.0, rect.center().y),
            ic,
            13.0,
            ic_col,
        );
        rect.left() + 29.0
    } else {
        rect.left() + 10.0
    };
    ui.painter().text(
        Pos2::new(text_x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        text_col,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub(super) fn context_menu_color_dot_item(
    ui: &mut egui::Ui,
    label: &str,
    dot_col: Color32,
    checked: bool,
    pal: &ThemePalette,
) -> egui::Response {
    let w = ui.available_width().clamp(120.0, ui.max_rect().width().max(120.0));
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    if checked || resp.hovered() {
        let fill = if checked { pal.bg_selected } else { pal.bg_hover };
        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    }
    ui.painter()
        .circle_filled(Pos2::new(rect.left() + 13.0, rect.center().y), 4.0, dot_col);
    ui.painter().text(
        Pos2::new(rect.left() + 26.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        pal.text_primary,
    );
    if checked {
        draw_lucide_icon(
            ui.painter(),
            Pos2::new(rect.right() - 12.0, rect.center().y),
            lucide::CHECK,
            12.0,
            pal.primary,
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub(super) fn context_menu_divider(ui: &mut egui::Ui, pal: &ThemePalette) {
    let w = ui.available_width().clamp(100.0, ui.max_rect().width().max(100.0));
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 6.0), Sense::hover());
    let y = rect.center().y;
    ui.painter().line_segment(
        [Pos2::new(rect.left() + 6.0, y), Pos2::new(rect.right() - 6.0, y)],
        Stroke::new(1.0_f32, pal.border),
    );
}

/// Full-width clickable row with text selection disabled so child labels never steal hover/clicks with an I-beam cursor.
pub fn clickable_row_with_bg(
    ui: &mut egui::Ui,
    hover_fill: Color32,
    min_height: f32,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let bg_idx = ui.painter().add(egui::Shape::Noop);
    let resp = ui
        .scope(|ui| {
            ui.style_mut().interaction.selectable_labels = false;
            ui.horizontal(|ui| {
                ui.set_min_width(ui.available_width());
                ui.set_min_height(min_height);
                add_contents(ui);
            })
            .response
        })
        .inner
        .interact(Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter().set(
            bg_idx,
            egui::Shape::rect_filled(
                resp.rect.expand2(Vec2::new(6.0, 2.0)),
                CornerRadius::same(6),
                hover_fill,
            ),
        );
    }
    resp
}

pub(super) fn clickable_full_row(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    clickable_row_with_bg(ui, pal.bg_hover, 26.0, add_contents)
}
