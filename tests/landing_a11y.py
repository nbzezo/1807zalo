#!/usr/bin/env python3
"""Landing page accessibility contracts (UI/UX plan, wave 1, PR-3). Reads files only, no network."""
import re
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1]
LANDING = ROOT / "ctdozlite_landing"
PAGES = ["index.html", "contributors.html", "disclaimer.html", "issues.html", "privacy.html", "google-drive.html"]
FONT_FILES = [
    "be-vietnam-pro-regular.woff2",
    "be-vietnam-pro-semibold.woff2",
    "be-vietnam-pro-bold.woff2",
]
BACKGROUND_TOKENS = ["--bg", "--bg-sunken"]
AA_TEXT = 4.5


def _linear(channel: int) -> float:
    v = channel / 255.0
    return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4


def relative_luminance(hex_color: str) -> float:
    h = hex_color.lstrip("#")
    r, g, b = (int(h[i : i + 2], 16) for i in (0, 2, 4))
    return 0.2126 * _linear(r) + 0.7152 * _linear(g) + 0.0722 * _linear(b)


def contrast_ratio(a: str, b: str) -> float:
    la, lb = relative_luminance(a), relative_luminance(b)
    return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)


def theme_tokens(html: str, theme: str) -> dict:
    """Six-digit hex custom properties declared in `html[data-theme="<theme>"] { ... }`."""
    block = re.search(r'html\[data-theme="%s"\]\s*\{(.*?)\}' % theme, html, re.S)
    if not block:
        return {}
    return {
        name: value.lower()
        for name, value in re.findall(r"(--[a-z0-9-]+)\s*:\s*(#[0-9a-fA-F]{6})\s*;", block.group(1))
    }


class LandingAccessibilityTests(unittest.TestCase):
    def read(self, page: str) -> str:
        return (LANDING / page).read_text(encoding="utf-8")

    def test_every_page_has_focus_ring_skip_link_and_reduced_motion(self):
        for page in PAGES:
            html = self.read(page)
            with self.subTest(page=page):
                self.assertIn(":focus-visible", html)
                self.assertRegex(html, r"outline:\s*2px solid var\(--accent\)")
                self.assertIn("@media (prefers-reduced-motion: reduce)", html)
                self.assertRegex(html, r'<a class="skip-link" href="#main">Bỏ qua tới nội dung</a>')
                self.assertRegex(html, r'<main id="main"')
                self.assertLess(html.index('class="skip-link"'), html.index('<main id="main"'))

    def test_no_third_party_font_hosts(self):
        for page in PAGES:
            html = self.read(page)
            with self.subTest(page=page):
                self.assertNotIn("fonts.googleapis.com", html)
                self.assertNotIn("fonts.gstatic.com", html)
                self.assertIn("font-family: 'Be Vietnam Pro'", html)
                self.assertIn("font-display: swap", html)
                for font in FONT_FILES:
                    self.assertIn(f"assets/fonts/{font}", html)

    def test_self_hosted_fonts_and_licence_are_shipped(self):
        fonts_dir = LANDING / "assets" / "fonts"
        for font in FONT_FILES:
            data = (fonts_dir / font).read_bytes()
            self.assertEqual(data[:4], b"wOF2", font)
        licence = (fonts_dir / "BeVietnamPro-OFL.txt").read_text(encoding="utf-8")
        self.assertIn("SIL OPEN FONT LICENSE", licence.upper())

    def test_text_tokens_meet_aa_on_background_tokens(self):
        for page in PAGES:
            html = self.read(page)
            for theme in ("dark", "light"):
                tokens = theme_tokens(html, theme)
                texts = {k: v for k, v in tokens.items() if k.startswith("--text")}
                backgrounds = {k: tokens[k] for k in BACKGROUND_TOKENS if k in tokens}
                with self.subTest(page=page, theme=theme):
                    self.assertIn("--text", texts)
                    self.assertIn("--bg", backgrounds)
                for t_name, t_hex in texts.items():
                    for b_name, b_hex in backgrounds.items():
                        ratio = contrast_ratio(t_hex, b_hex)
                        with self.subTest(page=page, theme=theme, pair=f"{t_name}/{b_name}"):
                            self.assertGreaterEqual(
                                ratio, AA_TEXT, f"{page} {theme}: {t_name} on {b_name} is {ratio:.2f}:1"
                            )

    def test_contrast_math_reference_values(self):
        self.assertAlmostEqual(contrast_ratio("#ffffff", "#000000"), 21.0, places=2)
        self.assertAlmostEqual(contrast_ratio("#2563eb", "#2563eb"), 1.0, places=6)


if __name__ == "__main__":
    unittest.main()
