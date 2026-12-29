import os
import subprocess
import tempfile
import unittest
from pathlib import Path


class AppStoreTests(unittest.TestCase):
    package = subprocess.check_output(["cargo", "pkgid", "--locked"], text=True).strip()
    version = package.split("#")[-1].split("@")[-1]

    def configure(self, scenario="ok", platform="MAC_OS"):
        with tempfile.TemporaryDirectory() as tmp:
            asc = Path(tmp) / "asc"
            asc.write_text("""#!/bin/bash
echo "$*" >> "$CALLS"
case "$1 $2" in
    "versions list") echo '{"data":[{"id":"newer"},{"id":"requested"}]}' ;;
    "localizations list")
        if [[ $CASE == missing ]]; then echo '{"data":[]}'
        else echo '{"data":[{"attributes":{"locale":"en-US"}},{"attributes":{"locale":"ru"}}]}'; fi ;;
    "pricing availability")
        enabled=false
        if [[ $CASE == mismatch ]]; then enabled=true; fi
        echo '{"data":[{"id":"eyJ0IjoiVVNBIn0","attributes":{"available":true}},{"relationships":{"territory":{"data":{"id":"UKR"}}},"attributes":{"available":'"$enabled"'}}]}' ;;
    "screenshots upload") if [[ $CASE == upload ]]; then exit 1; fi ;;
    "validate --app") if [[ $CASE == validation ]]; then exit 1; fi ;;
esac
""")
            asc.chmod(0o755)
            calls = Path(tmp) / "calls"
            result = subprocess.run(
                ["bash", "scripts/asc-configure-appstore.sh", "123", self.version],
                env=dict(os.environ, PATH=tmp + os.pathsep + os.environ["PATH"],
                         PLATFORM=platform, CALLS=str(calls), CASE=scenario),
                capture_output=True, text=True,
            )
            self.assertEqual(result.returncode == 0, scenario == "ok", result.stderr)
            return calls.read_text().splitlines()

    def test_exact_version_and_verified_storefronts(self):
        calls = self.configure()
        uploads = [c for c in calls if c.startswith("screenshots upload")]
        self.assertEqual(len(uploads), 2)
        for upload, locale in zip(uploads, ("en-US", "ru")):
            self.assertIn(f"--version {self.version} --platform MAC_OS --locale {locale}", upload)
        self.assertFalse(any("--latest" in c or "--all-territories" in c for c in calls))
        edits = [c for c in calls if c.startswith("app-setup availability edit")]
        self.assertEqual(len(edits), 2)
        self.assertIn("--territory UKR --available false", edits[0])
        self.assertIn("--territory USA --available true", edits[1])
        self.assertEqual(sum(c.startswith("pricing availability") for c in calls), 2)
        self.assertFalse(any(c.startswith("screenshots") for c in self.configure(platform="IOS")))

    def test_failures_stop_configuration(self):
        for scenario in ("missing", "upload", "validation", "mismatch"):
            with self.subTest(scenario=scenario):
                calls = self.configure(scenario)
                if scenario == "missing":
                    self.assertFalse(any(c.startswith("app-setup") for c in calls))
                if scenario == "mismatch":
                    self.assertFalse(any(c.startswith("metadata push") for c in calls))
