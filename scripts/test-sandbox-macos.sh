#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ ${1:-} == --run ]]; then
    app=target/sandbox/Federra.app
    codesign --verify --deep --strict "$app"
    scripts/check-appkit.sh "$app"/Contents/MacOS/*
    python3 - "$app/Contents" <<'PYTHON'
import pathlib, plistlib, subprocess, sys
contents = pathlib.Path(sys.argv[1])
info = plistlib.loads((contents / "Info.plist").read_bytes())
if info["CFBundleIdentifier"] != "org.federra.sandbox-preview" or "CFBundleURLTypes" in info:
    sys.exit("Unexpected sandbox identity or URL registration")
binary = contents / "MacOS/federra"
data = binary.read_bytes()
for service in (b"org.federra.sandbox-preview.matrix", b"org.federra.sandbox-preview.screen-lock"):
    if service not in data:
        sys.exit("Missing isolated Keychain service")
for service in (b"org.federra.matrix", b"org.element-native.matrix", b"org.federra.screen-lock"):
    if service in data:
        sys.exit("Found a production Keychain service")
rights = subprocess.check_output(["codesign", "-d", "--xml", "--entitlements", "-", binary])
if plistlib.loads(rights) != plistlib.loads(pathlib.Path("packaging/sandbox.entitlements").read_bytes()):
    sys.exit("Unexpected sandbox entitlements")
result = subprocess.run([binary, "--sandbox-smoke"], stdout=subprocess.PIPE, timeout=30, check=True)
if b"Sandbox window ready" not in result.stdout:
    sys.exit("No sandbox window")
print("Sandbox storage, Keychain, loopback and window OK")
PYTHON
    exit 0
fi
[[ $# == 0 ]] || exit 2

# Never launch the copy. A sandbox does not isolate the login keychain.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app="$work/Federra.app"
ditto target/release/Federra.app "$app"
scripts/sign-sandbox-macos.sh "$app"
