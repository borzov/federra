#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

app=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Allow only the standard, relative links of the two versioned frameworks.
python3 - "$app" <<'PYTHON'
import sys
from pathlib import Path
app = Path(sys.argv[1])
allowed = {}
for name in ("LiveKitWebRTC", "RustLiveKitFFI"):
    root = app / "Contents/Frameworks" / (name + ".framework")
    allowed[root / "Versions/Current"] = Path("A")
    for part in ("Headers", "Modules", "Resources", name):
        allowed[root / part] = Path("Versions/Current") / part
for path in app.rglob("*"):
    if path.is_symlink() and allowed.get(path) != path.readlink():
        sys.exit("Unexpected symlink in test bundle")
PYTHON

sign_and_check() {
    local target=$1 rights=$2
    codesign --force --options runtime --sign - --entitlements "$rights" "$target"
    codesign -d --xml --entitlements - "$target" > "$work/actual.plist"
    python3 - "$rights" "$work/actual.plist" <<'PY'
import plistlib, sys
with open(sys.argv[1], 'rb') as expected, open(sys.argv[2], 'rb') as actual:
    if plistlib.load(expected) != plistlib.load(actual):
        sys.exit("Unexpected signed entitlements")
PY
}

for helper in FederraAuth FederraVideo; do
    sign_and_check "$app/Contents/MacOS/$helper" packaging/sandbox-helper.entitlements
done
sign_and_check "$app" packaging/sandbox.entitlements
codesign --verify --deep --strict "$app"
