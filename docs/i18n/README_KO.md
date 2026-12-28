# 1807zalo

**[Tiếng Việt](../../README.md)** · **[English](README_EN.md)** · **[한국어](README_KO.md)** · **[日本語](README_JA.md)** · **[简体中文](README_ZH.md)**

[![Release](https://img.shields.io/github/v/release/nbzezo/1807zalo?label=release)](https://github.com/nbzezo/1807zalo/releases/latest)
[![CI](https://github.com/nbzezo/1807zalo/actions/workflows/ci.yml/badge.svg)](https://github.com/nbzezo/1807zalo/actions/workflows/ci.yml)
[![Website](https://img.shields.io/badge/website-nbzezo.github.io%2F1807zalo-0068FF.svg)](https://nbzezo.github.io/1807zalo/)
[![Platform](https://img.shields.io/badge/platform-Windows-blue.svg)](https://github.com/nbzezo/1807zalo/releases/latest)
[![Rust](https://img.shields.io/badge/rust-stable-orange.svg)](https://www.rust-lang.org/)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](../../LICENSE-MIT)

**Rust**로 작성한 Zalo 데스크톱 클라이언트입니다(GPUI, 터미널 UI는 `ratatui`). Zalo Web/PC의 API와 WebSocket에 직접 연결하며 **Electron, Chromium, Node.js를 쓰지 않습니다**. 메시지 외에도 대화와 연결되는 **메모**와 **할 일** 기능이 있습니다.

`1807zalo`는 [`ctdoteam1110/ctdozlite`](https://github.com/ctdoteam1110/ctdozlite)에서 독립한 포크입니다(이전 이름 `ctdozlite`, `v0.3.0`에서 이름 변경). 앱 화면과 링크된 문서는 베트남어입니다.

- **다운로드:** [최신 릴리스](https://github.com/nbzezo/1807zalo/releases/latest) · [설치 안내](../CAI_DAT.md) · [빠른 시작](../BAT_DAU_NHANH.md)
- **이슈를 열기 전에:** [기능과 제한](../TINH_NANG.md) · [알려진 문제](../DA_BIET.md) · [문제 해결](../KHAC_PHUC_SU_CO.md)

> [!CAUTION]
> **면책:** 이 프로젝트는 학습과 프로토콜 호환성 연구만을 위한 것이며 **비상업적**입니다(요금, 광고, 데이터 수집 없음). **VNG / Zalo와 관련이 없습니다**. [법적 고지 및 감사](#법적-고지-및-감사)를 참고하세요.

## 스크린샷

| 메시지 | 메모 |
| :---: | :---: |
| ![오른쪽에 그룹 정보가 있는 그룹 채팅](../assets/screenshots/chat.png) | ![라벨과 빠른 메모 칸이 있는 격자형 메모 보드](../assets/screenshots/ghi-chu.png) |

<sub>Windows 11, 라이트 모드의 `v0.13.3`에서 캡처했습니다. 이름, 프로필 사진, 내용은 흐리게 처리했습니다.</sub>

## 새로운 점

최신 릴리스: **[`v0.13.3`](https://github.com/nbzezo/1807zalo/releases/tag/v0.13.3)** (2026-12-21). 전체 기록은 [CHANGELOG](../../CHANGELOG.md)(베트남어)에 있습니다.

- **`0.13.x`**: 할 일에 **보드** 보기 추가(할 일 / 진행 중 / 대기 / 완료 사이로 카드 끌기), 빠른 추가가 자연어 표현을 이해("내일 오후 3시", "다음 주 금요일" 등 베트남어), 여러 개 선택, 오른쪽 클릭 메뉴, 어느 화면에서나 `Ctrl+J`. 메시지 연결이 멈추면 스스로 다시 연결하고, 도중에 계정을 바꿔도 작업이 다른 계정으로 넘어가지 않으며, 로그에 민감한 데이터를 남기지 않습니다.
- **`0.12.0`**: Sticky Notes 스타일 메모: 12가지 종이 색, 카드에서 바로 작업, 실행 취소, 필터, 끌어서 순서 바꾸기, 메모를 화면에 별도 창으로 붙이기, 어느 화면에서나 `Ctrl+Shift+N`.
- **`0.11.0`**: 긴 대화에서 더 부드러운 스크롤(화면 근처 메시지만 그림), "더 불러오기"는 페이지 단위로 읽기, 아직 불러오지 않은 원문도 인용을 눌러 열기, 대화 내 검색이 디스크에 저장된 이전 메시지까지 포함.
- **`0.6.0` – `0.10.0`**: **메모**와 **할 일 / 약속** 추가(목록, 일/주/월 달력, 알림, 대화와 공유하는 라벨), 떠 있는 상세 창, Windows와 함께 시작, 업데이트 후 "새로운 점" 창, 보낸 메시지가 "보내는 중…" 상태로 바로 표시.
- **`0.3.0` – `0.5.0`**: `1807zalo`로 이름 변경과 새 로고, 시스템 글꼴, 대화 밀도, 접을 수 있는 탐색 막대, 일관된 글자 크기 체계, 단축키(`Ctrl+K`, `Ctrl+/`), 화면 낭독기 지원.

**다음 버전 예정**(`main`에 병합됨, 아직 릴리스 전): 연결이 끊기면 "다시 시도" 버튼이 있는 알림 띠, 메시지 연결에도 프록시 적용, 진행률·취소 버튼·불안정한 네트워크에서 이어받기가 되는 파일 다운로드, 순서대로 보내고 앱을 닫아도 잃지 않는 메시지 전송.

## 기능

- **메시지:** 1:1 채팅, 그룹, 내 클라우드; 인용 답장, 전달, 반응, 고정, 회수, 수정, 투표, `@멘션`, 예약 메시지, 계정별 자동 답장; `Ctrl+V`로 이미지 붙여넣기; PDF, Word, Excel, PowerPoint, CSV, 압축 파일, 소스 코드 미리보기.
- **메모:** 텍스트 또는 체크리스트, 색, 고정, 라벨, 이미지·파일 첨부, 메시지에서 만들기, 알림, 보관, 휴지통, 화면에 붙이기.
- **할 일과 약속:** 마감일별 목록, 보드 보기, 일/주/월 달력, 우선순위, 라벨, 반복 작업, 알림, 대화와 원래 메시지에 연결.
- **기록과 검색:** 휴대폰에서 기록 동기화(순수 Rust Sync V2, 예비로 Sync V1), 계정마다 별도 SQLite 데이터베이스, 성조 기호 없이 베트남어 검색(SQLite FTS5).
- **여러 계정:** 데이터, 다운로드, 작업을 계정별로 분리; 로그아웃 없이 계정 전환.
- **1:1 음성·영상 통화:** `cpal` + `opus` 오디오, H.264 영상, `ZaloCall.exe` 불필요.
- **보안:** 디스크에 암호화된 로그인 세션(Windows는 DPAPI), PIN 잠금(`Ctrl+L`), 유휴 시 자동 잠금, 알림 내용 숨기기.
- **자동화:** 로컬 REST/MCP(읽지 않은 메시지, 메시지 보내기, 파일 보내기, 예약 메시지), Rhai 스크립트, Telegram ↔ Zalo 브리지, 직접 고른 LLM 엔드포인트를 쓰는 AI 도우미.
- **화면:** 라이트/다크, 시스템 글꼴, 세 단계 밀도, 단축키(`Ctrl+/`로 전체 보기), NVDA/Narrator 지원; GitHub Releases에서 자동 업데이트.

기능별 상태: [docs/TINH_NANG.md](../TINH_NANG.md).

## 설치

**[GitHub Releases](https://github.com/nbzezo/1807zalo/releases/latest)**에서 내려받으세요(Windows 10/11, x86_64):

| 파일 | 용도 |
| :--- | :--- |
| `1807zalo-<버전>-setup-windows-x86_64.exe` | 설치 프로그램: 시작 메뉴 바로 가기와 제거 프로그램 포함 |
| `1807zalo-<버전>-portable-windows-x86_64.exe` | 설치 없이 바로 실행 |
| `1807zalo-<버전>-portable-windows-x86_64.zip` | 설치 없이 실행, 라이선스 파일과 함께 압축 |
| `SHA256SUMS.txt` | 내려받은 파일 확인용 체크섬 |

PowerShell에서 체크섬 확인:

```powershell
Get-FileHash .\1807zalo-0.13.3-setup-windows-x86_64.exe -Algorithm SHA256
```

설치 후 앱이 GitHub Releases에서 새 버전을 확인합니다(설정 → 앱 버전).

> [!NOTE]
> 릴리스는 Windows용만 있습니다. Linux(`.deb`, `.rpm`, `.AppImage`, `.tar.gz`)와 macOS(`.dmg`) 패키지는 배포하지 않으며, 아래 방법으로 직접 빌드할 수 있습니다.

### 자주 쓰는 명령줄 옵션

| 명령 | 동작 |
| :--- | :--- |
| `1807zalo` | 데스크톱 UI 열기(기본값) |
| `1807zalo --tui --qr` | 터미널 UI를 열고 QR 코드로 로그인 |
| `1807zalo --data-dir <폴더>` | 세션, 데이터, 미디어, 캐시에 별도 폴더 사용 |
| `1807zalo --print-data-dir` | 사용 중인 데이터 폴더 출력 |
| `1807zalo --proxy <url>` | HTTP 또는 SOCKS5 프록시로 연결 |
| `1807zalo --check-update` | 새 버전 확인 |
| `1807zalo --dev` | 네트워크 진단 패널 표시 |
| `1807zalo --logout` | 로그아웃하고 이 컴퓨터에 저장된 세션 삭제 |
| `1807zalo --version` | 버전 출력 |

단축키와 기타 옵션: [docs/HUONG_DAN_SU_DUNG.md](../HUONG_DAN_SU_DUNG.md).

<details>
<summary><b>소스에서 빌드</b></summary>

**Rust stable**, **CMake 3.15+**, C/C++ 컴파일러가 필요합니다(`libopus`와 `sqlite3`를 정적으로 빌드). CMake 4.x에서는 `CMAKE_POLICY_VERSION_MINIMUM=3.5`를 설정하세요.

Windows (PowerShell):

```powershell
git clone https://github.com/nbzezo/1807zalo.git
cd 1807zalo
$env:CMAKE_POLICY_VERSION_MINIMUM = "3.5"
cargo build --release --locked --bin 1807zalo
```

결과: `target\release\1807zalo.exe`.

Linux(Ubuntu/Debian), 정기적으로 테스트하지 않음:

```bash
sudo apt install -y build-essential cmake pkg-config libclang-dev libasound2-dev libxcb-render0-dev \
  libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev libgtk-3-dev zenity xclip wl-clipboard
CMAKE_POLICY_VERSION_MINIMUM=3.5 cargo build --release --locked --bin 1807zalo
```

PR을 보내기 전 확인:

```bash
python -B scripts/check_invariants.py
cargo test --locked
cargo clippy --all-targets -- -D warnings
```

</details>

## 보안과 개인정보

> [!CAUTION]
> - `session.json`(`session_vault`로 암호화)에는 로그인 세션 `zpw_sek`, `zpw_enk`와 IMEI가 들어 있습니다. `session.json`, `*.db`, `app_settings.json`, `*.log`를 **절대 보내거나 이슈에 첨부하거나 커밋하지 마세요**. 유출되었다면 휴대폰의 Zalo에서 *설정 → 계정 및 보안 → 로그인 기록*으로 가서 그 기기를 로그아웃하세요. 자세한 내용: [SESSION_SECURITY.md](../../SESSION_SECURITY.md).
> - 앱은 Zalo 서버와 GitHub(업데이트 확인용)에만 연결합니다. 대화 내용은 사용자가 직접 **AI 도우미**나 **Telegram ↔ Zalo 브리지**를 켰을 때만 제3자에게 전달됩니다.

## 문서

모든 문서는 베트남어입니다.

| 문서 | 내용 |
| :--- | :--- |
| [기능과 제한](../TINH_NANG.md) | 기능별 실제 상태 |
| [설치](../CAI_DAT.md) · [사용법](../HUONG_DAN_SU_DUNG.md) · [백업](../HUONG_DAN_SAO_LUU_ZALO.md) | 설치, SHA-256 확인, 단축키, 명령줄 옵션, 데이터 백업 |
| [아키텍처](../KIEN_TRUC_HE_THONG.md) · [프로토콜](../GIAO_THUC_ZALO.md) · [UI 디자인](../DESIGN.md) | UI/워커 흐름, SQLite WAL, 매개변수 암호화, 색과 글자 크기 |
| [문제 해결](../KHAC_PHUC_SU_CO.md) · [Telegram 브리지](../CAU_TELEGRAM_ZALO.md) | 자주 보는 오류 코드, 브리지 설정 |
| [AGENTS.md](../../AGENTS.md) · [SESSION_SECURITY.md](../../SESSION_SECURITY.md) | 기여 규칙, 보안, 자동 검사 |

## 법적 고지 및 감사

`1807zalo`는 베트남의 수천만 명이 쓰는 메시징 플랫폼을 만든 **VNG Corporation**과 **Zalo** 팀에 감사드립니다.

- **상표 소유 없음, 원본 코드 재배포 없음:** 이 앱은 프로토콜 호환성 연구를 위해 Rust로 독립적으로 다시 작성했습니다. 프로젝트는 `Zalo` 상표를 소유하지 않으며(호환성 설명에만 사용), Zalo의 바이너리나 원본 리소스를 포함하지 않습니다.
- **제3자 리소스:** `src/assets/ami_fat_cat/`의 이미지는 원작자의 것이며, 소유자가 요청하면 즉시 삭제합니다.
- **72시간 내 응답:** [GitHub Issues](https://github.com/nbzezo/1807zalo/issues)로 보낸 정당한 요청(삭제, 이름 변경, 내용 수정)에는 72시간 안에 응답합니다.

**원 프로젝트 크레딧:** 핵심 부분(프로토콜, 음성/영상 통화, 기록 동기화, `egui` UI, REST/MCP)은 **TIPC1110**, **Đỗ Trung Thành**과 100명이 넘는 기여자가 만든 [`ctdozlite`](https://github.com/ctdoteam1110/ctdozlite)에서 왔습니다. 전체 명단: [ctdozlite 기여자](https://ctdozlite.ctdo.net/contributors.html).

## 라이선스

**[MIT](../../LICENSE-MIT) OR [Apache-2.0](../../LICENSE-APACHE)** 이중 라이선스로 배포합니다.
