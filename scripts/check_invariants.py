#!/usr/bin/env python3
"""Repository invariant checker (Inner Loop enforcement).

Every failure prints the exact rule violated and a concrete FIX ROOT CAUSE hint
so agents and developers repair the underlying invariant instead of patching
symptoms.
"""

from __future__ import annotations

import pathlib
import re
import subprocess
import sys
from dataclasses import dataclass

ROOT = pathlib.Path(__file__).resolve().parent.parent

LEGACY_GUI_RATCHET: dict[str, int] = {
    "src/tui.rs": 1,
}

def discover_gui_files() -> list[pathlib.Path]:
    """Both frontends: egui in `src/gui*` and GPUI in `src/gpui_ui/`."""
    return [
        ROOT / "src/gui.rs",
        *sorted((ROOT / "src/gui").rglob("*.rs")),
        *sorted((ROOT / "src/gpui_ui").rglob("*.rs")),
    ]


def discover_shared_files() -> list[pathlib.Path]:
    """Framework-free code shared by every frontend."""
    return [
        path for folder in ("app_core", "ui_core") for path in sorted((ROOT / "src" / folder).rglob("*.rs"))
    ]


def discover_frontend_files() -> list[pathlib.Path]:
    """GUI code plus the framework-free code it calls into."""
    return [*discover_gui_files(), *discover_shared_files()]


def discover_ui_thread_files() -> list[pathlib.Path]:
    return [
        path
        for path in discover_frontend_files()
        if path.relative_to(ROOT).as_posix() != "src/app_core/worker.rs"
    ]


def discover_strict_non_gui_modules() -> list[pathlib.Path]:
    excluded = {
        "src/gui.rs",
        "src/lib.rs",
        "src/main.rs",
        *LEGACY_GUI_RATCHET.keys(),
    }
    return [
        path
        for path in [*sorted((ROOT / "src").glob("*.rs")), *discover_shared_files()]
        if path.relative_to(ROOT).as_posix() not in excluded
    ]


def discover_crate_src_files() -> list[pathlib.Path]:
    crates_dir = ROOT / "crates"
    if not crates_dir.is_dir():
        return []
    return sorted(
        path
        for src_dir in crates_dir.glob("*/src")
        if src_dir.is_dir()
        for path in src_dir.rglob("*.rs")
    )


def discover_all_prod_rs_files() -> list[pathlib.Path]:
    return [*sorted((ROOT / "src").rglob("*.rs")), *discover_crate_src_files()]


GUI_FILES = discover_gui_files()
FRONTEND_FILES = discover_frontend_files()
UI_THREAD_FILES = discover_ui_thread_files()
STRICT_NON_GUI_MODULES = discover_strict_non_gui_modules()
ALL_PROD_RS_FILES = discover_all_prod_rs_files()

LITERAL_NUM_RE = re.compile(
    r"^[+-]?(?:\d+(?:_\d+)*(?:\.\d+(?:_\d+)*)?)(?:_?(?:f32|f64|usize|isize|u\d+|i\d+))?$"
)
WORKAROUND_COMMENT_RE = re.compile(
    r"//.*\b(?:HACK|WORKAROUND|TEMP\s*FIX|TEMPORARY\s*FIX|KLUDGE|XXX|FIXME|TODO)\b",
    re.IGNORECASE,
)
ZALO_HOST_LITERAL_RE = re.compile(
    r"https?://[a-z0-9._-]*zalo[a-z0-9._-]*(?:\.me|\.vn|\.com)"
)
ALLOW_ATTR_RE = re.compile(r"#!?\[allow\(([^)]+)\)\]")

LEGACY_HARDCODED_HOST_RATCHET: dict[str, int] = {
    "src/call.rs": 1,
    "src/chat.rs": 17,
    "src/gui/messages.rs": 1,
    "src/gui/stickers.rs": 2,
    "src/app_core/worker.rs": 4,
    "src/login.rs": 2,
    "src/session.rs": 51,
    "src/socket.rs": 1,
}

MAX_LINT_SUPPRESSIONS: dict[str, int] = {
    "unused_variables": 1,
    "clippy::result_large_err": 1,
    "clippy::too_many_arguments": 21,
}

# Ratchets: these technical-debt ceilings may only shrink, never grow.
MAX_REGULAR_COMMENTS = 1238
MAX_GUI_MANUAL_TIMERS = 33
# R13: hard-coded font sizes in GUI code. The type-scale migration brought this to 0, so the
# ratchet now works as a ban; theme.rs and type_scale.rs own the only numeric sizes.
MAX_FONT_SIZE_LITERALS = 0
FONT_SIZE_EXEMPT_FILES = {"src/gui/theme.rs"}
# R16: names that leave two versions of one module side by side.
STALE_NAME_RE = re.compile(r"(?:^|_)(?:old|new|v2|tmp|bak)$")
# R17: re-exports of moved modules under their old `gui` paths; they go away with S1.6.
MAX_MOVED_REEXPORTS = 5
MOVED_REEXPORT_RE = re.compile(
    r"^\s*pub(?:\([^)]*\))? use (?:crate::(?:\{.*)?(?:app_core|ui_core)|worker)\b"
)
UI_FRAMEWORK_RE = re.compile(r"\b(?:egui\w*|eframe|gpui\w*)\b")
# R14: hard-coded colors in GUI code. Every color outside theme.rs / tokens.rs comes from the
# palette or a named `tokens::fixed` constant; the migration brought this to 0 (a ban).
MAX_HARDCODED_COLORS = 0
COLOR_EXEMPT_FILES = {"src/gui/theme.rs"}
HARDCODED_COLOR_RE = re.compile(r"Color32::from_rgb(?:a_unmultiplied|a_premultiplied)?\(")
FONT_SIZE_LITERAL_RE = re.compile(
    r"\.size\(\s*\d+(?:\.\d+)?(?:_?f32)?\s*\)"
    r"|FontId::(?:proportional|monospace)\(\s*\d"
    r"|FontId::new\(\s*\d"
)


# R15: SQLite opened on the UI thread. Each open in GUI code (worker.rs excluded) is judged by
# its calling context, not its file: inside a closure handed to a background runner, or in a
# function every caller of which is such a context, it is off the UI thread. The rest may only
# shrink (P4 of batch 3 moved the display refreshes to `store_jobs`).
MAX_UI_THREAD_DB_OPENS = 13
DB_OPEN_RE = re.compile(
    r"MessageStore::(?:open|open_no_migrate|open_for_backup_account)\s*\("
    r"|rusqlite::Connection::open"
    # Library helpers that open the database from a path themselves.
    r"|scheduler::(?:schedule_message|list_pending_scheduled|update_scheduled_message"
    r"|cancel_scheduled_message|claim_due_scheduled_messages|release_claimed_in"
    r"|mark_scheduled_sent|mark_scheduled_failed|begin_send|recover_stale_sending_messages"
    r"|take_scheduled_for_send)\s*\("
)
BACKGROUND_RUNNER_RE = re.compile(
    r"thread::spawn|thread::Builder|spawn_blocking|tokio::spawn|\.spawn\("
    r"|\.submit\(|submit_with_reply\("
)


@dataclass
class Violation:
    rule: str
    location: str
    snippet: str
    fix_hint: str


def split_prod_lines(path: pathlib.Path) -> list[tuple[int, str]]:
    """Return 1-based production lines before the file's `#[cfg(test)]` block."""
    if not path.exists():
        return []
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    out: list[tuple[int, str]] = []
    for idx, line in enumerate(lines, start=1):
        if line.strip().startswith("#[cfg(test)]"):
            break
        out.append((idx, line))
    return out


def strip_strings_and_comments(line: str) -> str:
    """Mask string literals and line comments so code-pattern scans ignore prose."""
    out: list[str] = []
    i = 0
    n = len(line)
    in_str = False
    while i < n:
        ch = line[i]
        if not in_str and ch == "/" and i + 1 < n and line[i + 1] == "/":
            break
        if ch == '"' and (i == 0 or line[i - 1] != "\\"):
            if in_str:
                in_str = False
                out.append('"')
                i += 1
                continue
            # Ignore raw byte/string prefixes lightly; standard string toggle
            in_str = True
            out.append('"')
            i += 1
            continue
        if not in_str:
            out.append(ch)
        i += 1
    return "".join(out)


def check_r1_no_gui_unwrap() -> list[Violation]:
    violations: list[Violation] = []
    fix = (
        "FIX ROOT CAUSE: Replace `.unwrap()` / `.expect(...)` with `if let`, `match`, "
        "`let ... else`, or `unwrap_or_else` so UI/worker threads cannot panic on "
        "unexpected network payloads, cache misses, or window states."
    )
    for path in FRONTEND_FILES:
        for lineno, raw in split_prod_lines(path):
            code = strip_strings_and_comments(raw)
            if ".unwrap()" in code or ".expect(" in code:
                violations.append(
                    Violation(
                        rule="R1:no-gui-unwrap",
                        location=f"{path.relative_to(ROOT)}:{lineno}",
                        snippet=raw.strip(),
                        fix_hint=fix,
                    )
                )
    return violations


def extract_clamp_calls(text: str) -> list[tuple[int, str, str]]:
    """Find `.clamp(arg1, arg2)` calls and return (line_number, arg1, arg2)."""
    results: list[tuple[int, str, str]] = []
    needle = ".clamp("
    start = 0
    while True:
        idx = text.find(needle, start)
        if idx == -1:
            break
        lineno = text.count("\n", 0, idx) + 1
        pos = idx + len(needle)
        depth = 1
        comma_pos = -1
        end_pos = -1
        while pos < len(text) and depth > 0:
            c = text[pos]
            if c == "(":
                depth += 1
            elif c == ")":
                depth -= 1
                if depth == 0:
                    end_pos = pos
                    break
            elif c == "," and depth == 1 and comma_pos == -1:
                comma_pos = pos
            pos += 1
        if end_pos != -1 and comma_pos != -1:
            arg1 = " ".join(text[idx + len(needle) : comma_pos].split())
            arg2 = " ".join(text[comma_pos + 1 : end_pos].split())
            results.append((lineno, arg1, arg2))
            start = idx + len(needle)
        else:
            start = idx + len(needle)
    return results


def parse_literal(expr: str) -> float | None:
    m = LITERAL_NUM_RE.match(expr.strip())
    if not m:
        return None
    cleaned = re.sub(r"_?(?:f32|f64|usize|isize|u\d+|i\d+)$", "", expr.strip())
    cleaned = cleaned.replace("_", "")
    try:
        return float(cleaned)
    except ValueError:
        return None


def check_r2_safe_clamp() -> list[Violation]:
    violations: list[Violation] = []
    fix = (
        "FIX ROOT CAUSE: On minimized/narrow windows or malformed media metadata, dynamic "
        "bounds can invert (`max < min`) and panic `f32::clamp`. Guard with "
        "`.clamp(MIN.min(max), max)` or `.clamp(min, max.max(min))`."
    )
    for path in FRONTEND_FILES:
        prod_text = "\n".join(raw for _, raw in split_prod_lines(path))
        for lineno, arg1, arg2 in extract_clamp_calls(prod_text):
            lit1 = parse_literal(arg1)
            lit2 = parse_literal(arg2)
            if lit1 is not None and lit2 is not None:
                if lit1 > lit2:
                    violations.append(
                        Violation(
                            rule="R2:safe-clamp",
                            location=f"{path.relative_to(ROOT)}:{lineno}",
                            snippet=f".clamp({arg1}, {arg2})",
                            fix_hint=fix,
                        )
                    )
                continue
            # Dynamic bound(s): require explicit `.min(` on min or `.max(` on max
            has_guard = (".max(" in arg2) or (".min(" in arg1)
            # Zero lower bound vs non-negative upper expressions is still safer if .max(0.0),
            # flag positive literal min without .min(...) against dynamic max without .max(...)
            if not has_guard and lit1 is not None and lit1 > 0.0 and lit2 is None:
                violations.append(
                    Violation(
                        rule="R2:safe-clamp",
                        location=f"{path.relative_to(ROOT)}:{lineno}",
                        snippet=f".clamp({arg1}, {arg2})",
                        fix_hint=fix,
                    )
                )
    return violations


def check_r3_architecture_boundaries() -> list[Violation]:
    violations: list[Violation] = []
    fix = (
        "FIX ROOT CAUSE: Domain/protocol/storage modules under `src/` must not import "
        "`crate::gui`. Emit domain events, return `Result`, or accept a trait/sender "
        "injected by `src/app_core/worker.rs` instead."
    )
    for path in STRICT_NON_GUI_MODULES:
        for lineno, raw in split_prod_lines(path):
            code = strip_strings_and_comments(raw)
            if "crate::gui" in code:
                violations.append(
                    Violation(
                        rule="R3:arch-boundary",
                        location=f"{path.relative_to(ROOT)}:{lineno}",
                        snippet=raw.strip(),
                        fix_hint=fix,
                    )
                )
    for rel, max_allowed in LEGACY_GUI_RATCHET.items():
        path = ROOT / rel
        hits: list[tuple[int, str]] = []
        for lineno, raw in split_prod_lines(path):
            if "crate::gui" in strip_strings_and_comments(raw):
                hits.append((lineno, raw.strip()))
        if len(hits) > max_allowed:
            lineno, snippet = hits[-1]
            violations.append(
                Violation(
                    rule="R3:arch-boundary-ratchet",
                    location=f"{rel}:{lineno} (found {len(hits)} > limit {max_allowed})",
                    snippet=snippet,
                    fix_hint=fix,
                )
            )
    return violations


def check_r3_framework_boundaries() -> list[Violation]:
    """Shared code names no UI framework, and the two frontends do not reach into each other."""
    violations: list[Violation] = []
    egui_files = [p for p in GUI_FILES if "gpui_ui" not in p.parts]
    gpui_files = [p for p in GUI_FILES if "gpui_ui" in p.parts]
    # `main.rs` starts a frontend and `lib.rs` declares them.
    entry_points = {ROOT / "src/main.rs", ROOT / "src/lib.rs"}
    shared = [
        p
        for p in sorted((ROOT / "src").rglob("*.rs"))
        if p not in entry_points and p not in GUI_FILES and "bin" not in p.parts
    ]
    for files, banned, fix in [
        (
            shared,
            UI_FRAMEWORK_RE,
            "FIX ROOT CAUSE: Keep toolkit types in `src/gui*` or `src/gpui_ui/`; pass plain values "
            "or `app_core::UiWaker` through shared code.",
        ),
        (egui_files, re.compile(r"\bgpui_ui\b"), "FIX ROOT CAUSE: Put what both frontends need in `src/ui_core/`."),
        (gpui_files, re.compile(r"\bgui\b"), "FIX ROOT CAUSE: Put what both frontends need in `src/ui_core/`."),
    ]:
        for path in files:
            for lineno, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
                if banned.search(strip_strings_and_comments(raw)):
                    violations.append(
                        Violation(
                            rule="R3:framework-boundary",
                            location=f"{path.relative_to(ROOT)}:{lineno}",
                            snippet=raw.strip(),
                            fix_hint=fix,
                        )
                    )
    return violations


def check_r16_stale_names() -> list[Violation]:
    return [
        Violation(
            rule="R16:stale-name",
            location=path.relative_to(ROOT).as_posix(),
            snippet=path.stem,
            fix_hint="FIX ROOT CAUSE: Replace the old module instead of keeping a second version beside it.",
        )
        for path in ALL_PROD_RS_FILES
        if STALE_NAME_RE.search(path.stem) or STALE_NAME_RE.search(path.parent.name)
    ]


def check_r17_moved_reexports() -> list[Violation]:
    hits = [
        (f"{path.relative_to(ROOT)}:{lineno}", raw.strip())
        for path in GUI_FILES
        for lineno, raw in split_prod_lines(path)
        if MOVED_REEXPORT_RE.search(raw)
    ]
    if len(hits) <= MAX_MOVED_REEXPORTS:
        return []
    return [
        Violation(
            rule="R17:moved-reexports",
            location=f"{hits[-1][0]} (found {len(hits)} > limit {MAX_MOVED_REEXPORTS})",
            snippet=hits[-1][1],
            fix_hint="FIX ROOT CAUSE: Import the item from `crate::app_core` or `crate::ui_core` where it is used.",
        )
    ]


def check_r4_fragile_patterns_and_workaround_comments() -> list[Violation]:
    violations: list[Violation] = []
    sleep_fix = (
        "FIX ROOT CAUSE: Never call `thread::sleep` on the immediate-mode egui UI thread; "
        "it freezes IME input and scrolling. Move blocking waits into `src/app_core/worker.rs` "
        "or use non-blocking frame state transitions."
    )
    for path in UI_THREAD_FILES:
        for lineno, raw in split_prod_lines(path):
            code = strip_strings_and_comments(raw)
            if "thread::sleep(" in code:
                violations.append(
                    Violation(
                        rule="R4:no-ui-thread-sleep",
                        location=f"{path.relative_to(ROOT)}:{lineno}",
                        snippet=raw.strip(),
                        fix_hint=sleep_fix,
                    )
                )

    comment_fix = (
        "FIX ROOT CAUSE: Remove HACK/WORKAROUND/TEMP FIX/FIXME justification comments by "
        "fixing the underlying state or API invariant and locking it with a unit/property test."
    )
    for path in ALL_PROD_RS_FILES:
        for lineno, raw in split_prod_lines(path):
            if WORKAROUND_COMMENT_RE.search(raw):
                violations.append(
                    Violation(
                        rule="R4:no-workaround-comments",
                        location=f"{path.relative_to(ROOT)}:{lineno}",
                        snippet=raw.strip(),
                        fix_hint=comment_fix,
                    )
                )
    return violations


def check_r5_data_hygiene() -> list[Violation]:
    violations: list[Violation] = []
    tracked_fix = (
        "FIX ROOT CAUSE: Never commit runtime account databases, session tokens, or logs. "
        "Run `git rm --cached <file>` and ensure `.gitignore` covers `session.json`, "
        "`accounts/`, `*.db`, and `crash.log`."
    )
    try:
        res = subprocess.run(
            ["git", "ls-files"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        if res.returncode == 0:
            forbidden_re = re.compile(
                r"(^|/)session\.json$|^accounts/|\.db$|\.db-(?:wal|shm)$|(^|/)crash\.log$|(^|/)app_lock\.json$"
            )
            for tracked in res.stdout.splitlines():
                if forbidden_re.search(tracked.strip()):
                    violations.append(
                        Violation(
                            rule="R5:no-tracked-secrets",
                            location=tracked.strip(),
                            snippet=tracked.strip(),
                            fix_hint=tracked_fix,
                        )
                    )
    except OSError:
        pass

    allowed_session_writers = {"src/session.rs", "src/account_manager.rs"}
    write_fix = (
        "FIX ROOT CAUSE: Route all `session.json` writes through `Session::save` / "
        "`account_manager` so multi-account isolation and atomic writes are never bypassed."
    )
    for path in sorted((ROOT / "src").rglob("*.rs")):
        rel = path.relative_to(ROOT).as_posix()
        if rel in allowed_session_writers:
            continue
        for lineno, raw in split_prod_lines(path):
            if "fs::write" in raw and "session.json" in raw:
                violations.append(
                    Violation(
                        rule="R5:no-direct-session-write",
                        location=f"{rel}:{lineno}",
                        snippet=raw.strip(),
                        fix_hint=write_fix,
                    )
                )
    return violations


def check_r6_comment_budget() -> list[Violation]:
    violations: list[Violation] = []
    regular_count = 0
    for path in ALL_PROD_RS_FILES:
        for _, raw in split_prod_lines(path):
            s = raw.strip()
            if s.startswith("//") and not (s.startswith("///") or s.startswith("//!")):
                regular_count += 1
    if regular_count > MAX_REGULAR_COMMENTS:
        violations.append(
            Violation(
                rule="R6:comment-budget-ratchet",
                location=f"src/**/*.rs + crates/*/src/**/*.rs (count={regular_count} > limit={MAX_REGULAR_COMMENTS})",
                snippet=f"{regular_count} regular // comments in production code",
                fix_hint=(
                    f"FIX ROOT CAUSE: Agents must not add `//` comments to justify workarounds or "
                    f"restate obvious code. Express intent with clear types/helpers/tests and keep "
                    f"regular `//` comments <= {MAX_REGULAR_COMMENTS}."
                ),
            )
        )
    return violations


def check_r7_no_new_manual_timers() -> list[Violation]:
    violations: list[Violation] = []
    timer_count = 0
    last_hit = ""
    for path in FRONTEND_FILES:
        for lineno, raw in split_prod_lines(path):
            code = strip_strings_and_comments(raw)
            if "Instant::now()" in code:
                timer_count += 1
                last_hit = f"{path.relative_to(ROOT)}:{lineno}"
    if timer_count > MAX_GUI_MANUAL_TIMERS:
        violations.append(
            Violation(
                rule="R7:no-new-manual-timers",
                location=f"{last_hit} (count={timer_count} > limit={MAX_GUI_MANUAL_TIMERS})",
                snippet=f"{timer_count} Instant::now() calls in the frontend and shared code",
                fix_hint=(
                    f"FIX ROOT CAUSE: Do not add ad-hoc `Instant::now()` manual timers in GUI code; "
                    f"they introduce subtle polling/debounce bugs. Model transitions explicitly or drive "
                    f"timed events from `src/app_core/worker.rs` (limit <= {MAX_GUI_MANUAL_TIMERS})."
                ),
            )
        )
    return violations


def check_r13_font_size_literals() -> list[Violation]:
    violations: list[Violation] = []
    hits: list[tuple[str, str]] = []
    for path in GUI_FILES:
        rel = path.relative_to(ROOT).as_posix()
        if rel in FONT_SIZE_EXEMPT_FILES:
            continue
        lines = split_prod_lines(path)
        masked = "\n".join(strip_strings_and_comments(raw) for _, raw in lines)
        for match in FONT_SIZE_LITERAL_RE.finditer(masked):
            lineno = lines[masked.count("\n", 0, match.start())][0]
            hits.append((f"{rel}:{lineno}", match.group(0).replace("\n", " ")))
    if len(hits) > MAX_FONT_SIZE_LITERALS:
        for location, snippet in hits[: max(1, 20 - MAX_FONT_SIZE_LITERALS)]:
            violations.append(
                Violation(
                    rule="R13:font-size-literal-ratchet",
                    location=f"{location} (count={len(hits)} > limit={MAX_FONT_SIZE_LITERALS})",
                    snippet=snippet,
                    fix_hint=(
                        "FIX ROOT CAUSE: Do not hard-code font sizes in GUI code. Pick a semantic role: "
                        "`RichText::new(t).role(TextRole::Caption)` or `role_font(TextRole::Body)` / "
                        "`role_font_weighted(role, Weight::SemiBold)` (see `src/ui_core/type_scale.rs`). "
                        "Icon-only glyphs use `.icon_size(px)` / `icon_font(px)`; "
                        f"limit <= {MAX_FONT_SIZE_LITERALS}."
                    ),
                )
            )
    return violations


def check_r14_palette_only() -> list[Violation]:
    violations: list[Violation] = []
    hits: list[tuple[str, str]] = []
    for path in GUI_FILES:
        rel = path.relative_to(ROOT).as_posix()
        if rel in COLOR_EXEMPT_FILES:
            continue
        for lineno, raw in split_prod_lines(path):
            code = strip_strings_and_comments(raw)
            if HARDCODED_COLOR_RE.search(code):
                hits.append((f"{rel}:{lineno}", raw.strip()))
    if len(hits) > MAX_HARDCODED_COLORS:
        for location, snippet in hits[: max(1, 20 - MAX_HARDCODED_COLORS)]:
            violations.append(
                Violation(
                    rule="R14:palette-only-ratchet",
                    location=f"{location} (count={len(hits)} > limit={MAX_HARDCODED_COLORS})",
                    snippet=snippet,
                    fix_hint=(
                        "FIX ROOT CAUSE: Do not hard-code colors in GUI code; they ignore theme.json and "
                        "the light/dark modes. Use a `ThemePalette` field (add one to `tokens::DARK`/`LIGHT` "
                        "for both modes if needed), a named `tokens::fixed` constant via `rgb()`/`rgba()`, "
                        "`with_alpha(pal.x, a)`, or `Color32::from_black_alpha`/`from_white_alpha` for "
                        f"neutral veils (limit <= {MAX_HARDCODED_COLORS})."
                    ),
                )
            )
    return violations


def check_r8_no_windows_powershell_gui_notify() -> list[Violation]:
    violations: list[Violation] = []
    fix = (
        "FIX ROOT CAUSE: On Windows, chat/reaction/background alerts must use the custom "
        "ctdozlite corner popup (`IncomingPopupState`) and `crate::media::play_notification_chime()`, "
        "never PowerShell `os_notify`. Gate any `os_notify::notify*`/`play_notification_sound` in "
        "GUI files behind `#[cfg(not(target_os = \"windows\"))]`."
    )
    notify_re = re.compile(r"os_notify::(?:notify|notify_chat_batch|play_notification_sound)\s*\(")
    for path in FRONTEND_FILES:
        lines = split_prod_lines(path)
        for idx, (lineno, raw) in enumerate(lines):
            code = strip_strings_and_comments(raw)
            if not notify_re.search(code):
                continue
            window_prev = "\n".join(prev_raw for _, prev_raw in lines[max(0, idx - 6) : idx])
            if 'not(target_os = "windows")' not in window_prev:
                violations.append(
                    Violation(
                        rule="R8:no-windows-powershell-notify",
                        location=f"{path.relative_to(ROOT)}:{lineno}",
                        snippet=raw.strip(),
                        fix_hint=fix,
                    )
                )
    return violations


def strip_line_comment(line: str) -> str:
    """Strip trailing `//` line comments while preserving string literal contents."""
    out: list[str] = []
    i = 0
    n = len(line)
    in_str = False
    while i < n:
        ch = line[i]
        if not in_str and ch == "/" and i + 1 < n and line[i + 1] == "/":
            break
        if ch == '"' and (i == 0 or line[i - 1] != "\\"):
            in_str = not in_str
        out.append(ch)
        i += 1
    return "".join(out)


def check_r9_hardcoded_zalo_hosts() -> list[Violation]:
    violations: list[Violation] = []
    fix = (
        "FIX ROOT CAUSE: All Zalo service hosts belong in `src/endpoints.rs` (`DEFAULT_BASE`, "
        "`SERVICE_SPECS`, etc.). Replace inline `https://*zalo*` literals with constants or "
        "getters from `crate::endpoints`."
    )
    for path in ALL_PROD_RS_FILES:
        rel = path.relative_to(ROOT).as_posix()
        if rel == "src/endpoints.rs" or rel.startswith("src/bin/"):
            continue
        hits: list[tuple[int, str]] = []
        for lineno, raw in split_prod_lines(path):
            code = strip_line_comment(raw)
            if ZALO_HOST_LITERAL_RE.search(code):
                hits.append((lineno, raw.strip()))
        max_allowed = LEGACY_HARDCODED_HOST_RATCHET.get(rel, 0)
        if len(hits) > max_allowed:
            lineno, snippet = hits[-1]
            violations.append(
                Violation(
                    rule="R9:no-hardcoded-zalo-hosts",
                    location=f"{rel}:{lineno} (found {len(hits)} > limit {max_allowed})",
                    snippet=snippet,
                    fix_hint=fix,
                )
            )
    return violations


def check_r10_lint_suppressions() -> list[Violation]:
    violations: list[Violation] = []
    fix = (
        "FIX ROOT CAUSE: Do not silence warnings with `#[allow(...)]` or `#![allow(...)]`. "
        "Remove dead items, narrow platform compilation with `#[cfg(...)]`, or refactor the "
        "signature/control flow cleanly."
    )
    found_map: dict[str, list[tuple[str, int, str]]] = {}
    for path in ALL_PROD_RS_FILES:
        rel = path.relative_to(ROOT).as_posix()
        for lineno, raw in split_prod_lines(path):
            code = strip_line_comment(raw)
            for match in ALLOW_ATTR_RE.finditer(code):
                for token in match.group(1).split(","):
                    name = token.strip()
                    if name:
                        found_map.setdefault(name, []).append((rel, lineno, raw.strip()))
    for name, entries in sorted(found_map.items()):
        max_allowed = MAX_LINT_SUPPRESSIONS.get(name, 0)
        if len(entries) > max_allowed:
            rel, lineno, snippet = entries[-1]
            violations.append(
                Violation(
                    rule="R10:lint-suppression-ratchet",
                    location=f"{rel}:{lineno} (allow({name}) count={len(entries)} > limit {max_allowed})",
                    snippet=snippet,
                    fix_hint=fix,
                )
            )
    return violations


def check_r11_no_legacy_root_re_notes() -> list[Violation]:
    legacy_dir = ROOT / "re-notes"
    if not legacy_dir.is_dir():
        return []
    files = sorted(p for p in legacy_dir.rglob("*") if p.is_file())
    if not files:
        return []
    first = files[0].relative_to(ROOT).as_posix()
    return [
        Violation(
            rule="R11:no-legacy-root-re-notes",
            location=f"{first} (found {len(files)} file(s) under re-notes/)",
            snippet=first,
            fix_hint=(
                "FIX ROOT CAUSE: Legacy top-level `re-notes/` was consolidated into `docs/re-notes/`. "
                "Place protocol notes in `docs/re-notes/` and never dump retired code comments into markdown files."
            ),
        )
    ]


def check_r12_canonical_group_id_boundary() -> list[Violation]:
    """Allow `format!(\"g{...}\")` strictly inside `chat::group_wire_id` (`#287`)."""
    violations: list[Violation] = []
    pattern = re.compile(r'format!\(\s*"g(?:\{|\{\})')
    fix = (
        "FIX ROOT CAUSE: Use canonical bare `<gid>` (`crate::chat::canonical_group_id`) in domain/"
        "store code, and format `g<gid>` wire IDs exclusively through `crate::chat::group_wire_id`."
    )
    in_wire_helper = False
    for path in ALL_PROD_RS_FILES:
        rel = path.relative_to(ROOT).as_posix()
        for lineno, raw in split_prod_lines(path):
            code = strip_line_comment(raw)
            if rel == "src/chat.rs":
                if "pub fn group_wire_id(" in code:
                    in_wire_helper = True
                elif in_wire_helper and raw.strip() == "}":
                    in_wire_helper = False
            if pattern.search(code) and not (rel == "src/chat.rs" and in_wire_helper):
                violations.append(
                    Violation(
                        rule="R12:canonical-group-id-boundary",
                        location=f"{rel}:{lineno}",
                        snippet=raw.strip(),
                        fix_hint=fix,
                    )
                )
    return violations
_RAW_STR_RE = re.compile(r'b?r(#*)"')
_CHAR_RE = re.compile(r"'(\\.[^']{0,8}|[^'\\])'")
_FN_RE = re.compile(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)")


def mask_rust(text: str) -> str:
    """Blank comments, strings and char literals (newlines kept) so brackets can be matched."""
    out = list(text)
    i, n = 0, len(text)

    def blank(a: int, b: int) -> None:
        for k in range(a, b):
            if out[k] != "\n":
                out[k] = " "

    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            j = n if j < 0 else j
            blank(i, j)
            i = j
            continue
        if text.startswith("/*", i):
            j = text.find("*/", i + 2)
            j = n if j < 0 else j + 2
            blank(i, j)
            i = j
            continue
        m = _RAW_STR_RE.match(text, i)
        if m and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            end = '"' + m.group(1)
            j = text.find(end, i + len(m.group(0)))
            j = n if j < 0 else j + len(end)
            blank(i + len(m.group(0)), max(i + len(m.group(0)), j - len(end)))
            i = j
            continue
        if text[i] == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            blank(i + 1, min(j, n))
            i = j + 1
            continue
        if text[i] == "'":
            m = _CHAR_RE.match(text, i)
            if m:
                blank(i + 1, i + len(m.group(0)) - 1)
                i += len(m.group(0))
                continue
        i += 1
    return "".join(out)


def _enclosing(code: str, positions: list[int]) -> dict[int, list[int]]:
    """Open-bracket positions enclosing each of `positions` (outermost first)."""
    targets = sorted(set(positions))
    found: dict[int, list[int]] = {}
    stack: list[int] = []
    ti = 0
    for i, c in enumerate(code):
        while ti < len(targets) and targets[ti] == i:
            found[i] = list(stack)
            ti += 1
        if c in "({[":
            stack.append(i)
        elif c in ")}]" and stack:
            stack.pop()
    return found


def _header(code: str, opener: int) -> str:
    """Text that introduces the block or call opened at `opener` (since the previous ; { })."""
    window = code[max(0, opener - 600) : opener + 1]
    cut = max(window.rfind(ch, 0, len(window) - 1) for ch in ";{}")
    return window[cut + 1 :]


def _context(code: str, enclosing: list[int]) -> tuple[bool, str | None]:
    """(inside a background runner, innermost enclosing fn name)."""
    fn_name = None
    for opener in reversed(enclosing):
        head = _header(code, opener)
        if fn_name is None and code[opener] == "{":
            fm = _FN_RE.search(head)
            if fm:
                fn_name = fm.group(1)
                # A fn item ends the closure chain: what calls it decides.
                return False, fn_name
        if BACKGROUND_RUNNER_RE.search(head):
            return True, fn_name
    return False, fn_name


def ui_thread_db_opens(sources: dict[str, str], background_files: set[str]) -> list[tuple[str, int, str | None]]:
    """DB opens in `sources` (path -> text) that run on the UI thread.

    An open is off the UI thread when a closure around it is handed to a background runner, when
    its file is in `background_files`, or when its enclosing function is only ever called from
    such places (followed through up to four calling functions).
    """
    masked = {path: mask_rust(text) for path, text in sources.items()}
    calls: dict[str, list[tuple[str, int]]] = {}
    call_re = re.compile(r"(?<![A-Za-z0-9_])(?:self\.|Self::|super::)?([a-z_][a-z0-9_]*)\s*\(")
    for path, code in masked.items():
        for m in call_re.finditer(code):
            before = code[max(0, m.start() - 3) : m.start()]
            if before.endswith("fn "):
                continue
            # `x.name(` is a method of another value (e.g. `hasher.update(`), not this function.
            qualified = m.group(0).startswith(("self.", "Self::", "super::"))
            if not qualified and code[m.start() - 1 : m.start()] == ".":
                continue
            calls.setdefault(m.group(1), []).append((path, m.start(1)))
    enclosing_cache: dict[str, dict[int, list[int]]] = {}

    def context_at(path: str, pos: int) -> tuple[bool, str | None]:
        if path in background_files:
            return True, None
        cache = enclosing_cache.setdefault(path, {})
        if pos not in cache:
            cache.update(_enclosing(masked[path], [pos]))
        return _context(masked[path], cache[pos])

    def off_ui(path: str, pos: int, depth: int, seen: frozenset[str]) -> bool:
        background, fn_name = context_at(path, pos)
        if background:
            return True
        if fn_name is None or depth == 0 or fn_name in seen or fn_name == "main":
            return False
        sites = calls.get(fn_name, [])
        if not sites:
            return False
        return all(off_ui(p, q, depth - 1, seen | {fn_name}) for p, q in sites)

    result = []
    for path, code in masked.items():
        if path in background_files:
            continue
        for m in DB_OPEN_RE.finditer(code):
            if not off_ui(path, m.start(), 4, frozenset()):
                line = code.count("\n", 0, m.start()) + 1
                result.append((path, line, context_at(path, m.start())[1]))
    return result


def _r15_self_test() -> list[str]:
    """Fixtures the R15 analysis must classify right; a failure here fails R15."""
    fixture = {
        "a.rs": (
            "fn on_click(&mut self) { let s = MessageStore::open(&db); }\n"
            "fn bg(&self) { std::thread::spawn(move || { let s = MessageStore::open(&db); }); }\n"
            "fn job(&self) { crate::store_jobs::shared().submit_with_reply(db, \"l\", move |st| { MessageStore::open(&x) }, |r| {}); }\n"
            "fn helper(db: &str) { let s = MessageStore::open(db); }\n"
            "fn caller(&self) { std::thread::spawn(move || { helper(&db); }); }\n"
            "fn shared(db: &str) { let s = MessageStore::open(db); }\n"
            "fn ui_caller(&self) { shared(&db); }\n"
            "fn bg_caller(&self) { std::thread::spawn(move || shared(&db)); }\n"
            "fn update(&mut self) { let s = MessageStore::open(&db); }\n"
            "fn other(&self) { std::thread::spawn(move || hasher.update(&db)); }\n"
            "fn quoted(&self) { let t = \"MessageStore::open(\"; let c = '{'; }\n"
        ),
        "worker.rs": "fn w() { MessageStore::open(&db); }\n",
    }
    found = {(p, line) for p, line, _ in ui_thread_db_opens(fixture, {"worker.rs"})}
    expected = {("a.rs", 1), ("a.rs", 6), ("a.rs", 9)}
    if found != expected:
        return [f"R15 analysis self-test: expected UI-thread opens {sorted(expected)}, got {sorted(found)}"]
    return []


def check_r15_ui_thread_db_opens() -> list[Violation]:
    errors = _r15_self_test()
    if errors:
        return [
            Violation(
                rule="R15:ui-thread-db-open",
                location="scripts/check_invariants.py",
                snippet=errors[0],
                fix_hint="FIX ROOT CAUSE: repair the context analysis of R15 before trusting its count.",
            )
        ]
    sources = {
        path.relative_to(ROOT).as_posix(): path.read_text(encoding="utf-8") for path in FRONTEND_FILES
    }
    sites = ui_thread_db_opens(sources, {"src/app_core/worker.rs"})
    if len(sites) <= MAX_UI_THREAD_DB_OPENS:
        return []
    listing = ", ".join(f"{p}:{line}" for p, line, _ in sites)
    return [
        Violation(
            rule="R15:ui-thread-db-open",
            location=f"{len(sites)} > limit {MAX_UI_THREAD_DB_OPENS}",
            snippet=listing,
            fix_hint=(
                "FIX ROOT CAUSE: Do not open SQLite on the UI thread. Queue the work with "
                "`crate::store_jobs::shared().submit_with_reply` and apply the result from a GuiEvent "
                f"checked against the account stamp (limit <= {MAX_UI_THREAD_DB_OPENS})."
            ),
        )
    ]


def main() -> int:
    if "--list-ui-db-opens" in sys.argv:
        sources = {
            path.relative_to(ROOT).as_posix(): path.read_text(encoding="utf-8") for path in FRONTEND_FILES
        }
        for p, line, fn_name in ui_thread_db_opens(sources, {"src/app_core/worker.rs"}):
            print(f"{p}:{line} fn={fn_name}")
        return 0
    checks = [
        ("R1 Panic-free GUI (.unwrap/.expect)", check_r1_no_gui_unwrap),
        ("R2 Safe dynamic .clamp(min, max)", check_r2_safe_clamp),
        ("R3 Layer boundaries (non-GUI -> GUI)", check_r3_architecture_boundaries),
        ("R3 UI framework boundaries (shared code, egui <-> GPUI)", check_r3_framework_boundaries),
        (
            "R4 No UI sleep & no HACK/WORKAROUND comments",
            check_r4_fragile_patterns_and_workaround_comments,
        ),
        ("R5 Session/data & git tracking hygiene", check_r5_data_hygiene),
        (f"R6 Regular comment ratchet (<= {MAX_REGULAR_COMMENTS})", check_r6_comment_budget),
        (f"R7 Manual GUI timer ratchet (<= {MAX_GUI_MANUAL_TIMERS})", check_r7_no_new_manual_timers),
        ("R8 Custom popup on Windows (no PowerShell notify)", check_r8_no_windows_powershell_gui_notify),
        ("R9 Single source of truth for Zalo hosts (endpoints.rs)", check_r9_hardcoded_zalo_hosts),
        ("R10 Lint suppression ratchet (allow attributes)", check_r10_lint_suppressions),
        ("R11 Legacy top-level re-notes prohibition", check_r11_no_legacy_root_re_notes),
        ("R12 Canonical group ID boundary (group_wire_id)", check_r12_canonical_group_id_boundary),
        (f"R13 Font size literal ratchet (<= {MAX_FONT_SIZE_LITERALS})", check_r13_font_size_literals),
        (f"R14 Palette-only colors ratchet (<= {MAX_HARDCODED_COLORS})", check_r14_palette_only),
        (f"R15 UI-thread SQLite open ratchet (<= {MAX_UI_THREAD_DB_OPENS})", check_r15_ui_thread_db_opens),
        ("R16 No second versions of a module (_old/_new/_v2/_tmp/_bak)", check_r16_stale_names),
        (f"R17 Moved-module re-export ratchet (<= {MAX_MOVED_REEXPORTS})", check_r17_moved_reexports),
    ]

    all_violations: list[Violation] = []
    for label, fn in checks:
        found = fn()
        status = "PASS" if not found else f"FAIL ({len(found)})"
        print(f"[{status}] {label}")
        all_violations.extend(found)

    if not all_violations:
        print("\nAll repository invariants satisfied (0 violations).")
        return 0

    print(f"\nFound {len(all_violations)} invariant violation(s):\n")
    for v in all_violations:
        print(f"- [{v.rule}] {v.location}")
        print(f"    code: {v.snippet}")
        print(f"    {v.fix_hint}\n")
    return 1


if __name__ == "__main__":
    sys.exit(main())
