# 1807zalo

**[Tiếng Việt](../../README.md)** · **[English](README_EN.md)** · **[한국어](README_KO.md)** · **[日本語](README_JA.md)** · **[简体中文](README_ZH.md)**

[![Release](https://img.shields.io/github/v/release/nbzezo/1807zalo?label=release)](https://github.com/nbzezo/1807zalo/releases/latest)
[![CI](https://github.com/nbzezo/1807zalo/actions/workflows/ci.yml/badge.svg)](https://github.com/nbzezo/1807zalo/actions/workflows/ci.yml)
[![Website](https://img.shields.io/badge/website-nbzezo.github.io%2F1807zalo-0068FF.svg)](https://nbzezo.github.io/1807zalo/)
[![Platform](https://img.shields.io/badge/platform-Windows-blue.svg)](https://github.com/nbzezo/1807zalo/releases/latest)
[![Rust](https://img.shields.io/badge/rust-stable-orange.svg)](https://www.rust-lang.org/)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](../../LICENSE-MIT)

用 **Rust** 编写的 Zalo 桌面客户端（GPUI，终端界面使用 `ratatui`）。直接连接 Zalo Web/PC 的 API 和 WebSocket：**不使用 Electron、Chromium 或 Node.js**。除了消息之外，还有与会话关联的**笔记**和**任务**功能。

`1807zalo` 是从 [`ctdoteam1110/ctdozlite`](https://github.com/ctdoteam1110/ctdozlite) 独立出来的分支（原名 `ctdozlite`，自 `v0.3.0` 起改名）。应用界面和链接的文档均为越南语。

- **下载：** [最新版本](https://github.com/nbzezo/1807zalo/releases/latest) · [安装指南](../CAI_DAT.md) · [快速上手](../BAT_DAU_NHANH.md)
- **提交 Issue 之前：** [功能与限制](../TINH_NANG.md) · [已知问题](../DA_BIET.md) · [故障排除](../KHAC_PHUC_SU_CO.md)

> [!CAUTION]
> **免责声明：** 本项目仅用于学习和协议兼容性研究，**非商业**（不收费、无广告、不收集数据），**与 VNG / Zalo 无关**。详见[法律声明与致谢](#法律声明与致谢)。

## 截图

| 消息 | 笔记 |
| :---: | :---: |
| ![右侧带群组信息的群聊](../assets/screenshots/chat.png) | ![带标签和快速笔记框的网格视图笔记板](../assets/screenshots/ghi-chu.png) |

<sub>截自 Windows 11 浅色模式下的 `v0.13.3`。姓名、头像和内容已模糊处理。</sub>

## 新功能

最新版本：**[`v0.13.3`](https://github.com/nbzezo/1807zalo/releases/tag/v0.13.3)**（2026-12-21）。完整记录见 [CHANGELOG](../../CHANGELOG.md)（越南语）。

- **`0.13.x`**：任务新增**看板**视图（在 待办 / 进行中 / 等待 / 已完成 之间拖动卡片），快速添加能理解自然表达（如越南语的“明天下午 3 点”“下周五”），多选，右键菜单，在任何界面按 `Ctrl+J`。消息连接卡住时会自动重连；中途切换账号时操作不再落到其他账号；日志不再记录敏感数据。
- **`0.12.0`**：便签风格的笔记：12 种纸张颜色，直接在卡片上操作，撤销，筛选，拖放排序，将笔记作为独立窗口贴在屏幕上，在任何界面按 `Ctrl+Shift+N`。
- **`0.11.0`**：长会话滚动更流畅（只绘制屏幕附近的消息），“加载更多”按页读取，点击引用即使原消息尚未加载也能打开，会话内搜索也包括磁盘上保存的旧消息。
- **`0.6.0` – `0.10.0`**：新增**笔记**和**任务 / 预约**（列表，日/周/月日历，提醒，与会话共用的标签），浮动详情窗口，随 Windows 启动，更新后显示“新功能”对话框，发出的消息立即以“发送中…”状态显示。
- **`0.3.0` – `0.5.0`**：改名为 `1807zalo` 并换用新标志，跟随系统字体，会话密度，可折叠的导航栏，统一的字号体系，快捷键（`Ctrl+K`、`Ctrl+/`），屏幕阅读器支持。

**即将发布**（已合并到 `main`，尚未发布）：断线时显示带“重试”按钮的横幅，代理也作用于消息连接，文件下载显示进度、可取消并在网络不稳定时续传，消息按顺序发送且关闭应用时不会丢失。

## 功能

- **消息：** 一对一聊天、群组、我的云；引用回复、转发、表情回应、置顶、撤回、编辑、投票、`@提及`、定时消息、按账号自动回复；用 `Ctrl+V` 粘贴图片；预览 PDF、Word、Excel、PowerPoint、CSV、压缩包和源代码。
- **笔记：** 文本或清单，颜色，置顶，标签，图片和文件附件，从消息创建，提醒，归档，回收站，贴到屏幕。
- **任务与预约：** 按截止日期的列表，看板视图，日/周/月日历，优先级，标签，重复任务，提醒，关联会话和原始消息。
- **历史与搜索：** 从手机同步历史（纯 Rust 的 Sync V2，Sync V1 作为后备），每个账号独立的 SQLite 数据库，越南语无声调搜索（SQLite FTS5）。
- **多账号：** 数据、下载和操作按账号分开；无需退出即可切换账号。
- **一对一语音和视频通话：** 使用 `cpal` + `opus` 音频、H.264 视频，无需 `ZaloCall.exe`。
- **安全：** 登录会话在磁盘上加密（Windows 使用 DPAPI），PIN 锁（`Ctrl+L`），空闲时自动锁定，隐藏通知内容。
- **自动化：** 本地 REST/MCP（未读消息、发送消息、发送文件、定时消息），Rhai 脚本，Telegram ↔ Zalo 桥接，使用自选 LLM 端点的 AI 助手。
- **界面：** 浅色/深色，跟随系统字体，三档密度，键盘快捷键（`Ctrl+/` 查看全部），支持 NVDA/讲述人；从 GitHub Releases 自动更新。

各功能状态：[docs/TINH_NANG.md](../TINH_NANG.md)。

## 安装

从 **[GitHub Releases](https://github.com/nbzezo/1807zalo/releases/latest)** 下载（Windows 10/11，x86_64）：

| 文件 | 用途 |
| :--- | :--- |
| `1807zalo-<版本>-setup-windows-x86_64.exe` | 安装程序：添加开始菜单快捷方式和卸载程序 |
| `1807zalo-<版本>-portable-windows-x86_64.exe` | 免安装，直接运行 |
| `1807zalo-<版本>-portable-windows-x86_64.zip` | 免安装，与许可证文件一起压缩 |
| `SHA256SUMS.txt` | 用于校验下载文件的校验和 |

在 PowerShell 中校验：

```powershell
Get-FileHash .\1807zalo-0.13.3-setup-windows-x86_64.exe -Algorithm SHA256
```

安装后，应用会从 GitHub Releases 检查新版本（设置 → 应用版本）。

> [!NOTE]
> 发布版本仅支持 Windows。Linux（`.deb`、`.rpm`、`.AppImage`、`.tar.gz`）和 macOS（`.dmg`）安装包没有发布，可以按下面的方法从源代码构建。

### 常用命令行选项

| 命令 | 作用 |
| :--- | :--- |
| `1807zalo` | 打开桌面界面（默认） |
| `1807zalo --tui --qr` | 打开终端界面并用二维码登录 |
| `1807zalo --data-dir <文件夹>` | 为会话、数据、媒体和缓存使用单独的文件夹 |
| `1807zalo --print-data-dir` | 显示正在使用的数据文件夹 |
| `1807zalo --proxy <url>` | 通过 HTTP 或 SOCKS5 代理连接 |
| `1807zalo --check-update` | 检查新版本 |
| `1807zalo --dev` | 显示网络诊断面板 |
| `1807zalo --logout` | 退出登录并删除本机保存的会话 |
| `1807zalo --version` | 显示版本 |

快捷键和其他选项：[docs/HUONG_DAN_SU_DUNG.md](../HUONG_DAN_SU_DUNG.md)。

<details>
<summary><b>从源代码构建</b></summary>

需要 **Rust stable**、**CMake 3.15+** 和 C/C++ 编译器（用于静态构建 `libopus` 和 `sqlite3`）。使用 CMake 4.x 时，请设置 `CMAKE_POLICY_VERSION_MINIMUM=3.5`。

Windows（PowerShell）：

```powershell
git clone https://github.com/nbzezo/1807zalo.git
cd 1807zalo
$env:CMAKE_POLICY_VERSION_MINIMUM = "3.5"
cargo build --release --locked --bin 1807zalo
```

输出：`target\release\1807zalo.exe`。

Linux（Ubuntu/Debian，未定期测试）：

```bash
sudo apt install -y build-essential cmake pkg-config libclang-dev libasound2-dev libxcb-render0-dev \
  libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev libgtk-3-dev zenity xclip wl-clipboard
CMAKE_POLICY_VERSION_MINIMUM=3.5 cargo build --release --locked --bin 1807zalo
```

提交 PR 前的检查：

```bash
python -B scripts/check_invariants.py
cargo test --locked
cargo clippy --all-targets -- -D warnings
```

</details>

## 安全与隐私

> [!CAUTION]
> - `session.json`（由 `session_vault` 加密）包含登录会话 `zpw_sek`、`zpw_enk` 和 IMEI。**切勿发送、附加到 Issue 或提交** `session.json`、`*.db`、`app_settings.json`、`*.log`。如果不慎泄露，请在手机上的 Zalo 中打开 *设置 → 账号与安全 → 登录记录*，将该设备退出登录。详情：[SESSION_SECURITY.md](../../SESSION_SECURITY.md)。
> - 应用只连接 Zalo 服务器和 GitHub（用于检查更新）。只有在你自己开启 **AI 助手** 或 **Telegram ↔ Zalo 桥接** 时，聊天内容才会发送给第三方。

## 文档

所有文档均为越南语。

| 文档 | 内容 |
| :--- | :--- |
| [功能与限制](../TINH_NANG.md) | 各功能的实际状态 |
| [安装](../CAI_DAT.md) · [使用](../HUONG_DAN_SU_DUNG.md) · [备份](../HUONG_DAN_SAO_LUU_ZALO.md) | 安装、SHA-256 校验、快捷键、命令行选项、数据备份 |
| [架构](../KIEN_TRUC_HE_THONG.md) · [协议](../GIAO_THUC_ZALO.md) · [界面设计](../DESIGN.md) | UI/工作线程流程、SQLite WAL、参数加密、配色与字号 |
| [故障排除](../KHAC_PHUC_SU_CO.md) · [Telegram 桥接](../CAU_TELEGRAM_ZALO.md) | 常见错误码、桥接设置 |
| [AGENTS.md](../../AGENTS.md) · [SESSION_SECURITY.md](../../SESSION_SECURITY.md) | 贡献规则、安全和自动检查 |

## 法律声明与致谢

`1807zalo` 感谢 **VNG Corporation** 和 **Zalo** 团队打造了服务越南数千万用户的即时通讯平台。

- **不拥有商标，不再分发原始代码：** 本应用为协议兼容性研究而用 Rust 独立重写。本项目不拥有 `Zalo` 商标（仅用于说明兼容性），也不包含 Zalo 的二进制文件或原始资源。
- **第三方资源：** `src/assets/ami_fat_cat/` 中的图片归原作者所有，所有者提出要求后会立即删除。
- **72 小时内回应：** 通过 [GitHub Issues](https://github.com/nbzezo/1807zalo/issues) 提出的合法请求（删除、改名、修改内容）将在 72 小时内得到回应。

**上游项目致谢：** 核心部分（协议、语音/视频通话、历史同步、`egui` 界面、REST/MCP）来自 [`ctdozlite`](https://github.com/ctdoteam1110/ctdozlite)，由 **TIPC1110**、**Đỗ Trung Thành** 和 100 多位贡献者共同打造。完整名单：[ctdozlite 贡献者](https://ctdozlite.ctdo.net/contributors.html)。

## 许可证

采用 **[MIT](../../LICENSE-MIT) OR [Apache-2.0](../../LICENSE-APACHE)** 双许可证发布。
