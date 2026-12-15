#!/usr/bin/env python3
"""Regression tests for scripts/release.py, run against a temporary copy of the metadata."""
import importlib.util
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("release", ROOT / "scripts/release.py")
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)

CARGO_TOML = '[package]\nname = "ctdozlite"\nversion = "0.2.0"\n\n[dependencies]\nserde = { version = "1" }\n'
CARGO_LOCK = 'version = 4\n\n[[package]]\nname = "ctdozlite"\nversion = "0.2.0"\n\n[[package]]\nname = "serde"\nversion = "1.0.0"\n'
CHANGELOG = "# Changelog\n\n## [Unreleased]\n\n{unreleased}## [0.2.0] - 2026-12-15\n\n- Bản đầu tiên.\n"


class ReleaseScriptTests(unittest.TestCase):
    def make_repo(self, unreleased="### Sửa lỗi\n\n- Sửa một lỗi.\n\n"):
        temporary = tempfile.mkdtemp(prefix="release-script-test-")
        self.addCleanup(shutil.rmtree, temporary)
        repo = Path(temporary)
        (repo / "scripts").mkdir()
        shutil.copy2(ROOT / "scripts/release.py", repo / "scripts/release.py")
        (repo / "Cargo.toml").write_text(CARGO_TOML, encoding="utf-8")
        (repo / "Cargo.lock").write_text(CARGO_LOCK, encoding="utf-8")
        (repo / "CHANGELOG.md").write_text(CHANGELOG.format(unreleased=unreleased), encoding="utf-8")
        return repo

    def run_script(self, repo, *args):
        return subprocess.run(
            [sys.executable, str(repo / "scripts/release.py"), *args],
            capture_output=True, text=True, encoding="utf-8",
        )

    def test_semver_precedence(self):
        ordered = ["0.2.0-alpha", "0.2.0-alpha.1", "0.2.0-beta", "0.2.0-beta.2", "0.2.0-beta.11",
                   "0.2.0-rc.1", "0.2.0", "0.2.1", "0.10.0", "1.0.0"]
        self.assertEqual(sorted(reversed(ordered), key=release.semver_key), ordered)

    def test_next_version_keywords(self):
        self.assertEqual(release.next_version("0.2.0", "patch"), "0.2.1")
        self.assertEqual(release.next_version("0.2.3", "minor"), "0.3.0")
        self.assertEqual(release.next_version("0.2.3", "major"), "1.0.0")
        self.assertEqual(release.next_version("0.3.0-beta.2", "patch"), "0.3.0")
        self.assertEqual(release.next_version("0.2.0", "v0.4.0"), "0.4.0")

    def test_prepare_bumps_every_file_and_dates_unreleased(self):
        repo = self.make_repo()
        result = self.run_script(repo, "0.3.0-beta.1", "--skip-tests", "--date", "2026-12-20")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('version = "0.3.0-beta.1"', (repo / "Cargo.toml").read_text(encoding="utf-8"))
        self.assertIn('serde = { version = "1" }', (repo / "Cargo.toml").read_text(encoding="utf-8"))
        lock = (repo / "Cargo.lock").read_text(encoding="utf-8")
        self.assertIn('name = "ctdozlite"\nversion = "0.3.0-beta.1"', lock)
        self.assertIn('name = "serde"\nversion = "1.0.0"', lock)
        changelog = (repo / "CHANGELOG.md").read_text(encoding="utf-8")
        self.assertIn("## [Unreleased]\n\n## [0.3.0-beta.1] - 2026-12-20\n\n### Sửa lỗi", changelog)
        self.assertEqual(self.run_script(repo, "--check").returncode, 0)

    def test_prepare_refuses_empty_unreleased(self):
        result = self.run_script(self.make_repo(unreleased=""), "patch", "--skip-tests")
        self.assertEqual(result.returncode, 1)
        self.assertIn("đang trống", result.stderr)

    def test_prepare_refuses_version_that_is_not_newer(self):
        for target in ("0.2.0", "0.1.9", "0.2.0-beta.1"):
            with self.subTest(target=target):
                result = self.run_script(self.make_repo(), target, "--skip-tests")
                self.assertEqual(result.returncode, 1)
                self.assertIn("phải lớn hơn", result.stderr)

    def test_prepare_refuses_invalid_semver(self):
        result = self.run_script(self.make_repo(), "0.3", "--skip-tests")
        self.assertEqual(result.returncode, 1)
        self.assertIn("SemVer", result.stderr)

    def test_check_detects_lock_drift_and_missing_section(self):
        repo = self.make_repo()
        (repo / "Cargo.lock").write_text(CARGO_LOCK.replace('"0.2.0"', '"0.1.9"'), encoding="utf-8")
        self.assertIn("lệch phiên bản", self.run_script(repo, "--check").stderr)
        repo = self.make_repo()
        (repo / "Cargo.toml").write_text(CARGO_TOML.replace("0.2.0", "0.2.1"), encoding="utf-8")
        (repo / "Cargo.lock").write_text(CARGO_LOCK.replace('"0.2.0"', '"0.2.1"'), encoding="utf-8")
        self.assertIn("thiếu mục", self.run_script(repo, "--check").stderr)


if __name__ == "__main__":
    unittest.main()
