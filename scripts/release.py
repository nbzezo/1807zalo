#!/usr/bin/env python3
"""Prepare a ctdozlite release, or check that the release metadata is consistent.

Prepare (bumps Cargo.toml + Cargo.lock and turns [Unreleased] into a dated section):
    python3 scripts/release.py patch            # 0.2.0 -> 0.2.1
    python3 scripts/release.py minor            # 0.2.0 -> 0.3.0
    python3 scripts/release.py 0.3.0-beta.1     # explicit version (pre-release)
    python3 scripts/release.py minor --skip-tests

Check (used by CI on every push and pull request):
    python3 scripts/release.py --check

Pushing the resulting commit to main makes .github/workflows/ci-release.yml build every
installer and, after approval in the `release` environment, publish tag v<version>.
"""
from __future__ import annotations

import argparse
import datetime
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CARGO_TOML = ROOT / "Cargo.toml"
CARGO_LOCK = ROOT / "Cargo.lock"
CHANGELOG = ROOT / "CHANGELOG.md"
UNRELEASED = "## [Unreleased]"

SEMVER = re.compile(
    r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(?:-((?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*)(?:\.(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*))*))?$"
)
PACKAGE_VERSION = re.compile(r'(?ms)^(\[package\]\n(?:(?!^\[).)*?^version = ")([^"]+)(")')
LOCK_VERSION = re.compile(r'(?m)^(name = "ctdozlite"\nversion = ")([^"]+)(")')


def fail(message: str):
    print(f"Lỗi: {message}", file=sys.stderr)
    sys.exit(1)


def semver_key(version: str) -> tuple:
    """Sort key following SemVer 2.0.0 precedence (build metadata is not allowed here)."""
    match = SEMVER.match(version)
    if not match:
        fail(f"'{version}' không đúng định dạng SemVer X.Y.Z hoặc X.Y.Z-nhan.N")
    major, minor, patch, pre = match.groups()
    if pre is None:
        # A release ranks above every pre-release of the same core version.
        return (int(major), int(minor), int(patch), 1, ())
    idents = tuple((0, int(p), "") if p.isdigit() else (1, 0, p) for p in pre.split("."))
    return (int(major), int(minor), int(patch), 0, idents)


def read_versions() -> tuple[str, str]:
    toml_match = PACKAGE_VERSION.search(CARGO_TOML.read_text(encoding="utf-8"))
    lock_match = LOCK_VERSION.search(CARGO_LOCK.read_text(encoding="utf-8"))
    if not toml_match:
        fail("không tìm thấy 'version' trong mục [package] của Cargo.toml")
    if not lock_match:
        fail("không tìm thấy gói ctdozlite trong Cargo.lock")
    return toml_match.group(2), lock_match.group(2)


def section_heading(version: str) -> str:
    return f"## [{version}] - "


def unreleased_body(changelog: str) -> str:
    start = changelog.find(UNRELEASED)
    if start < 0:
        fail(f"CHANGELOG.md thiếu mục '{UNRELEASED}'")
    rest = changelog[start + len(UNRELEASED):]
    next_section = re.search(r"(?m)^## \[", rest)
    return (rest[: next_section.start()] if next_section else rest).strip()


def check() -> None:
    toml_version, lock_version = read_versions()
    semver_key(toml_version)
    if toml_version != lock_version:
        fail(f"Cargo.toml ({toml_version}) và Cargo.lock ({lock_version}) lệch phiên bản; chạy `cargo build` để cập nhật Cargo.lock")
    changelog = CHANGELOG.read_text(encoding="utf-8")
    unreleased_body(changelog)
    if section_heading(toml_version) not in changelog:
        fail(f"CHANGELOG.md thiếu mục '## [{toml_version}] - YYYY-MM-DD' cho phiên bản hiện tại; dùng `python3 scripts/release.py` để nâng phiên bản")
    print(f"Phiên bản {toml_version}: Cargo.toml, Cargo.lock và CHANGELOG.md khớp nhau.")


def next_version(current: str, target: str) -> str:
    match = SEMVER.match(current)
    if not match:
        fail(f"phiên bản hiện tại '{current}' không đúng SemVer")
    major, minor, patch = (int(part) for part in match.groups()[:3])
    is_pre = match.group(4) is not None
    if target == "major":
        return f"{major + 1}.0.0"
    if target == "minor":
        return f"{major}.{minor + 1}.0"
    if target == "patch":
        # 0.3.0-beta.2 -> 0.3.0 finalises the pre-release instead of skipping a number.
        return f"{major}.{minor}.{patch}" if is_pre else f"{major}.{minor}.{patch + 1}"
    return target.removeprefix("v")


def run(command: list[str]) -> None:
    print("$ " + " ".join(command))
    if subprocess.run(command, cwd=ROOT).returncode != 0:
        fail(f"lệnh thất bại: {' '.join(command)}")


def prepare(target: str, date: str, skip_tests: bool) -> None:
    current, lock_version = read_versions()
    if current != lock_version:
        fail(f"Cargo.toml ({current}) và Cargo.lock ({lock_version}) đang lệch; sửa trước khi phát hành")
    version = next_version(current, target)
    if semver_key(version) <= semver_key(current):
        fail(f"phiên bản mới {version} phải lớn hơn phiên bản hiện tại {current}")

    changelog = CHANGELOG.read_text(encoding="utf-8")
    if section_heading(version) in changelog:
        fail(f"CHANGELOG.md đã có mục cho {version}")
    if not unreleased_body(changelog):
        fail(f"mục '{UNRELEASED}' trong CHANGELOG.md đang trống; ghi các thay đổi vào đó trước khi phát hành")

    toml_text = CARGO_TOML.read_text(encoding="utf-8")
    CARGO_TOML.write_text(PACKAGE_VERSION.sub(lambda m: m.group(1) + version + m.group(3), toml_text, count=1), encoding="utf-8")
    lock_text = CARGO_LOCK.read_text(encoding="utf-8")
    CARGO_LOCK.write_text(LOCK_VERSION.sub(lambda m: m.group(1) + version + m.group(3), lock_text, count=1), encoding="utf-8")
    CHANGELOG.write_text(
        changelog.replace(UNRELEASED, f"{UNRELEASED}\n\n## [{version}] - {date}", 1), encoding="utf-8"
    )
    print(f"Đã nâng phiên bản {current} -> {version} (ngày {date}).")

    check()
    if not skip_tests:
        run([sys.executable, "-B", "scripts/check_invariants.py"])
        run(["cargo", "test", "--locked"])

    kind = "bản thử nghiệm (Pre-release)" if "-" in version else "bản ổn định"
    print(
        f"\nXong. Bước tiếp theo:\n"
        f"  git add Cargo.toml Cargo.lock CHANGELOG.md\n"
        f'  git commit -m "chore(release): prepare ctdozlite v{version}"\n'
        f"  rồi đưa commit lên main. CI sẽ build đủ gói và chờ bạn duyệt trong môi trường `release`\n"
        f"  trước khi tạo tag v{version} và phát hành {kind}."
    )


def main() -> None:
    for stream in (sys.stdout, sys.stderr):
        # Windows consoles default to a legacy code page that cannot print Vietnamese.
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description="Chuẩn bị phát hành ctdozlite hoặc kiểm tra thông tin phiên bản.")
    parser.add_argument("version", nargs="?", help="patch | minor | major | X.Y.Z | X.Y.Z-beta.N")
    parser.add_argument("--check", action="store_true", help="chỉ kiểm tra Cargo.toml, Cargo.lock và CHANGELOG.md khớp nhau")
    parser.add_argument("--date", default=datetime.date.today().isoformat(), help="ngày phát hành (mặc định: hôm nay)")
    parser.add_argument("--skip-tests", action="store_true", help="không chạy check_invariants và cargo test")
    args = parser.parse_args()
    if args.check:
        check()
    elif args.version:
        if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", args.date):
            fail("--date phải có dạng YYYY-MM-DD")
        prepare(args.version, args.date, args.skip_tests)
    else:
        parser.error("cần truyền phiên bản (patch | minor | major | X.Y.Z) hoặc --check")


if __name__ == "__main__":
    main()
