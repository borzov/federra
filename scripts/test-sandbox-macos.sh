#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

# Never launch the copy. A sandbox does not isolate the login keychain.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app="$work/Federra.app"
ditto target/release/Federra.app "$app"
if [[ -n $(find "$app" -type l -print -quit) ]]; then
    echo "Unexpected symlink in test bundle" >&2
    exit 1
fi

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
