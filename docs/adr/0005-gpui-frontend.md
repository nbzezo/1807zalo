# ADR-0005: Move the Desktop UI from egui to GPUI

- **Status:** accepted
- **Date:** 2026-12-25
- **Deciders:** 1807zalo maintainers

> **Outcome (2026-12-27):** done. egui was removed in S11.1 after v0.29.0-beta.6, so GPUI is the only window. The text below is the decision as it was taken; paths under `src/gui` are those of the former window.

## Context

The desktop UI is built on `eframe`/`egui` 0.38.1 with the `glow` (OpenGL) backend: about 110k lines in `src/gui.rs` and `src/gui/`. No earlier ADR records why egui was chosen. Three costs of the immediate-mode model have grown with the app:

- **Idle work.** egui rebuilds the whole frame on every repaint. The UI keeps itself alive with 51 `request_repaint_after` timers, and `GuiTx::send` requests a repaint for every worker event.
- **Text.** egui does not shape text. The project carries its own workarounds: `src/text_norm.rs`, `src/gui/color_emoji.rs`, the cmap rewriting in `src/system_font.rs`, and IME event rewriting inside the frame loop for Vietnamese and CJK input.
- **Maintainability.** All UI state lives in one struct, `ZaloGuiApp`, and four files exceed 12k lines each. State and drawing code are interleaved, so behaviour is mostly tested by reading source text (about 77 of the 233 test files).

The worker boundary is already message-based (`WorkerCmd`, `GuiEvent`), but it leaks egui types: `GuiTx` holds an `egui::Context`, `GuiEvent` carries `egui::ColorImage`, and `call.rs`, `media.rs` and `single_instance.rs` take an `egui::Context` to wake the UI.

GPUI 0.3.0 (Apache-2.0, published 2026-12-09) is a retained, GPU-accelerated framework that redraws only when state changes, shapes text natively, supports platform IME, and ships AccessKit integration. `gpui-component` 1.1.0 (Apache-2.0) supplies inputs, dialogs, menus and virtual lists on top of it and pins `gpui = "=0.3.0"`. Both licenses are compatible with this project's `MIT OR Apache-2.0`.

## Decision

We move the desktop UI to GPUI 0.3.0 with `gpui-component` 1.1.0, screen by screen, while the egui UI stays buildable. The look, layout and behaviour of the UI do not change in this migration; only the rendering backend does.

1. **Split the core first.** Worker, `GuiEvent`, `WorkerCmd` and `GuiTx` move to `src/app_core/`; egui-free UI logic moves to `src/ui_core/`. A `UiWaker` type replaces `egui::Context` outside the UI, and `image::RgbaImage` replaces `egui::ColorImage`.
2. **Two frontends behind cargo features.** `ui-egui` keeps `src/gui*`. `ui-gpui` adds `src/gpui_ui/`. The two UI trees never import each other. Until 2026-12-27 egui was the default and `--gpui` opened the new window; from then until S11.1 both were built in, GPUI opened by default and `--egui` opened the former one. Now `--gui`, `--gpui` and `--egui` all open the one window.
3. **One copy of the logic.** For each screen, state and its `GuiEvent` handling are extracted from `ZaloGuiApp` into `app_core/model/`, and both frontends use that model.
4. **Threading is unchanged.** The `zalo-worker` thread keeps its own Tokio runtime. The GPUI side receives events on a foreground task, applies them within the existing 8 ms budget and calls `cx.notify()`.
5. **Windows first.** Windows 10/11 x86_64 reaches parity first; Linux and macOS follow before the default flips.
6. **Beta only.** Every release cut during the migration is a prerelease (`X.Y.Z-beta.N`). `ci-release.yml` already marks hyphenated versions as prereleases and the updater does not offer them to stable users. A stable release happens only on the maintainers' explicit request after the migration is complete.

## Consequences

- Positive: redraw only on state change; native shaping, colour emoji and IME; smaller, testable views; behaviour tests against models instead of source text.
- Negative: two frontends to keep building until cutover; GPUI is pre-1.0 and may break APIs between releases, so both crates are pinned exactly; rendering moves from OpenGL to DirectX 11 on Windows and `wgpu` (Vulkan/GLES) on Linux, which changes the minimum GPU requirements and the `.deb` runtime dependencies; about half of the test suite references `src/gui` paths and must move with the code; the framework adds to the binary (about 23 MB for the Windows spike, 39 MB on Linux), and while both frontends are built in, a binary carries both; GPUI tracks the latest stable Rust with no MSRV promise, so the build toolchain must stay current.
- Follow-ups, done with S11.1: `color_emoji.rs` and the Win32 frameless-window subclassing are gone, and the GUI rules of `scripts/check_invariants.py` cover `src/gpui_ui/`. `text_norm.rs` stays because shared code uses it; `system_font.rs` keeps the part of the font rewriting that gives the bundled and emoji fonts a name GPUI can ask for.

## Feasibility Evidence

Measured on 2026-12-25 with a throwaway spike (a window with a label, a `gpui-component` text input and buttons; not part of this repository) on Ubuntu 24.04 x86_64, Rust 1.101.0, release profile. The maintainers reviewed these results on 2026-12-25 and chose to proceed. Points marked "not yet verified" are checked in the phase that first depends on them.

| Question | Result |
| :--- | :--- |
| Builds on Linux x86_64 | Yes. Needs Rust newer than 1.97 (`gpui` 0.3.0 uses `std::mem::DropGuard`; 1.97.0 fails, 1.101.0 builds) and the `libxkbcommon-dev` and `libxkbcommon-x11-dev` packages; the CI job for GPUI installs them. |
| Runs without a hardware GPU on Linux | Yes, under Xvfb with Mesa's software Vulkan driver. Vietnamese text with stacked diacritics renders correctly and typed text reaches the input. |
| Binary size on Linux, stripped | Bare GPUI window: 28.7 MB. With `gpui-component`: 39.3 MB (60.1 MB unstripped). Dropping the bundled icon assets does not change it. The egui app was recorded at about 17.2 MB stripped in `docs/KE_HOACH_UI_UX.md`, an older figure, so treat the ratio as indicative only. The shipped Windows executable keeps its symbols and is 84 MB in v0.28.1 (37 MB as an installer). Windows uses DirectX 11 instead of `wgpu` and is measured below. |
| Memory and CPU on Linux, software rendering | 155 MB resident for the spike window; 0.5 s of CPU in 20 s with a focused input (blinking caret). Software rendering inflates both, so these are upper bounds, not a comparison with egui. |
| Compared with egui on Linux, software rendering | Windows with near-identical content: egui 118 MB and GPUI 179 MB resident; about 10 s of continuous mouse movement cost egui 9.5 s of CPU and GPUI 0.13 s, because egui repaints the whole window on every move. Software rendering exaggerates the CPU gap. |
| Builds on Windows MSVC | Yes, on GitHub's `windows-latest` runner. A release build compiles HLSL shaders with `fxc.exe` from the Windows SDK, so release binaries must be built on Windows; from Linux only `cargo check` works. |
| Windows manifest/icon conflict with `build.rs` | Conflict confirmed: `gpui-component` turns on GPUI's `windows-manifest` feature, and linking fails with `CVT1100: duplicate resource, type:MANIFEST`. The app must not embed its own manifest when `ui-gpui` is on. GPUI's manifest covers DPI awareness, `asInvoker` and Common Controls 6, but lacks the app's `activeCodePage` UTF-8 setting, so code that relies on ANSI Win32 or C runtime calls must be checked first. |
| Shares `Cargo.lock` with egui | Not through `gpui_platform`: its web part pins `unicode-properties` 0.1.3 and epaint needs 0.1.5. The app depends on `gpui_platform_linux`, `gpui_platform_windows` and `gpui_platform_macos` directly. |
| Vietnamese Telex/VNI and CJK IME in the multi-line input | Vietnamese typing confirmed by hand on Windows by the maintainer, who also confirmed that sample CJK text and colour emoji display correctly. Composing text with a CJK IME is not yet verified. |
| Frameless window, resize, hide-to-tray with the existing Win32 tray code | Yes. The custom title bar answers Windows hit tests for drag, minimize, maximize (Snap Layouts) and close; edges resize; maximize and restore return to the same place. `src/gui/windows_tray.rs` compiled unchanged against a stand-in for `egui::Context` and parked, restored and removed its icon correctly. |
| Extra windows (call, corner notification, stickies) | Yes. A normal second window and an always-on-top popup open and close independently. |
| AccessKit tree exposed to screen readers | Yes, through UI Automation: buttons are found by name and can be pressed, and the text input exposes the value and text patterns. Inputs need an explicit accessible name. No screen reader was run by hand. |
| Runs without a hardware GPU on Windows (RDP, VM) | Yes on a Hyper-V VM with no hardware GPU. An egui window with the `glow` backend fails to start there (`egui_glow requires opengl 2.0+`), so today's app very likely fails on such machines too. RDP is not yet verified. |
| Binary size, idle RAM, idle CPU on Windows versus egui | Spike window on that VM: 22.0 MB executable, 54 MB working set (29 MB private), 0.06 s of CPU in 15 idle seconds and in 10 s of continuous mouse movement. No egui figure, because egui does not start there. |

## Alternatives Considered

| Option | Why rejected |
| :--- | :--- |
| Stay on egui and keep optimising | Does not remove whole-frame rebuilds or the lack of text shaping; the workarounds keep growing. |
| Rewrite in one long-lived branch | Freezes UI work on the main line or forces constant rebasing of 110k lines; no way to ship partial progress. |
| GPUI without a component library | Text input with IME, menus and popovers would be written from scratch; text input is already the highest-risk part. |
| Keep egui as a permanent fallback | Doubles UI maintenance indefinitely; revisit only if the no-GPU measurements show a real user population that cannot run GPUI. |
| A web-view shell (Tauri, Electron) | Contradicts the project's goal of a small native client with no bundled browser runtime. |
