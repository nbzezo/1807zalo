# 1807zalo

**[Tiếng Việt](../../README.md)** · **[English](README_EN.md)** · **[한국어](README_KO.md)** · **[日本語](README_JA.md)** · **[简体中文](README_ZH.md)**

[![Release](https://img.shields.io/github/v/release/nbzezo/1807zalo?label=release)](https://github.com/nbzezo/1807zalo/releases/latest)
[![CI](https://github.com/nbzezo/1807zalo/actions/workflows/ci.yml/badge.svg)](https://github.com/nbzezo/1807zalo/actions/workflows/ci.yml)
[![Website](https://img.shields.io/badge/website-nbzezo.github.io%2F1807zalo-0068FF.svg)](https://nbzezo.github.io/1807zalo/)
[![Platform](https://img.shields.io/badge/platform-Windows-blue.svg)](https://github.com/nbzezo/1807zalo/releases/latest)
[![Rust](https://img.shields.io/badge/rust-stable-orange.svg)](https://www.rust-lang.org/)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](../../LICENSE-MIT)

A Zalo desktop client written in **Rust** (GPUI, with a terminal UI in `ratatui`). It talks directly to the Zalo Web/PC APIs and WebSocket: **no Electron, no Chromium, no Node.js**. Besides messaging, it has **Notes** and **Tasks** linked to conversations.

`1807zalo` is an independent fork of [`ctdoteam1110/ctdozlite`](https://github.com/ctdoteam1110/ctdozlite) (formerly `ctdozlite`, renamed in `v0.3.0`). The app interface and the linked documents are in Vietnamese.

- **Download:** [Latest release](https://github.com/nbzezo/1807zalo/releases/latest) · [Install guide](../CAI_DAT.md) · [Quick start](../BAT_DAU_NHANH.md)
- **Before opening an issue:** [Features & limits](../TINH_NANG.md) · [Known issues](../DA_BIET.md) · [Troubleshooting](../KHAC_PHUC_SU_CO.md)

> [!CAUTION]
> **Disclaimer:** This project is for education and protocol interoperability research only. It is **non-commercial** (no fees, no ads, no data collection) and **not affiliated with VNG / Zalo**. See [Legal & acknowledgements](#legal--acknowledgements).

## Screenshots

| Messages | Notes |
| :---: | :---: |
| ![Group chat with the group info panel on the right](../assets/screenshots/chat.png) | ![Notes board in grid view with labels and quick note box](../assets/screenshots/ghi-chu.png) |

<sub>Captured from `v0.13.3` on Windows 11, light mode. Names, avatars and content are blurred.</sub>

## What's new

Latest release: **[`v0.13.3`](https://github.com/nbzezo/1807zalo/releases/tag/v0.13.3)** (2026-12-21). Full history in the [CHANGELOG](../../CHANGELOG.md) (Vietnamese).

- **`0.13.x`**: Tasks get a **Board** view (drag cards between To do / In progress / Waiting / Done), quick add understands natural phrases ("3pm tomorrow", "next Friday", in Vietnamese), multi-select, right-click menu, `Ctrl+J` from any screen. The message connection reconnects on its own when it stalls; actions no longer land on another account if you switch accounts midway; logs no longer record sensitive data.
- **`0.12.0`**: Sticky-Notes style notes: 12 paper colours, actions right on the card, undo, filters, drag-and-drop ordering, pin a note to the screen as its own window, `Ctrl+Shift+N` from any screen.
- **`0.11.0`**: Smoother scrolling in long conversations (only messages near the viewport are drawn), "Load more" reads page by page, clicking a quote opens the original even if it is not loaded yet, in-chat search also covers older messages saved on disk.
- **`0.6.0` – `0.10.0`**: Added **Notes** and **Tasks / Appointments** (list, day/week/month calendar, reminders, labels shared with conversations), floating detail windows, start with Windows, a "What's new" dialog after updating, sent messages appear at once with a "Sending…" state.
- **`0.3.0` – `0.5.0`**: Renamed to `1807zalo` with a new logo, system font, conversation density, collapsible navigation bar, a consistent type scale, shortcuts (`Ctrl+K`, `Ctrl+/`), screen reader support.

**Coming next** (merged into `main`, not released yet): a banner when the connection drops with a "Retry" button, proxy applied to the message connection too, file downloads with progress, a Cancel button and resume on flaky networks, messages sent in order and not lost when the app closes.

## Features

- **Messaging:** 1-1 chats, groups, My Cloud; reply with quote, forward, reactions, pin, recall, edit, polls, `@mentions`, scheduled messages, per-account auto-reply; paste images with `Ctrl+V`; preview PDF, Word, Excel, PowerPoint, CSV, archives and source code.
- **Notes:** Text or checklist, colours, pin, labels, image and file attachments, create from a message, reminders, archive, trash, pin to screen.
- **Tasks & appointments:** List by due date, Board view, day/week/month calendar, priority, labels, recurring tasks, reminders, linked to a conversation and its source message.
- **History & search:** Sync history from your phone (pure-Rust Sync V2, with Sync V1 as fallback), a separate SQLite database per account, accent-insensitive Vietnamese search (SQLite FTS5).
- **Multiple accounts:** Data, downloads and actions are kept per account; switch accounts without logging out.
- **1-1 voice & video calls:** Audio with `cpal` + `opus`, H.264 video, no `ZaloCall.exe` needed.
- **Security:** Login session encrypted on disk (DPAPI on Windows), PIN lock (`Ctrl+L`), auto-lock when idle, hide notification content.
- **Automation:** Local REST/MCP (unread messages, send messages, send files, scheduled messages), Rhai scripts, Telegram ↔ Zalo bridge, AI assistant with an LLM endpoint of your choice.
- **Interface:** Light/dark, system font, three density levels, keyboard shortcuts (`Ctrl+/` lists them all), NVDA/Narrator support; self-updates from GitHub Releases.

Status of each feature: [docs/TINH_NANG.md](../TINH_NANG.md).

## Installation

Download from **[GitHub Releases](https://github.com/nbzezo/1807zalo/releases/latest)** (Windows 10/11, x86_64):

| File | Use |
| :--- | :--- |
| `1807zalo-<version>-setup-windows-x86_64.exe` | Installer: adds a Start menu shortcut and an uninstaller |
| `1807zalo-<version>-portable-windows-x86_64.exe` | Portable, runs without installing |
| `1807zalo-<version>-portable-windows-x86_64.zip` | Portable, zipped with the licence files |
| `SHA256SUMS.txt` | Checksums to verify the downloads |

Verify a checksum in PowerShell:

```powershell
Get-FileHash .\1807zalo-0.13.3-setup-windows-x86_64.exe -Algorithm SHA256
```

Once installed, the app checks GitHub Releases for new versions (Settings → App version).

> [!NOTE]
> Releases are Windows only. Linux (`.deb`, `.rpm`, `.AppImage`, `.tar.gz`) and macOS (`.dmg`) packages are not published; you can build from source as shown below.

### Common command-line options

| Command | What it does |
| :--- | :--- |
| `1807zalo` | Open the desktop UI (default) |
| `1807zalo --tui --qr` | Open the terminal UI and log in with a QR code |
| `1807zalo --data-dir <folder>` | Use a separate folder for the session, data, media and cache |
| `1807zalo --print-data-dir` | Print the data folder in use |
| `1807zalo --proxy <url>` | Connect through an HTTP or SOCKS5 proxy |
| `1807zalo --check-update` | Check for a new version |
| `1807zalo --dev` | Show the network diagnostics panel |
| `1807zalo --logout` | Log out and delete the session stored on this machine |
| `1807zalo --version` | Print the version |

Shortcuts and other options: [docs/HUONG_DAN_SU_DUNG.md](../HUONG_DAN_SU_DUNG.md).

<details>
<summary><b>Build from source</b></summary>

You need **Rust stable**, **CMake 3.15+** and a C/C++ compiler (to build `libopus` and `sqlite3` statically). With CMake 4.x, set `CMAKE_POLICY_VERSION_MINIMUM=3.5`.

Windows (PowerShell):

```powershell
git clone https://github.com/nbzezo/1807zalo.git
cd 1807zalo
$env:CMAKE_POLICY_VERSION_MINIMUM = "3.5"
cargo build --release --locked --bin 1807zalo
```

Output: `target\release\1807zalo.exe`.

Linux (Ubuntu/Debian), not tested regularly:

```bash
sudo apt install -y build-essential cmake pkg-config libclang-dev libasound2-dev libxcb-render0-dev \
  libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev libgtk-3-dev zenity xclip wl-clipboard
CMAKE_POLICY_VERSION_MINIMUM=3.5 cargo build --release --locked --bin 1807zalo
```

Checks to run before sending a PR:

```bash
python -B scripts/check_invariants.py
cargo test --locked
cargo clippy --all-targets -- -D warnings
```

</details>

## Security & privacy

> [!CAUTION]
> - `session.json` (encrypted with `session_vault`) holds the login session `zpw_sek`, `zpw_enk` and the IMEI. **Never send, attach to an issue or commit** `session.json`, `*.db`, `app_settings.json` or `*.log`. If one leaks, open Zalo on your phone → *Settings → Account and security → Login history* and log that device out. Details: [SESSION_SECURITY.md](../../SESSION_SECURITY.md).
> - The app only connects to Zalo servers and GitHub (to check for updates). Chat content reaches a third party only if you turn on the **AI assistant** or the **Telegram ↔ Zalo bridge** yourself.

## Documentation

All documents are in Vietnamese.

| Document | Contents |
| :--- | :--- |
| [Features & limits](../TINH_NANG.md) | Actual status of each feature |
| [Install](../CAI_DAT.md) · [Usage](../HUONG_DAN_SU_DUNG.md) · [Backup](../HUONG_DAN_SAO_LUU_ZALO.md) | Installation, SHA-256 check, shortcuts, command-line options, data backup |
| [Architecture](../KIEN_TRUC_HE_THONG.md) · [Protocol](../GIAO_THUC_ZALO.md) · [UI design](../DESIGN.md) | UI/worker flow, SQLite WAL, parameter encryption, colours and type scale |
| [Troubleshooting](../KHAC_PHUC_SU_CO.md) · [Telegram bridge](../CAU_TELEGRAM_ZALO.md) | Common error codes, bridge setup |
| [AGENTS.md](../../AGENTS.md) · [SESSION_SECURITY.md](../../SESSION_SECURITY.md) | Contribution rules, security and automated checks |

## Legal & acknowledgements

`1807zalo` thanks **VNG Corporation** and the **Zalo** team for building a messaging platform used by tens of millions of people in Vietnam.

- **No trademark ownership, no redistribution of original code:** The app is an independent rewrite in Rust for protocol interoperability research. The project does not own the `Zalo` trademark (used only to describe compatibility) and does not ship any Zalo binaries or original assets.
- **Third-party assets:** The image set in `src/assets/ami_fat_cat/` belongs to its original artist and will be removed as soon as the owner asks.
- **Response within 72 hours:** Any legitimate request (removal, renaming, content changes) sent through [GitHub Issues](https://github.com/nbzezo/1807zalo/issues) gets a response within 72 hours.

**Upstream credit:** The core (protocol, voice/video calls, history sync, `egui` UI, REST/MCP) comes from [`ctdozlite`](https://github.com/ctdoteam1110/ctdozlite), built by **TIPC1110**, **Đỗ Trung Thành** and more than 100 contributors. Full list: [ctdozlite contributors](https://ctdozlite.ctdo.net/contributors.html).

## License

Dual-licensed under **[MIT](../../LICENSE-MIT) OR [Apache-2.0](../../LICENSE-APACHE)**.
