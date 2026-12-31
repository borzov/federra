import hashlib
import plistlib
import tempfile
import unittest
from pathlib import Path
from unittest.mock import call, patch

from scripts import audit_macos_icon as icons


class MacIconTest(unittest.TestCase):
    def test_repair_only_inactive_legacy_registrations_under_backup(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            backup = root / "backup"

            def bundle(path, icon=b"old", bundle_id=icons.BUNDLE_ID):
                contents = path / "Contents"
                (contents / "Resources").mkdir(parents=True)
                (contents / "Info.plist").write_bytes(plistlib.dumps({
                    "CFBundleIdentifier": bundle_id, "CFBundleIconFile": "icon.icns"}))
                (contents / "Resources/icon.icns").write_bytes(icon)
                return path

            installed = bundle(root / "Federra.app", b"new")
            old = bundle(backup / "archive/Federra.app")
            active = bundle(backup / "active.app")
            outside = bundle(root / "outside/Federra.app")
            (backup / "alias").symlink_to(old.parent)
            (backup / "escape").symlink_to(outside.parent)
            alias = backup / "alias/Federra.app"
            paths = {installed, active, alias, outside, backup / "escape/Federra.app",
                     bundle(backup / "new.app", b"new"), bundle(backup / "other.app", bundle_id="other")}
            before = (paths, {active})
            after = (paths - {alias}, {active})
            with patch.object(icons, "INSTALLED", installed), \
                    patch.object(icons, "LEGACY", hashlib.sha256(b"old").hexdigest()), \
                    patch.object(icons, "registrations", side_effect=[before, before, after, before, before]), \
                    patch("builtins.print"), patch.object(icons.subprocess, "run") as run:
                icons.audit(None)
                run.assert_not_called()
                icons.audit(backup)
                self.assertEqual(run.call_args_list[0].args[0][1], "--verify")
                self.assertEqual(run.call_args_list[1:], [
                    call([icons.REGISTER, "-u", alias], check=True),
                    call([icons.REGISTER, "-f", installed], check=True)])
                self.assertTrue(old.exists())
                with self.assertRaises(SystemExit):
                    icons.audit(backup)  # Launch Services still reports the old copy.
