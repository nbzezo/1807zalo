# Local patches to `egui_glow`

This directory is `egui_glow 0.29.1` from crates.io, wired in through
`[patch.crates-io]` in the root `Cargo.toml`. Everything is identical to the
published crate except the files listed here (the crates.io-only
`Cargo.toml.orig`, `Cargo.lock`, `.cargo_vcs_info.json` and `examples/` were
left out on purpose, and the `[[example]]` table was removed from `Cargo.toml`).

## `src/painter.rs`: sharper glyph alpha

Upstream uploads the font atlas through `FontImage::srgba_pixels(None)`, which
maps rasterized coverage `c` to alpha `c^0.55`. That exponent lifts the faint
anti-aliasing fringe of every glyph (coverage 0.1 becomes alpha 0.28), so small
UI text looks soft or "blurry", most visibly with Segoe UI on Windows.

The patch maps coverage with `2c - c^2` instead (the curve egui adopted as its
default in 0.31): stems stay fully opaque, but the fringe fades quickly, which
gives a tighter, crisper edge. The new `alpha_from_coverage` helper at the end
of the file holds the curve.
