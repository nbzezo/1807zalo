#!/usr/bin/env python3
"""Render the 1807zalo app icon (PNG, small glyph PNG and multi-size ICO) from the Zalo logo.

Design ("Copper Zalo"): the official blue Zalo app logo (rounded tile, white speech bubble,
"Zalo" wordmark) recoloured to a copper-orange brand palette. Every coloured pixel keeps its
saturation and shading; its hue moves from Zalo blue to orange and its value follows a diagonal
ramp, so the tile runs from a warm orange (#DA4C00) at the top-left to deep copper at the
bottom-right. White pixels (bubble) are untouched.

Sizes of 48 px and below use a glyph variant: the wordmark is replaced by a single enlarged "Z"
taken from the same wordmark, so the icon stays legible in the taskbar, tray and title bar.

Requires Pillow and numpy.
Usage: python3 scripts/generate_logo.py --source /path/to/zalo_logo_blue.png [--out src/assets] [--preview p.png]
"""

from __future__ import annotations

import argparse
import pathlib

import numpy as np
from PIL import Image

SOURCE_HUE = 215.5  # Zalo blue #0068FF
TARGET_HUE = 22.0
HUE_DRIFT = -6.0  # extra hue shift towards red at the bottom-right corner
VALUE_TOP_LEFT, VALUE_BOTTOM_RIGHT = 0.92, 0.62

# Wordmark search band, as fractions of the source size (inside the white bubble).
WORD_X0, WORD_X1, WORD_Y0, WORD_Y1 = 0.21, 0.95, 0.30, 0.60
GLYPH_HEIGHT = 0.46  # enlarged "Z" height as a fraction of the icon size
GLYPH_CENTER = (0.55, 0.42)  # visual centre of the bubble
ICO_SIZES = (16, 24, 32, 48, 64, 128, 256)


def to_hsv(rgb: np.ndarray) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    mx, mn = rgb.max(-1), rgb.min(-1)
    delta = mx - mn
    r, g, b = rgb[..., 0], rgb[..., 1], rgb[..., 2]
    h = np.zeros_like(mx)
    has = delta > 1e-6
    is_r = has & (mx == r)
    is_g = has & (mx == g) & ~is_r
    is_b = has & ~is_r & ~is_g
    h[is_r] = ((g - b)[is_r] / delta[is_r]) % 6
    h[is_g] = (b - r)[is_g] / delta[is_g] + 2
    h[is_b] = (r - g)[is_b] / delta[is_b] + 4
    s = np.where(mx > 0, delta / np.maximum(mx, 1e-6), 0)
    return h / 6, s, mx


def to_rgb(h: np.ndarray, s: np.ndarray, v: np.ndarray) -> np.ndarray:
    i = np.floor(h * 6).astype(int) % 6
    f = h * 6 - np.floor(h * 6)
    p, q, t = v * (1 - s), v * (1 - f * s), v * (1 - (1 - f) * s)
    return np.stack(
        [
            np.choose(i, [v, q, p, p, t, v]),
            np.choose(i, [t, v, v, q, p, p]),
            np.choose(i, [p, p, t, v, v, q]),
        ],
        -1,
    )


def recolor(src: Image.Image) -> Image.Image:
    arr = np.asarray(src.convert("RGBA")).astype(np.float32) / 255
    rgb, alpha = arr[..., :3], arr[..., 3:]
    h, s, v = to_hsv(rgb)
    rows, cols = v.shape
    yy, xx = np.mgrid[0:rows, 0:cols]
    diag = (xx / cols + yy / rows) / 2  # 0 at top-left, 1 at bottom-right
    hue = (h + (TARGET_HUE - SOURCE_HUE + HUE_DRIFT * diag) / 360) % 1
    scale = VALUE_TOP_LEFT + (VALUE_BOTTOM_RIGHT - VALUE_TOP_LEFT) * diag
    value = np.clip(v * (1 - s * (1 - scale)), 0, 1)
    out = np.concatenate([to_rgb(hue, s, value), alpha], -1)
    return Image.fromarray((out * 255).round().astype(np.uint8), "RGBA")


def glyph_variant(full: Image.Image) -> Image.Image:
    """Replace the wordmark with one enlarged "Z" cut from it."""
    n = full.width
    arr = np.asarray(full).copy()
    x0, x1 = int(WORD_X0 * n), int(WORD_X1 * n)
    y0, y1 = int(WORD_Y0 * n), int(WORD_Y1 * n)
    band = arr[y0:y1, x0:x1].astype(np.int32)
    ink = (band[..., :3].max(-1) - band[..., :3].min(-1)) > 40
    cols = np.flatnonzero(ink.any(0))
    rows = np.flatnonzero(ink.any(1))
    if cols.size == 0 or rows.size == 0:
        raise SystemExit("wordmark not found in the source logo")
    gaps = np.flatnonzero(np.diff(cols) > 1)
    z_right = cols[gaps[0]] if gaps.size else cols[-1]
    z_box = (x0 + cols[0], y0 + rows[0], x0 + z_right + 1, y0 + rows[-1] + 1)
    z_letter = full.crop(z_box)

    # Erase the wordmark: the bubble behind it is pure white.
    erase = band.copy()
    erase[..., :3][ink | ((band[..., :3].min(-1) < 250) & (band[..., 3] > 0))] = 255
    arr[y0:y1, x0:x1] = erase.astype(np.uint8)
    out = Image.fromarray(arr, "RGBA")

    height = int(GLYPH_HEIGHT * n)
    width = round(z_letter.width * height / z_letter.height)
    z_big = z_letter.resize((width, height), Image.LANCZOS)
    cx, cy = int(GLYPH_CENTER[0] * n), int(GLYPH_CENTER[1] * n)
    out.alpha_composite(z_big, (cx - width // 2, cy - height // 2))
    return out


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--source", required=True, help="Official blue Zalo app logo (square PNG with alpha)")
    parser.add_argument("--out", default="src/assets", help="Output folder")
    parser.add_argument("--preview", help="Optional path for a size-comparison preview PNG")
    args = parser.parse_args()
    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)

    full = recolor(Image.open(args.source))
    glyph = glyph_variant(full)

    def at(size: int) -> Image.Image:
        return (full if size > 48 else glyph).resize((size, size), Image.LANCZOS)

    at(256).save(out / "app_icon.png", optimize=True)
    glyph.resize((128, 128), Image.LANCZOS).save(out / "app_icon_small.png", optimize=True)

    frames = {sz: at(sz) for sz in ICO_SIZES}
    frames[256].save(
        out / "app_icon.ico",
        format="ICO",
        sizes=[(sz, sz) for sz in frames],
        append_images=[frames[sz] for sz in frames if sz != 256],
    )
    if not args.preview:
        return
    sizes = (256, 128, 64, 48, 32, 16)
    preview = Image.new("RGBA", (sum(sizes) + 16 * (len(sizes) + 1), 276), (245, 247, 250, 255))
    x = 16
    for sz in sizes:
        preview.alpha_composite(at(sz), (x, (276 - sz) // 2))
        x += sz + 16
    preview.save(args.preview)


if __name__ == "__main__":
    main()
