# Design System: ctdozlite Landing Page (Atom One Dark Edition)

## 1. Visual Theme & Atmosphere
A refined developer-first aesthetic built on the iconic **Atom One Dark** color palette. Balances technical precision with the warm, ergonomic dark tones that programmers have trusted for a decade.
- **Density:** Daily App Balanced (Score: 6/10)
- **Variance:** Offset Asymmetric (Score: 7/10)
- **Motion:** Fluid CSS & Weighted Springs (Score: 6/10)

## 2. Color Palette & Roles (Atom One Dark + One Light Adaptive)

### Dark Theme (Default — Atom One Dark)
- **Editor Canvas (`#282C34`)** — Primary page background surface.
- **Sunken Deep (`#21252B`)** — Navigation bar, footer, code blocks, sunken areas.
- **Gutter Border (`#181A1F` / `rgba(171, 178, 191, 0.12)`)** — 1px structural dividing lines.
- **Surface Elevation (`#2C313A`)** — Card containers, modal boxes, table headers.
- **Surface Hover (`#353B45`)** — Interactive card hover and raised elements.
- **Foreground Text (`#ABB2BF`)** — Body text, descriptions, secondary copy.
- **Bright Headline (`#DCDFE4` / `#E5E5E6`)** — High-contrast display headlines and active titles.
- **Muted Grey (`#939AA6`)** — Metadata, captions, inactive indicators (≥ 4.6:1 on `--bg`, `--bg-sunken`, `--surface`). The original Atom comment grey `#5C6370` (2.3:1) is too faint for text.
- **One Dark Blue Accent (`#61AFEF`)** — Primary action CTA, focus rings, link accents.
- **One Dark Cyan (`#56B6C2`)** — Benchmark numbers, success metrics, status tags.
- **One Dark Green (`#98C379`)** — OK indicators, terminal prompt success states.

### Light Theme (Atom One Light)
- **Canvas White (`#FAFAFA`)** — Primary background.
- **Surface Light (`#FFFFFF`)** — Cards and containers.
- **Sunken Light (`#EAEAEB`)** — Nav, table headers, code backdrop.
- **Text Primary (`#202227`)** — High-contrast text.
- **Text Secondary (`#383A42`)** — Body copy.
- **Text Muted (`#656870`)** — Captions and metadata (≥ 4.6:1 on every light surface; the old `#A0A1A7` was 2.5:1).
- **One Light Blue Accent (`#4078F2`)** — Primary actions and focus.
- **One Light Cyan (`#0184BC`)** — Metrics and highlights.

## 3. Typography Rules
- **Display, Headlines, Body:** `Be Vietnam Pro` (400 / 600 / 700) — the same family as the desktop app, track-tight (-0.03em) headlines, 1.6 line-height prose.
- **Self-hosted:** woff2 files subset to Latin + Vietnamese live in `assets/fonts/` with the SIL OFL licence (`BeVietnamPro-OFL.txt`), declared with `@font-face` + `font-display: swap`. No request goes to `fonts.googleapis.com` / `fonts.gstatic.com`.
- **Monospace Engine:** system monospace stack (`ui-monospace`, `SF Mono`, `Cascadia Mono`, `Consolas`, `Liberation Mono`) — commands, CLI snippets, hex values, file trees, table metrics.

## 4. Component Stylings
- **Buttons:**
  - *Primary:* Solid Atom Blue (`#61AFEF` dark / `#4078F2` light), off-black or white text, 8px border-radius, zero neon bloom.
  - *Ghost / Secondary:* Surface fill with subtle border, hover state shifts to Surface Hover (`#353B45`).
- **Cards & Surfaces:**
  - 1px border using One Dark gutter tones (`#181A1F` or border wire).
  - Subtle dark shadows (`0 32px 70px -28px rgba(0, 0, 0, 0.65)`).
- **Code & Terminal:**
  - Background set to Sunken Deep (`#21252B`), code styled with Atom One Dark syntax highlights (Cyan `$`, Blue commands, Green OK tags).

## 5. Accessibility Rules
- **Contrast:** every `--text*` token reaches ≥ 4.5:1 on `--bg` and `--bg-sunken` in both themes (checked by `tests/landing_a11y.py`).
- **Focus ring:** `a`, `button`, `summary`, form fields and `[tabindex]` show `outline: 2px solid var(--accent); outline-offset: 2px` on `:focus-visible`.
- **Skip link:** each page starts with `<a class="skip-link" href="#main">Bỏ qua tới nội dung</a>`, visible only on focus; the content wrapper is `<main id="main" tabindex="-1">`.
- **Reduced motion:** each page carries a `@media (prefers-reduced-motion: reduce)` block that drops transitions, animations and smooth scrolling.
- **Pending:** aligning the landing accent with the app blue (`#2563EB` dark / `#0068FF` light) needs a visual review first; the light accent `#4078F2` used as link text is 3.9:1 on `--bg` and should get a darker text variant in that step.
