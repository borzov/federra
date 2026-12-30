#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

APP_ID=${1:?Usage: $0 <APP_STORE_CONNECT_APP_ID> [VERSION]}
package=$(cargo pkgid --locked)
package=${package##*#}
VERSION=${package##*@}
[[ ${2:-$VERSION} == "$VERSION" ]] || { echo "Expected Cargo version $VERSION" >&2; exit 2; }
PLATFORM=${PLATFORM:-MAC_OS}
case "$PLATFORM" in
    MAC_OS) META_DIR="./metadata/macos" ;;
    IOS) META_DIR="./metadata/ios" ;;
    *) echo "Expected MAC_OS or IOS" >&2; exit 2 ;;
esac

for LOC in en-US ru; do
    test -s "$META_DIR/version/$VERSION/$LOC.json"
    if [[ "$PLATFORM" == MAC_OS ]]; then
        asc screenshots validate --path "./docs/screenshots/appstore/$LOC" --device-type APP_DESKTOP --output table
    fi
done
asc metadata validate --dir "$META_DIR" --output table
asc localizations list --app "$APP_ID" --version "$VERSION" --platform "$PLATFORM" --paginate --output json |
    python3 -c '
import json, sys
locales = {item["attributes"]["locale"] for item in json.load(sys.stdin)["data"]}
if not {"en-US", "ru"} <= locales:
    sys.exit("Missing en-US or ru version localization")
'

# ASC sometimes encodes the territory in the resource ID instead of a relationship.
storefronts() {
    asc pricing availability territory-availabilities --app "$APP_ID" --paginate --output json |
        python3 -c '
import base64, json, re, sys
states = {}
for item in json.load(sys.stdin)["data"]:
    code = item.get("relationships", {}).get("territory", {}).get("data", {}).get("id")
    if not code:
        code = json.loads(base64.urlsafe_b64decode(item["id"] + "==="))["t"]
    available = item["attributes"]["available"]
    if not re.fullmatch("[A-Z]{3}", code) or code in states or not isinstance(available, bool):
        sys.exit("Invalid storefront data")
    states[code] = available
if "UKR" not in states or len(states) < 2:
    sys.exit("Incomplete storefront list")
if sys.argv[1] == "verify" and any(on != (code != "UKR") for code, on in states.items()):
    sys.exit("Unexpected storefront availability")
print(",".join(sorted(set(states) - {"UKR"})))
' "$1"
}

allowed=$(storefronts list)
asc app-setup availability edit --app "$APP_ID" --territory UKR --available false
asc app-setup availability edit --app "$APP_ID" --territory "$allowed" --available true
saved=$(storefronts verify)
[[ "$saved" == "$allowed" ]] || { echo "Storefront list changed" >&2; exit 1; }

asc app-setup categories set --app "$APP_ID" --primary SOCIAL_NETWORKING
asc app-setup pricing set --app "$APP_ID" --free --base-territory USA
asc apps content-rights edit --app "$APP_ID" --uses-third-party-content=false
asc metadata push --app "$APP_ID" --version "$VERSION" --platform "$PLATFORM" --dir "$META_DIR" --output table
if [[ "$PLATFORM" == MAC_OS ]]; then
    for LOC in en-US ru; do
        asc screenshots upload --app "$APP_ID" --version "$VERSION" --platform MAC_OS --locale "$LOC" \
            --path "./docs/screenshots/appstore/$LOC" --device-type APP_DESKTOP --output table
    done
fi
asc validate --app "$APP_ID" --version "$VERSION" --platform "$PLATFORM" --output table
