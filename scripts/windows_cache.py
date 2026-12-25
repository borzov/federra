"""Skip repacking a partial Rust cache hit when only Federra was rebuilt."""
import os
import re
import sys
from pathlib import Path


def dependencies_unchanged(profile, start):
    # Cargo stores compiler invocation times in either build directory layout.
    stamps = [p for p in profile.glob("build/*/*/fingerprint/invoked.timestamp")
              if p.parents[2].name != "federra"]
    stamps.extend(p for p in profile.glob(".fingerprint/*/invoked.timestamp")
                  if not re.fullmatch(r"federra-[0-9a-f]{16}", p.parent.name))
    return bool(stamps) and all(p.stat().st_mtime_ns < start for p in stamps)


if __name__ == "__main__":
    marker = Path(os.environ["RUNNER_TEMP"]) / "cargo-start"
    if dependencies_unchanged(Path(sys.argv[1]), marker.stat().st_mtime_ns):
        print("No Windows dependencies rebuilt, skipping Rust cache save.")
        with open(os.environ["GITHUB_ENV"], "a", encoding="utf-8") as env:
            print("SKIP_RUST_CACHE_SAVE=true", file=env)
