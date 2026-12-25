import os
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from scripts.windows_cache import dependencies_unchanged


class WindowsCacheTest(unittest.TestCase):
    def test_only_skip_if_restored_dependencies_stayed_fresh(self):
        for layout, app, dep in [
            ("build", "federra/123", "serde/456"),
            (".fingerprint", "federra-1234567890abcdef", "serde-abcdef1234567890"),
        ]:
            with self.subTest(layout=layout), TemporaryDirectory() as tmp:
                profile = Path(tmp)
                suffix = "fingerprint/invoked.timestamp" if layout == "build" else "invoked.timestamp"
                project = profile / layout / app / suffix
                project.parent.mkdir(parents=True)
                project.touch()
                start = project.stat().st_mtime_ns
                self.assertFalse(dependencies_unchanged(profile, start))

                stamp = profile / layout / dep / suffix
                stamp.parent.mkdir(parents=True)
                stamp.touch()
                os.utime(stamp, (1, 1))
                self.assertTrue(dependencies_unchanged(profile, start))
                os.utime(stamp, ns=(start, start))
                self.assertFalse(dependencies_unchanged(profile, start))
