# ADR-0005: Move the Desktop UI from egui to GPUI

- **Status:** proposed
- **Date:** 2026-12-25
- **Deciders:** 1807zalo maintainers

## Context

The desktop UI is built on `eframe`/`egui` 0.38.1 with the `glow` (OpenGL) backend: about 110k lines in `src/gui.rs` and `src/gui/`. No earlier ADR records why egui was chosen. Three costs of the immediate-mode model have grown with the app:

- **Idle work.** egui rebuilds the whole frame on every repaint. The UI keeps itself alive with 51 `request_repaint_after` timers, and `GuiTx::send` requests a repaint for every worker event.
- **Text.** egui does not shape text. The project carries its own workarounds: `src/text_norm.rs`, `src/gui/color_emoji.rs`, the cmap rewriting in `src/system_font.rs`, and IME event rewriting inside the frame loop for Vietnamese and CJK input.
- **Maintainability.** All UI state lives in one struct, `ZaloGuiApp`, and four files exceed 12k lines each. State and drawing code are interleaved, so behaviour is mostly tested by reading source text (about 77 of the 233 test files).

The worker boundary is already message-based (`WorkerCmd`, `GuiEvent`), but it leaks egui types: `GuiTx` holds an `egui::Context`, `GuiEvent` carries `egui::ColorImage`, and `call.rs`, `media.rs` and `single_instance.rs` take an `egui::Context` to wake the UI.

GPUI 0.3.0 (Apache-2.0, published 2026-12-09) is a retained, GPU-accelerated framework that redraws only when state changes, shapes text natively, supports platform IME, and ships AccessKit integration. `gpui-component` 1.1.0 (Apache-2.0) supplies inputs, dialogs, menus and virtual lists on top of it and pins `gpui = "=0.3.0"`. Both licenses are compatible with this project's `MIT OR Apache-2.0`.

## Decision

We move the desktop UI to GPUI 0.3.0 with `gpui-component` 1.1.0, screen by screen, while the egui UI stays buildable. The look, layout and behaviour of the UI do not change in this migration; only the rendering backend does.

1. **Split the core first.** Worker, `GuiEvent`, `WorkerCmd` and `GuiTx` move to `src/app_core/`; egui-free UI logic moves to `src/ui_core/`. A `UiWaker` trait replaces `egui::Context` outside the UI, and a neutral RGBA image type replaces `egui::ColorImage`.
2. **Two frontends behind cargo features.** `ui-egui` (default) keeps `src/gui*`. `ui-gpui` adds `src/gpui_ui/` and a `--gpui` flag. The two UI trees never import each other.
3. **One copy of the logic.** For each screen, state and its `GuiEvent` handling are extracted from `ZaloGuiApp` into `app_core/model/`, and both frontends use that model.
4. **Threading is unchanged.** The `zalo-worker` thread keeps its own Tokio runtime. The GPUI side receives events on a foreground task, applies them within the existing 8 ms budget and calls `cx.notify()`.
5. **Windows first.** Windows 10/11 x86_64 reaches parity first; Linux and macOS follow before the default flips.
6. **Beta only.** Every release cut during the migration is a prerelease (`X.Y.Z-beta.N`). `ci-release.yml` already marks hyphenated versions as prereleases and the updater does not offer them to stable users. A stable release happens only on the maintainers' explicit request after the migration is complete.

## Consequences

- Positive: redraw only on state change; native shaping, colour emoji and IME; smaller, testable views; behaviour tests against models instead of source text.
- Negative: two frontends to keep building until cutover; GPUI is pre-1.0 and may break APIs between releases, so both crates are pinned exactly; rendering moves from OpenGL to DirectX 11 on Windows and `wgpu` (Vulkan/GLES) on Linux, which changes the minimum GPU requirements and the `.deb` runtime dependencies; about half of the test suite references `src/gui` paths and must move with the code; the binary grows substantially (see Feasibility Evidence), which works against the project's "lightweight" positioning; GPUI tracks the latest stable Rust with no MSRV promise, so the build toolchain must stay current.
- Follow-ups: remove `text_norm.rs` (if the TUI does not need it), `color_emoji.rs`, the cmap rewriting and the Win32 frameless-window subclassing once the GPUI UI is the only one; extend `scripts/check_invariants.py` so its GUI rules cover `src/gpui_ui/`.

## Feasibility Evidence

Measured on 2026-12-25 with a throwaway spike (a window with a label, a `gpui-component` text input and a button; not part of this repository) on Ubuntu 24.04 x86_64, Rust 1.101.0, release profile. Items marked "not yet verified" are gates: the migration does not proceed past the core split until each is confirmed.

| Question | Result |
| :--- | :--- |
| Builds on Linux x86_64 | Yes. Needs Rust newer than 1.97 (`gpui` 0.3.0 uses `std::mem::DropGuard`; 1.97.0 fails, 1.101.0 builds) and the `libxkbcommon-dev` and `libxkbcommon-x11-dev` packages, which CI does not install today. |
| Runs without a hardware GPU on Linux | Yes, under Xvfb with Mesa's software Vulkan driver. Vietnamese text with stacked diacritics renders correctly and typed text reaches the input. |
| Binary size on Linux, stripped | Bare GPUI window: 28.7 MB. With `gpui-component`: 39.3 MB (60.1 MB unstripped). Dropping the bundled icon assets does not change it. The egui app was recorded at about 17.2 MB stripped in `docs/KE_HOACH_UI_UX.md`, an older figure, so treat the ratio as indicative only. The shipped Windows executable keeps its symbols and is 84 MB in v0.28.1 (37 MB as an installer). Windows uses DirectX 11 instead of `wgpu`; its spike has not been measured. |
| Memory and CPU on Linux, software rendering | 155 MB resident for the spike window; 0.5 s of CPU in 20 s with a focused input (blinking caret). Software rendering inflates both, so these are upper bounds, not a comparison with egui. |
| Builds on Windows MSVC | Partly. `cargo check --target x86_64-pc-windows-msvc` passes from Linux in the dev profile. A release build compiles HLSL shaders with `fxc.exe` from the Windows SDK, so it can only be produced on Windows (or with prebuilt shaders via `GPUI_SHADERS_DIR`); linking and running on Windows are not yet verified. |
| Windows manifest/icon conflict with `build.rs` | not yet verified |
| Vietnamese Telex/VNI and CJK IME in the multi-line input | not yet verified |
| Frameless window, resize, hide-to-tray with the existing Win32 tray code | not yet verified |
| Extra windows (call, corner notification, stickies) | not yet verified |
| AccessKit tree exposed to screen readers | not yet verified |
| Runs without a hardware GPU on Windows (RDP, VM) | not yet verified |
| Binary size, idle RAM, idle CPU on Windows versus egui | not yet verified |

## Alternatives Considered

| Option | Why rejected |
| :--- | :--- |
| Stay on egui and keep optimising | Does not remove whole-frame rebuilds or the lack of text shaping; the workarounds keep growing. |
| Rewrite in one long-lived branch | Freezes UI work on the main line or forces constant rebasing of 110k lines; no way to ship partial progress. |
| GPUI without a component library | Text input with IME, menus and popovers would be written from scratch; text input is already the highest-risk part. |
| Keep egui as a permanent fallback | Doubles UI maintenance indefinitely; revisit only if the no-GPU measurements show a real user population that cannot run GPUI. |
| A web-view shell (Tauri, Electron) | Contradicts the project's goal of a small native client with no bundled browser runtime. |
