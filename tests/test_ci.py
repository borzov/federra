import unittest
from unittest.mock import patch

from ios.simulator import select_device
from scripts.ci_scope import pr_scope, scope


class ScopeTest(unittest.TestCase):
    def test_only_documentation_is_skipped(self):
        self.assertEqual(scope(["README.md", "docs/releases.md"]), "docs")
        self.assertEqual(scope([]), "all")
        self.assertEqual(scope(["docs/guide.md", "src/removed.rs"]), "all")
        self.assertEqual(scope(["packaging/README.md"]), "all")
        self.assertEqual(scope(["scripts/package-windows.ps1"]), "desktop")

    def test_pr_events(self):
        pr = {"head": {"ref": "fix/chat", "sha": "tip"}, "base": {"sha": "base"}, "draft": True}
        self.assertEqual(pr_scope(pr), "draft")
        pr["head"]["ref"] = "release/0.2.2"
        self.assertEqual(pr_scope(pr), "all")

    @patch("scripts.ci_scope.subprocess.check_output")
    def test_only_classify_the_expected_merge(self, git):
        pr = {"head": {"ref": "docs/help", "sha": "tip"}, "base": {"sha": "base"}, "draft": False}
        git.side_effect = ["other tip", "base tip", b"docs/help.md\0", "base tip", b"src/a.rs\0docs/a.md\0"]
        self.assertEqual(pr_scope(pr), "all")
        self.assertEqual(pr_scope(pr), "docs")
        self.assertEqual(pr_scope(pr), "all")

    def test_ios_inputs(self):
        for path in ("packaging/macos-calls/Package.resolved", "tools/bindgen/src/main.rs",
                     "ios/project.yml", "locales/en.json", "Cargo.lock", "Cargo.toml",
                     "scripts/localize.py", "build.rs", ".github/workflows/ios.yml"):
            with self.subTest(path=path):
                self.assertEqual(scope([path]), "all")


class SimulatorTest(unittest.TestCase):
    def test_newest_available_exact_match(self):
        phone = dict(name="iPhone 17", isAvailable=True, udid="old")
        devices = {
            "com.apple.CoreSimulator.SimRuntime.iOS-26-9": [phone],
            "com.apple.CoreSimulator.SimRuntime.iOS-26-10": [dict(phone, udid="new")],
            "com.apple.CoreSimulator.SimRuntime.iOS-27-0": [
                dict(phone, isAvailable=False), dict(phone, name="iPhone 17 Pro")],
        }
        self.assertEqual(select_device(devices), "new")
        self.assertIsNone(select_device({"com.apple.CoreSimulator.SimRuntime.iOS-27-0":
                                         devices["com.apple.CoreSimulator.SimRuntime.iOS-27-0"]}))
