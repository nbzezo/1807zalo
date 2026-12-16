#!/usr/bin/env python3
"""Render the 1807zalo app icon (PNG, small glyph PNG and multi-size ICO) from geometry.

Design: a rounded tile in the Cisco blue palette (sky #00BCEB to deep #005A9C) carrying a
rhythm of rounded vertical bars, a nod to Cisco's network-signal mark, above the bold
"1807" wordmark. Sizes of 32 px and below drop the wordmark and enlarge the bars so the
icon stays legible in the taskbar, tray and title bar.

Usage: python3 scripts/generate_logo.py --font /path/to/Inter-Bold.otf [--out src/assets] [--preview p.png]
"""

from __future__ import annotations

import argparse
import pathlib

from PIL import Image, ImageDraw, ImageFont

SKY = (0, 188, 235)
DEEP = (0, 90, 156)
WHITE = (255, 255, 255, 255)
BAR_HEIGHTS = (0.34, 0.58, 0.82, 1.0, 0.82, 0.58, 0.34)
MASTER = 1024


def gradient_tile(size: int, radius: float) -> Image.Image:
    """Diagonal sky-to-deep gradient clipped to a rounded square."""
    grad = Image.new("RGBA", (size, size))
    px = grad.load()
    for y in range(size):
        for x in range(size):
            t = min(1.0, max(0.0, (x * 0.35 + y * 0.65) / size))
            px[x, y] = tuple(int(SKY[i] + (DEEP[i] - SKY[i]) * t) for i in range(3)) + (255,)
    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, size - 1, size - 1), radius=radius, fill=255)
    tile = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    tile.paste(grad, (0, 0), mask)
    return tile


def draw_bars(draw: ImageDraw.ImageDraw, cx: float, base_y: float, max_h: float, bar_w: float, gap: float) -> None:
    n = len(BAR_HEIGHTS)
    total = n * bar_w + (n - 1) * gap
    x = cx - total / 2
    for h in BAR_HEIGHTS:
        top = base_y - max_h * h
        draw.rounded_rectangle((x, top, x + bar_w, base_y), radius=bar_w / 2, fill=WHITE)
        x += bar_w + gap


def render(size: int, font_path: str, with_wordmark: bool) -> Image.Image:
    s = MASTER
    img = gradient_tile(s, radius=s * 0.225)
    draw = ImageDraw.Draw(img)
    if with_wordmark:
        draw_bars(draw, s / 2, s * 0.54, s * 0.34, s * 0.056, s * 0.040)
        font = ImageFont.truetype(font_path, int(s * 0.255))
        text = "1807"
        box = draw.textbbox((0, 0), text, font=font)
        tw = box[2] - box[0]
        draw.text(((s - tw) / 2 - box[0], s * 0.615 - box[1]), text, font=font, fill=WHITE)
    else:
        draw_bars(draw, s / 2, s * 0.74, s * 0.50, s * 0.082, s * 0.050)
    return img.resize((size, size), Image.LANCZOS)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--font", required=True, help="Bold sans-serif font for the wordmark")
    parser.add_argument("--out", default="src/assets", help="Output folder")
    parser.add_argument("--preview", help="Optional path for a size-comparison preview PNG")
    args = parser.parse_args()
    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)

    full = render(256, args.font, True)
    full.save(out / "app_icon.png")
    render(128, args.font, False).save(out / "app_icon_small.png")

    frames = {sz: render(sz, args.font, sz > 32) for sz in (16, 24, 32, 48, 64, 128, 256)}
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
