# Local patches to `egui_glow`

This directory is `egui_glow 0.29.1` from crates.io, wired in through
`[patch.crates-io]` in the root `Cargo.toml`. Everything is identical to the
published crate except the files listed here (the crates.io-only
`Cargo.toml.orig`, `Cargo.lock`, `.cargo_vcs_info.json` and `examples/` were
left out on purpose, and the `[[example]]` table was removed from `Cargo.toml`).

## `src/painter.rs`: theme-aware glyph alpha

Upstream uploads the font atlas through `FontImage::srgba_pixels(None)`, which
maps rasterized coverage `c` to alpha `c^0.55`. That exponent lifts the faint
anti-aliasing fringe of every glyph (coverage 0.1 becomes alpha 0.28), so small
UI text looks soft or "blurry", most visibly with Segoe UI on Windows.

The patch follows the per-theme defaults egui adopted in 0.32
(`AlphaFromCoverage::LIGHT_MODE_DEFAULT` / `DARK_MODE_DEFAULT`):

- light mode (dark text on light surfaces): linear, `alpha = c`. Boosting the
  fringe here makes dark glyphs look smeared because blending happens in gamma
  space;
- dark mode (light text on dark surfaces): `2c - c^2`, which keeps thin light
  strokes solid with a tight edge.

The app selects the curve with `painter::set_light_mode_text(bool)`. Each
painter keeps the quantized coverage of its font atlases and re-uploads them
on the next frame when the curve changes, so switching themes needs no font
reload. `alpha_from_coverage_for` at the end of the file holds the curves.
