#!/usr/bin/env python3
"""Render the 1807zalo app icon (PNG, small glyph PNG and multi-size ICO) from geometry.

Design ("Voice Wave", Ocean Pearl palette): a rounded tile with a diagonal sky-to-deep-blue
gradient and a soft top-left glow carries a white, pearl-tinted chat bubble. Inside the bubble,
"1807" is drawn as a voice-message waveform: vertical rounded bars sampled from a heavy font,
with jittered tips, quiet bars between the digits and fading tails on both ends. All bars share
one continuous cyan-to-navy gradient. Sizes of 48 px and below drop the digits and show a short
six-bar voice glyph inside the bubble so the icon stays legible in the taskbar, tray and title bar.

Everything is drawn at 2x the 1024 master and downsampled with Lanczos for anti-aliasing.

Requires Pillow and numpy.
Usage: python3 scripts/generate_logo.py --font /path/to/InterDisplay-Black.otf [--out src/assets] [--preview p.png]
"""

from __future__ import annotations

import argparse
import pathlib
import random

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

MASTER = 1024
SS = 2  # supersampling factor
TILE_RADIUS = 230

TILE_STOPS = ((0.0, "#22A6FF"), (0.5, "#0068FF"), (1.0, "#0A3BA8"))
GLOW = "#B5E6FF"
BUBBLE_STOPS = ((0.0, "#FFFFFF"), (1.0, "#E8F4FF"))
BAR_STOPS = ((0.0, "#19B4F5"), (0.5, "#0068FF"), (1.0, "#0A2A7A"))
SHADOW = "#002C6E"

# Waveform layout (master coordinates).
WAVE_X0, WAVE_X1, WAVE_CY, WAVE_H = 240, 790, 480, 265
BAR_PITCH, BAR_W, TIP_JITTER, SEED = 19, 11, 22, 5
LEAD, TRAIL = (46, 26), (50, 28)
GLYPH_HEIGHTS = (0.35, 0.7, 1.0, 0.55, 0.85, 0.4)


def hex_rgb(c: str) -> tuple[int, int, int]:
    return tuple(int(c[i : i + 2], 16) for i in (1, 3, 5))


def ramp(t: np.ndarray, stops) -> np.ndarray:
    """Map a 0..1 field to RGB through multi-stop linear interpolation."""
    pos = [p for p, _ in stops]
    cols = np.array([hex_rgb(c) for _, c in stops], dtype=np.float64)
    out = np.stack([np.interp(t, pos, cols[:, ch]) for ch in range(3)], axis=-1)
    return out.astype(np.uint8)


def linear_field(n: int, p1: tuple[float, float], p2: tuple[float, float]) -> np.ndarray:
    """Projection of each pixel onto the p1->p2 axis, clamped to 0..1 (SVG linearGradient)."""
    ys, xs = np.mgrid[0:n, 0:n].astype(np.float64) / SS
    dx, dy = p2[0] - p1[0], p2[1] - p1[1]
    t = ((xs - p1[0]) * dx + (ys - p1[1]) * dy) / (dx * dx + dy * dy)
    return np.clip(t, 0.0, 1.0)


def fill(n: int, rgb: np.ndarray, mask: Image.Image, opacity: float = 1.0) -> Image.Image:
    layer = Image.fromarray(rgb, "RGB").convert("RGBA")
    alpha = mask if opacity >= 1.0 else mask.point(lambda v: int(v * opacity))
    layer.putalpha(alpha)
    return layer


def solid(n: int, color: str, mask: Image.Image, opacity: float) -> Image.Image:
    rgb = np.empty((n, n, 3), dtype=np.uint8)
    rgb[:] = hex_rgb(color)
    return fill(n, rgb, mask, opacity)


def drop_shadow(n: int, mask: Image.Image, dy: float, sigma: float, opacity: float) -> Image.Image:
    shifted = Image.new("L", (n, n), 0)
    shifted.paste(mask, (0, int(dy * SS)))
    return solid(n, SHADOW, shifted.filter(ImageFilter.GaussianBlur(sigma * SS)), opacity)


def s(v: float) -> float:
    return v * SS


def bubble_mask(n: int, x0: float, y0: float, x1: float, y1: float, r: float) -> Image.Image:
    """Rounded-rectangle chat bubble with a short tail at the bottom left."""
    m = Image.new("L", (n, n), 0)
    d = ImageDraw.Draw(m)
    d.rounded_rectangle((s(x0), s(y0), s(x1), s(y1)), radius=s(r), fill=255)
    tx = x0 + r * 0.9
    d.polygon([(s(tx + 90), s(y1 - 2)), (s(tx - 10), s(y1 + 95)), (s(tx + 10), s(y1 - 2))], fill=255)
    return m


def pill(d: ImageDraw.ImageDraw, x: float, a: float, b: float, w: float) -> None:
    if b - a < w:
        mid = (a + b) / 2
        a, b = mid - w / 2, mid + w / 2
    d.rounded_rectangle((s(x - w / 2), s(a), s(x + w / 2), s(b)), radius=s(w / 2), fill=255)


def glyph_columns(font_path: str, pitch: float) -> list[tuple[float, list[list[int]]]]:
    """Sample the ink of "1807" per bar column, fitted into the waveform box."""
    probe = ImageFont.truetype(font_path, 400)
    box = ImageDraw.Draw(Image.new("L", (1, 1))).textbbox((0, 0), "1807", font=probe)
    scale = min((WAVE_X1 - WAVE_X0) / (box[2] - box[0]), WAVE_H / (box[3] - box[1]))
    font = ImageFont.truetype(font_path, int(400 * scale))
    img = Image.new("L", (MASTER, MASTER), 0)
    draw = ImageDraw.Draw(img)
    box = draw.textbbox((0, 0), "1807", font=font)
    tw, th = box[2] - box[0], box[3] - box[1]
    draw.text(((WAVE_X0 + WAVE_X1) / 2 - tw / 2 - box[0], WAVE_CY - th / 2 - box[1]), "1807", font=font, fill=255)
    px = img.load()
    cols = []
    x = float(WAVE_X0)
    while x <= WAVE_X1:
        c = min(MASTER - 1, int(x))
        runs, on_prev, start = [], False, 0
        for y in range(MASTER):
            on = px[c, y] > 128
            if on and not on_prev:
                start = y
            if not on and on_prev:
                runs.append([start, y])
            on_prev = on
        merged: list[list[int]] = []
        for r in runs:
            if merged and r[0] - merged[-1][1] < 12:
                merged[-1][1] = r[1]
            else:
                merged.append(r)
        cols.append((x, [r for r in merged if r[1] - r[0] >= 8]))
        x += pitch
    return cols


def wave_mask(n: int, font_path: str) -> Image.Image:
    m = Image.new("L", (n, n), 0)
    d = ImageDraw.Draw(m)
    rnd = random.Random(SEED)
    for x, runs in glyph_columns(font_path, BAR_PITCH):
        if runs:
            top = min(r[0] for r in runs)
            bot = max(r[1] for r in runs)
            for a, b in runs:
                a = a - rnd.uniform(0, TIP_JITTER) if a == top else a
                b = b + rnd.uniform(0, TIP_JITTER) if b == bot else b
                pill(d, x, a, b, BAR_W)
        else:
            h = rnd.uniform(14, 46)  # quiet bar between digits
            pill(d, x, WAVE_CY - h / 2, WAVE_CY + h / 2, BAR_W)
    for k, h in enumerate(LEAD, 1):
        pill(d, WAVE_X0 - k * BAR_PITCH, WAVE_CY - h / 2, WAVE_CY + h / 2, BAR_W)
    for k, h in enumerate(TRAIL, 1):
        pill(d, WAVE_X1 + k * BAR_PITCH, WAVE_CY - h / 2, WAVE_CY + h / 2, BAR_W)
    return m


def glyph_mask(n: int) -> Image.Image:
    """Six-bar voice glyph for small sizes."""
    m = Image.new("L", (n, n), 0)
    d = ImageDraw.Draw(m)
    w, gap, max_h, cx, cy = 64, 40, 400, 512, 470
    x = cx - (len(GLYPH_HEIGHTS) * w + (len(GLYPH_HEIGHTS) - 1) * gap) / 2
    for h in GLYPH_HEIGHTS:
        length = max_h * h
        d.rounded_rectangle((s(x), s(cy - length / 2), s(x + w), s(cy + length / 2)), radius=s(w / 2), fill=255)
        x += w + gap
    return m


def render_master(font_path: str, with_wordmark: bool) -> Image.Image:
    n = MASTER * SS
    img = Image.new("RGBA", (n, n), (0, 0, 0, 0))

    tile = Image.new("L", (n, n), 0)
    ImageDraw.Draw(tile).rounded_rectangle((0, 0, n - 1, n - 1), radius=s(TILE_RADIUS), fill=255)
    img.alpha_composite(fill(n, ramp(linear_field(n, (0, 0), (MASTER, MASTER)), TILE_STOPS), tile))

    # Soft top-left glow: radial, opacity .55 at the centre fading to 0 at 60 % of 0.9 * size.
    ys, xs = np.mgrid[0:n, 0:n].astype(np.float64) / SS
    dist = np.hypot(xs - 0.25 * MASTER, ys - 0.10 * MASTER) / (0.9 * MASTER)
    glow = np.clip(1.0 - dist / 0.6, 0.0, 1.0) * 0.55
    glow_mask = Image.fromarray((glow * 255).astype(np.uint8), "L")
    glow_mask = Image.fromarray(np.minimum(np.asarray(glow_mask), np.asarray(tile)), "L")
    img.alpha_composite(solid(n, GLOW, glow_mask, 1.0))

    border = Image.new("L", (n, n), 0)
    ImageDraw.Draw(border).rounded_rectangle(
        (s(5), s(5), n - 1 - s(5), n - 1 - s(5)), radius=s(TILE_RADIUS - 5), outline=255, width=int(s(5))
    )
    img.alpha_composite(solid(n, "#FFFFFF", border, 0.18))

    if with_wordmark:
        bub = bubble_mask(n, 118, 190, 906, 770, 150)
        bub_y = (190, 865)
        content = wave_mask(n, font_path)
    else:
        bub = bubble_mask(n, 130, 170, 894, 770, 170)
        bub_y = (170, 865)
        content = glyph_mask(n)

    img.alpha_composite(drop_shadow(n, bub, dy=22, sigma=26, opacity=0.40))
    img.alpha_composite(fill(n, ramp(linear_field(n, (0, bub_y[0]), (0, bub_y[1])), BUBBLE_STOPS), bub))
    img.alpha_composite(drop_shadow(n, content, dy=3, sigma=3, opacity=0.18))
    img.alpha_composite(fill(n, ramp(linear_field(n, (180, 330), (840, 640)), BAR_STOPS), content))
    return img


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--font", required=True, help="Heavy sans-serif font sampled for the 1807 waveform")
    parser.add_argument("--out", default="src/assets", help="Output folder")
    parser.add_argument("--preview", help="Optional path for a size-comparison preview PNG")
    args = parser.parse_args()
    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)

    full = render_master(args.font, True)
    glyph = render_master(args.font, False)

    def at(size: int) -> Image.Image:
        return (full if size > 48 else glyph).resize((size, size), Image.LANCZOS)

    at(256).save(out / "app_icon.png")
    glyph.resize((128, 128), Image.LANCZOS).save(out / "app_icon_small.png")

    frames = {sz: at(sz) for sz in (16, 24, 32, 48, 64, 128, 256)}
    frames[256].save(
        out / "app_icon.ico",
        format="ICO",
        sizes=[(sz, sz) for sz in frames],
        append_images=[frames[sz] for sz in frames if sz != 256],
    )
    if not args.preview:
        return
    preview = Image.new("RGBA", (256 + 128 + 64 + 48 + 32 + 16 + 7 * 16, 276), (245, 247, 250, 255))
    x = 10
    for sz in (256, 128, 64, 48, 32, 16):
        preview.paste(frames[sz], (x, 10 + (256 - sz)), frames[sz])
        x += sz + 16
    preview.save(args.preview)


if __name__ == "__main__":
    main()
