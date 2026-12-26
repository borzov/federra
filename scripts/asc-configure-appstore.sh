#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

APP_ID=${1:?Usage: $0 <APP_STORE_CONNECT_APP_ID> [VERSION]}
VERSION=${2:-0.1.10}
PLATFORM=${PLATFORM:-MAC_OS}
META_DIR="./metadata/macos"
if [[ "$PLATFORM" == "IOS" ]]; then
    META_DIR="./metadata/ios"
fi

echo "==> 1. Validating local metadata ($META_DIR)"
asc metadata validate --dir "$META_DIR" --output table

echo "==> 2. Setting category (SOCIAL_NETWORKING), Free pricing, and content rights"
asc app-setup categories set --app "$APP_ID" --primary SOCIAL_NETWORKING
asc app-setup pricing set --app "$APP_ID" --free --base-territory USA
asc apps content-rights edit --app "$APP_ID" --uses-third-party-content=false

echo "==> 3. Configuring storefront availability (all territories except UKR per docs/releases.md)"
asc app-setup availability edit --app "$APP_ID" --all-territories --available true
asc app-setup availability edit --app "$APP_ID" --territory UKR --available false

echo "==> 4. Pushing localized metadata for $PLATFORM v$VERSION"
asc metadata push --app "$APP_ID" --version "$VERSION" --platform "$PLATFORM" --dir "$META_DIR" --output table

if [[ "$PLATFORM" == "MAC_OS" ]]; then
    echo "==> 5. Uploading 2560x1600 Mac App Store screenshots (en-US & ru)"
    VERSION_ID=$(asc versions list --app "$APP_ID" --platform MAC_OS --latest --output json | python3 -c "import sys,json; print(json.load(sys.stdin)['data'][0]['id'])")
    for LOC in en-US ru; do
        LOC_ID=$(asc localizations list --version "$VERSION_ID" --output json | python3 -c "import sys,json; items=json.load(sys.stdin)['data']; print(next((i['id'] for i in items if i['attributes']['locale']=='$LOC'), ''))")
        if [[ -n "$LOC_ID" ]]; then
            asc screenshots upload --version-localization "$LOC_ID" --path "./docs/screenshots/appstore/$LOC" --device-type APP_DESKTOP --output table || true
        fi
    done
fi

echo "==> 6. Running readiness validation"
asc validate --app "$APP_ID" --version "$VERSION" --platform "$PLATFORM" --output table || true
