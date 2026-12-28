# 1807zalo

**[Tiếng Việt](../../README.md)** · **[English](README_EN.md)** · **[한국어](README_KO.md)** · **[日本語](README_JA.md)** · **[简体中文](README_ZH.md)**

[![Release](https://img.shields.io/github/v/release/nbzezo/1807zalo?label=release)](https://github.com/nbzezo/1807zalo/releases/latest)
[![CI](https://github.com/nbzezo/1807zalo/actions/workflows/ci.yml/badge.svg)](https://github.com/nbzezo/1807zalo/actions/workflows/ci.yml)
[![Website](https://img.shields.io/badge/website-nbzezo.github.io%2F1807zalo-0068FF.svg)](https://nbzezo.github.io/1807zalo/)
[![Platform](https://img.shields.io/badge/platform-Windows-blue.svg)](https://github.com/nbzezo/1807zalo/releases/latest)
[![Rust](https://img.shields.io/badge/rust-stable-orange.svg)](https://www.rust-lang.org/)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](../../LICENSE-MIT)

**Rust** で書かれた Zalo デスクトップクライアントです（GPUI、ターミナル UI は `ratatui`）。Zalo Web/PC の API と WebSocket に直接接続し、**Electron・Chromium・Node.js は使いません**。メッセージに加えて、会話と結びつく **メモ** と **タスク** 機能があります。

`1807zalo` は [`ctdoteam1110/ctdozlite`](https://github.com/ctdoteam1110/ctdozlite) から独立したフォークです（旧名 `ctdozlite`、`v0.3.0` で改名）。アプリの画面とリンク先の文書はベトナム語です。

- **ダウンロード:** [最新リリース](https://github.com/nbzezo/1807zalo/releases/latest) · [インストールガイド](../CAI_DAT.md) · [クイックスタート](../BAT_DAU_NHANH.md)
- **Issue を開く前に:** [機能と制限](../TINH_NANG.md) · [既知の問題](../DA_BIET.md) · [トラブルシューティング](../KHAC_PHUC_SU_CO.md)

> [!CAUTION]
> **免責事項:** 本プロジェクトは学習とプロトコル互換性の研究のみを目的とし、**非営利**です（料金・広告・データ収集なし）。**VNG / Zalo とは無関係です**。[法的事項と謝辞](#法的事項と謝辞)を参照してください。

## スクリーンショット

| メッセージ | メモ |
| :---: | :---: |
| ![右側にグループ情報があるグループチャット](../assets/screenshots/chat.png) | ![ラベルとクイックメモ欄があるグリッド表示のメモボード](../assets/screenshots/ghi-chu.png) |

<sub>Windows 11・ライトモードの `v0.13.3` で撮影。名前、アバター、内容はぼかしています。</sub>

## 新機能

最新リリース: **[`v0.13.3`](https://github.com/nbzezo/1807zalo/releases/tag/v0.13.3)**（2026-12-21）。全履歴は [CHANGELOG](../../CHANGELOG.md)（ベトナム語）にあります。

- **`0.13.x`**: タスクに **ボード** 表示を追加（未着手 / 進行中 / 保留 / 完了 の間でカードをドラッグ）、クイック追加が自然な表現を理解（「明日の午後3時」「来週の金曜」などをベトナム語で）、複数選択、右クリックメニュー、どの画面からでも `Ctrl+J`。メッセージ接続が止まると自動で再接続し、途中でアカウントを切り替えても操作が別アカウントに紛れず、ログに機密データを記録しません。
- **`0.12.0`**: 付箋風のメモ: 12 色の用紙、カード上で直接操作、元に戻す、フィルター、ドラッグで並べ替え、メモを独立したウィンドウとして画面に貼り付け、どの画面からでも `Ctrl+Shift+N`。
- **`0.11.0`**: 長い会話のスクロールがより滑らかに（画面付近のメッセージだけ描画）、「さらに読み込む」はページ単位、未読み込みの元メッセージも引用をクリックして開ける、会話内検索がディスクに保存された古いメッセージも対象に。
- **`0.6.0` – `0.10.0`**: **メモ** と **タスク / 予定** を追加（一覧、日/週/月カレンダー、リマインダー、会話と共通のラベル）、フローティング詳細ウィンドウ、Windows 起動時に開始、更新後の「新機能」ダイアログ、送信メッセージが「送信中…」として即座に表示。
- **`0.3.0` – `0.5.0`**: `1807zalo` への改名と新ロゴ、システムフォント、会話の密度、折りたためるナビゲーションバー、統一された文字サイズ体系、ショートカット（`Ctrl+K`、`Ctrl+/`）、スクリーンリーダー対応。

**次のリリース予定**（`main` にマージ済み、未リリース）: 接続が切れたときの「再試行」ボタン付きバナー、メッセージ接続にもプロキシを適用、進捗表示・キャンセルボタン・不安定な回線での再開に対応したファイルダウンロード、順序どおりに送信しアプリを閉じても失われないメッセージ送信。

## 機能

- **メッセージ:** 1 対 1、グループ、マイクラウド。引用返信、転送、リアクション、ピン留め、送信取り消し、編集、投票、`@メンション`、予約送信、アカウントごとの自動返信。`Ctrl+V` で画像を貼り付け。PDF、Word、Excel、PowerPoint、CSV、圧縮ファイル、ソースコードのプレビュー。
- **メモ:** テキストまたはチェックリスト、色、ピン留め、ラベル、画像・ファイル添付、メッセージから作成、リマインダー、アーカイブ、ゴミ箱、画面に貼り付け。
- **タスクと予定:** 期限別の一覧、ボード表示、日/週/月カレンダー、優先度、ラベル、繰り返しタスク、リマインダー、会話と元メッセージへのリンク。
- **履歴と検索:** スマートフォンから履歴を同期（純 Rust の Sync V2、予備に Sync V1）、アカウントごとに別の SQLite データベース、声調記号なしのベトナム語検索（SQLite FTS5）。
- **複数アカウント:** データ、ダウンロード、操作をアカウントごとに分離。ログアウトせずに切り替え。
- **1 対 1 の音声・ビデオ通話:** `cpal` + `opus` の音声、H.264 映像、`ZaloCall.exe` 不要。
- **セキュリティ:** ディスク上で暗号化されたログインセッション（Windows は DPAPI）、PIN ロック（`Ctrl+L`）、アイドル時の自動ロック、通知内容の非表示。
- **自動化:** ローカル REST/MCP（未読メッセージ、メッセージ送信、ファイル送信、予約送信）、Rhai スクリプト、Telegram ↔ Zalo ブリッジ、任意の LLM エンドポイントを使う AI アシスタント。
- **インターフェース:** ライト/ダーク、システムフォント、3 段階の密度、キーボードショートカット（`Ctrl+/` で一覧）、NVDA/ナレーター対応。GitHub Releases から自動更新。

各機能の状況: [docs/TINH_NANG.md](../TINH_NANG.md)。

## インストール

**[GitHub Releases](https://github.com/nbzezo/1807zalo/releases/latest)** からダウンロードします（Windows 10/11、x86_64）:

| ファイル | 用途 |
| :--- | :--- |
| `1807zalo-<バージョン>-setup-windows-x86_64.exe` | インストーラー: スタートメニューのショートカットとアンインストーラーを追加 |
| `1807zalo-<バージョン>-portable-windows-x86_64.exe` | インストール不要でそのまま実行 |
| `1807zalo-<バージョン>-portable-windows-x86_64.zip` | インストール不要、ライセンスファイルと一緒に圧縮 |
| `SHA256SUMS.txt` | ダウンロードしたファイルを確認するチェックサム |

PowerShell でチェックサムを確認:

```powershell
Get-FileHash .\1807zalo-0.13.3-setup-windows-x86_64.exe -Algorithm SHA256
```

インストール後、アプリは GitHub Releases で新しいバージョンを確認します（設定 → アプリのバージョン）。

> [!NOTE]
> リリースは Windows 版のみです。Linux（`.deb`、`.rpm`、`.AppImage`、`.tar.gz`）と macOS（`.dmg`）のパッケージは公開していません。下記の手順でソースからビルドできます。

### よく使うコマンドラインオプション

| コマンド | 動作 |
| :--- | :--- |
| `1807zalo` | デスクトップ UI を開く（既定） |
| `1807zalo --tui --qr` | ターミナル UI を開き、QR コードでログイン |
| `1807zalo --data-dir <フォルダー>` | セッション、データ、メディア、キャッシュに別フォルダーを使う |
| `1807zalo --print-data-dir` | 使用中のデータフォルダーを表示 |
| `1807zalo --proxy <url>` | HTTP または SOCKS5 プロキシ経由で接続 |
| `1807zalo --check-update` | 新しいバージョンを確認 |
| `1807zalo --dev` | ネットワーク診断パネルを表示 |
| `1807zalo --logout` | ログアウトし、このPCに保存されたセッションを削除 |
| `1807zalo --version` | バージョンを表示 |

ショートカットとその他のオプション: [docs/HUONG_DAN_SU_DUNG.md](../HUONG_DAN_SU_DUNG.md)。

<details>
<summary><b>ソースからビルド</b></summary>

**Rust stable**、**CMake 3.15+**、C/C++ コンパイラーが必要です（`libopus` と `sqlite3` を静的にビルドするため）。CMake 4.x では `CMAKE_POLICY_VERSION_MINIMUM=3.5` を設定してください。

Windows（PowerShell）:

```powershell
git clone https://github.com/nbzezo/1807zalo.git
cd 1807zalo
$env:CMAKE_POLICY_VERSION_MINIMUM = "3.5"
cargo build --release --locked --bin 1807zalo
```

出力: `target\release\1807zalo.exe`。

Linux（Ubuntu/Debian、定期的なテストはしていません）:

```bash
sudo apt install -y build-essential cmake pkg-config libclang-dev libasound2-dev libxcb-render0-dev \
  libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev libgtk-3-dev zenity xclip wl-clipboard
CMAKE_POLICY_VERSION_MINIMUM=3.5 cargo build --release --locked --bin 1807zalo
```

PR を送る前の確認:

```bash
python -B scripts/check_invariants.py
cargo test --locked
cargo clippy --all-targets -- -D warnings
```

</details>

## セキュリティとプライバシー

> [!CAUTION]
> - `session.json`（`session_vault` で暗号化）にはログインセッション `zpw_sek`、`zpw_enk` と IMEI が含まれます。`session.json`、`*.db`、`app_settings.json`、`*.log` を**送信したり、Issue に添付したり、コミットしたりしないでください**。漏れた場合は、スマートフォンの Zalo で *設定 → アカウントとセキュリティ → ログイン履歴* を開き、その端末をログアウトしてください。詳細: [SESSION_SECURITY.md](../../SESSION_SECURITY.md)。
> - アプリが接続するのは Zalo のサーバーと GitHub（更新確認用）だけです。会話の内容が第三者に送られるのは、ユーザー自身が **AI アシスタント** または **Telegram ↔ Zalo ブリッジ** を有効にした場合のみです。

## ドキュメント

すべての文書はベトナム語です。

| 文書 | 内容 |
| :--- | :--- |
| [機能と制限](../TINH_NANG.md) | 各機能の実際の状況 |
| [インストール](../CAI_DAT.md) · [使い方](../HUONG_DAN_SU_DUNG.md) · [バックアップ](../HUONG_DAN_SAO_LUU_ZALO.md) | インストール、SHA-256 確認、ショートカット、コマンドラインオプション、データのバックアップ |
| [アーキテクチャ](../KIEN_TRUC_HE_THONG.md) · [プロトコル](../GIAO_THUC_ZALO.md) · [UI デザイン](../DESIGN.md) | UI/ワーカーの流れ、SQLite WAL、パラメーター暗号化、配色と文字サイズ |
| [トラブルシューティング](../KHAC_PHUC_SU_CO.md) · [Telegram ブリッジ](../CAU_TELEGRAM_ZALO.md) | よくあるエラーコード、ブリッジの設定 |
| [AGENTS.md](../../AGENTS.md) · [SESSION_SECURITY.md](../../SESSION_SECURITY.md) | 貢献ルール、セキュリティ、自動チェック |

## 法的事項と謝辞

`1807zalo` は、ベトナムで数千万人が使うメッセージングプラットフォームを築いた **VNG Corporation** と **Zalo** チームに感謝します。

- **商標の所有なし、元のコードの再配布なし:** 本アプリはプロトコル互換性の研究のために Rust で独自に書き直したものです。本プロジェクトは `Zalo` 商標を所有せず（互換性の説明にのみ使用）、Zalo のバイナリや元のリソースを含めていません。
- **第三者のリソース:** `src/assets/ami_fat_cat/` の画像は原作者のものであり、所有者から求められればすぐに削除します。
- **72 時間以内に対応:** [GitHub Issues](https://github.com/nbzezo/1807zalo/issues) に届いた正当な要請（削除、改名、内容の修正）には 72 時間以内に対応します。

**元プロジェクトのクレジット:** 中核部分（プロトコル、音声/ビデオ通話、履歴同期、`egui` UI、REST/MCP）は、**TIPC1110**、**Đỗ Trung Thành** と 100 人以上の貢献者が作った [`ctdozlite`](https://github.com/ctdoteam1110/ctdozlite) に由来します。全員の一覧: [ctdozlite の貢献者](https://ctdozlite.ctdo.net/contributors.html)。

## ライセンス

**[MIT](../../LICENSE-MIT) OR [Apache-2.0](../../LICENSE-APACHE)** のデュアルライセンスで配布しています。
