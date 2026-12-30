#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
unset FEDERRA_SANDBOX_PREVIEW
profile=debug
identity=-
case "${1:-}" in
  "") ;;
  --release|--sandbox) profile=release ;;
  --appstore)
    profile=release
    identity=${MACOS_APPSTORE_IDENTITY:-"Apple Distribution: Maksim Borzov (4C524G83X7)"} ;;
  --signed-local|--distribution)
    profile=release
    identity=${MACOS_SIGN_IDENTITY:?Set a Developer ID Application identity}
    if [[ $1 == --distribution ]]; then
        : "${MACOS_NOTARY_PROFILE:?Set a notarytool keychain profile}"
        : "${BUILD_NUMBER:?Set a new build number for distribution}"
    fi
    [[ "$identity" != "-" ]] || exit 2 ;;
  *) echo "Usage: $0 [--sandbox|--appstore|--release|--signed-local|--distribution]" >&2; exit 2 ;;
esac
build=${CARGO_TARGET_DIR:-target}
version=$(cargo pkgid --locked)
version=${version##*#}
version=${version##*@}
number=${BUILD_NUMBER:-41}
[[ $number =~ ^[1-9][0-9]*$ ]] || { echo "Invalid BUILD_NUMBER" >&2; exit 2; }
output="target/$profile"
if [[ ${1:-} == --sandbox ]]; then
    build=target/sandbox
    output=$build
    scripts/build-sandbox-macos.sh
elif [[ ${1:-} == --appstore ]]; then
    build=target/sandbox
    output=$build
    scripts/build-sandbox-macos.sh --production
elif [[ "$profile" = release ]]; then
    cargo build --locked --target-dir "$build" --release --features desktop --bin federra
else
    cargo build --locked --target-dir "$build" --features desktop --bin federra
fi

mkdir -p "$output"
work=$(mktemp -d "$output/package.XXXXXXXX")
dest="$output/Federra.app"
mounted=
cleanup() {
    if [[ -n $mounted ]]; then
        hdiutil detach "$mounted" || return 1
    fi
    if [[ -d "$work/previous.app" && ! -e "$dest" ]]; then
        mv "$work/previous.app" "$dest" || return 1
    fi
    rm -rf "$work"
}
trap cleanup EXIT
if [[ -L "$dest" || ( -e "$dest" && ! -f "$dest/Contents/MacOS/federra" ) ]]; then
    echo "Unexpected bundle at $dest" >&2
    exit 1
fi
app="$work/image/Federra.app"
res="$app/Contents/Resources"
mkdir -p "$app/Contents/MacOS" "$res" "$work/icon.iconset"
install -m 755 "$build/$profile/federra" "$app/Contents/MacOS/federra"
if [[ $profile = release ]]; then
    binary="$app/Contents/MacOS/federra"
    uuid=$(xcrun dwarfdump --uuid "$binary" | awk '/^UUID:/ {print $2}')
    [[ -n $uuid ]] || { echo "Missing Mach-O UUID" >&2; exit 1; }
    mkdir -p target/symbols
    archive="target/symbols/federra-$uuid"
    cp -n "$binary" "$archive" || cmp "$binary" "$archive"
    xcrun strip -x "$binary"
fi
minimum=13.0
swift_target="$(uname -m)-apple-macosx$minimum"
auth="$app/Contents/MacOS/FederraAuth"
xcrun swiftc -O -target "$swift_target" packaging/Auth.swift -o "$auth"
if [[ $identity = - ]]; then
    codesign --force --sign - "$auth"
else
    codesign --force --timestamp --options runtime --sign "$identity" "$auth"
fi
video="$app/Contents/MacOS/FederraVideo"
xcrun swiftc -O -target "$swift_target" packaging/Video.swift -o "$video"
if [[ $identity = - ]]; then
    codesign --force --sign - "$video"
else
    codesign --force --timestamp --options runtime --sign "$identity" "$video"
fi
# Embed exactly the SwiftPM configuration linked by Cargo.
calls=packaging/macos-calls
products=$(swift build --package-path "$calls" --configuration "$profile" --disable-automatic-resolution --show-bin-path)
if [[ $profile = release ]]; then
    xcrun nm "$products/libCallMedia.dylib" | awk '
        /_federra_call_command$/ { bridge = 1 }
        /TestSignals|WindowLab|_federra_lab_/ { fixture = 1 }
        END { exit (!bridge || fixture) }
    ' || { echo "Unexpected CallMedia symbols" >&2; exit 1; }
fi
frameworks="$app/Contents/Frameworks"
mkdir "$frameworks"
for item in LiveKitWebRTC.framework RustLiveKitFFI.framework libCallMedia.dylib; do
    ditto "$products/$item" "$frameworks/$item"
    if [[ $identity = - ]]; then
        codesign --force --sign - "$frameworks/$item"
    else
        codesign --force --timestamp --options runtime --sign "$identity" "$frameworks/$item"
    fi
done
ditto "$products/LiveKit_LiveKit.bundle" "$res/LiveKit_LiveKit.bundle"
deps="$calls/.build/checkouts"
for dep in client-sdk-swift livekit-ffi-xcframework webrtc-xcframework; do
    install -m 644 "$deps/$dep/LICENSE" "$res/$dep-LICENSE.txt"
done
install -m 644 "$deps/client-sdk-swift/NOTICE" "$res/LiveKit-NOTICE.txt"
install -m 644 "$deps/client-sdk-swift/Sources/CLiveKitProto/LICENSE-nanopb.txt" "$res/"
install -m 644 "$calls/.build/artifacts/webrtc-xcframework/LiveKitWebRTC/LiveKitWebRTC.xcframework/LICENSE" "$res/WebRTC-LICENSE.txt"
install -m 644 packaging/PrivacyInfo.xcprivacy "$res/PrivacyInfo.xcprivacy"
install -m 644 prototype/LUCIDE-LICENSE "$res/LUCIDE-LICENSE.txt"
icon=ios/Resources/Assets.xcassets/AppIcon.appiconset/AppIcon.png
for size in 16 32 128 256 512; do
    base="$work/icon.iconset/icon_${size}x$size"
    sips -Z "$size" "$icon" --out "$base.png" >/dev/null
    sips -Z "$((size*2))" "$icon" --out "$base@2x.png" >/dev/null
done
# Give macOS a new resource name when the notification icon artwork changes.
icon_file="Federra-$(shasum -a 256 "$icon" | cut -c1-12).icns"
iconutil -c icns "$work/icon.iconset" -o "$res/$icon_file"
python3 scripts/localize.py macos "$res"
plist="$app/Contents/Info.plist"
plutil -create xml1 "$plist"
plutil -insert CFBundleExecutable -string federra "$plist"
plutil -insert CFBundleName -string "Federra" "$plist"
plutil -insert CFBundleIdentifier -string "${MACOS_BUNDLE_ID:-org.example.ElementNative}" "$plist"
plutil -insert CFBundleDevelopmentRegion -string en "$plist"
plutil -insert CFBundleIconFile -string "$icon_file" "$plist"
plutil -insert CFBundleShortVersionString -string "$version" "$plist"
plutil -insert CFBundleVersion -string "$number" "$plist"
plutil -insert CFBundlePackageType -string APPL "$plist"
plutil -insert LSApplicationCategoryType -string public.app-category.social-networking "$plist"
plutil -insert LSMinimumSystemVersion -string "$minimum" "$plist"
plutil -insert NSHumanReadableCopyright -string "Copyright © 2026 Federra" "$plist"
plutil -insert NSMicrophoneUsageDescription -string "Record voice messages and use the microphone in calls." "$plist"
plutil -insert NSCameraUsageDescription -string "Use the camera in video calls." "$plist"
if [[ ${1:-} == --sandbox ]]; then
    plutil -replace CFBundleIdentifier -string org.federra.sandbox-preview "$plist"
    plutil -replace CFBundleName -string "Federra Sandbox" "$plist"
    install -m 644 "$build/GPUI-LICENSE.txt" "$res/"
elif [[ ${1:-} == --appstore ]]; then
    plutil -replace CFBundleIdentifier -string "${MACOS_BUNDLE_ID:-com.borzov.Federra}" "$plist"
    install -m 644 "$build/GPUI-LICENSE.txt" "$res/"
    if [[ -n ${MACOS_PROVISIONING_PROFILE:-} ]]; then
        install -m 644 "$MACOS_PROVISIONING_PROFILE" "$app/Contents/embedded.provisionprofile"
    fi
else
    plutil -insert CFBundleURLTypes -json '[{"CFBundleURLName":"Matrix","CFBundleURLSchemes":["matrix"]}]' "$plist"
fi
plutil -lint "$plist"
# The plist alone cannot lower the deployment target of nested executables.
for executable in "$app"/Contents/MacOS/* "$frameworks/libCallMedia.dylib" \
        "$frameworks/LiveKitWebRTC.framework/LiveKitWebRTC" "$frameworks/RustLiveKitFFI.framework/RustLiveKitFFI"; do
    xcrun vtool -show-build "$executable" | awk -v max="$minimum" '
        $1 == "minos" { found = 1; if ($2 + 0 > max + 0) exit 1 }
        END { if (!found) exit 1 }
    ' || { echo "Check macOS deployment target: $executable" >&2; exit 1; }
done
if [[ ${1:-} == --sandbox ]]; then
    scripts/check-appkit.sh "$binary" "$auth" "$video"
    scripts/sign-sandbox-macos.sh "$app"
elif [[ ${1:-} == --appstore ]]; then
    scripts/check-appkit.sh "$binary" "$auth" "$video"
    codesign --force --timestamp --options runtime --entitlements packaging/sandbox-helper.entitlements --sign "$identity" "$auth"
    codesign --force --timestamp --options runtime --entitlements packaging/sandbox-helper.entitlements --sign "$identity" "$video"
    codesign --force --timestamp --options runtime --entitlements packaging/sandbox.entitlements --sign "$identity" "$app"
    codesign --verify --deep --strict "$app"
elif [[ $identity = - ]]; then
    codesign --force --sign - "$app"
else
    codesign --force --timestamp --options runtime --entitlements packaging/macOS.entitlements --sign "$identity" "$app"
fi
codesign --verify --deep --strict "$app"
if [[ ${1:-} == --appstore ]]; then
    mkdir -p target/dist
    pkg="target/dist/Federra-$version-$number-macappstore.pkg"
    if [[ -n ${MACOS_INSTALLER_IDENTITY:-} ]]; then
        productbuild --component "$app" /Applications --sign "$MACOS_INSTALLER_IDENTITY" "$pkg"
    else
        productbuild --component "$app" /Applications "$pkg"
    fi
    shasum -a 256 "$pkg"
fi
if [[ $profile = release && ${1:-} != --sandbox && ${1:-} != --appstore ]]; then
    mkdir -p target/dist
    ln -s /Applications "$work/image/Applications"
    image="Federra-$version-$number-$(uname -m)"
    if [[ $1 != --distribution ]]; then image="$image-local"; fi
    dmg="$work/$image.dmg"
    # Leave space for filesystem metadata when hdiutil underestimates the volume.
    size_kb=$(du -sk "$work/image" | cut -f1)
    hdiutil create -size "$((size_kb + 32768))k" -volname "Federra" -srcfolder "$work/image" -format ULFO "$dmg"
    if [[ $1 == --distribution ]]; then
        codesign --verify --deep --strict "$app"
        codesign --timestamp --sign "$identity" "$dmg"
        xcrun notarytool submit "$dmg" --keychain-profile "$MACOS_NOTARY_PROFILE" --wait
        xcrun stapler staple "$dmg"
        xcrun stapler validate "$dmg"
        mkdir "$work/mounted"
        hdiutil attach -mountpoint "$PWD/$work/mounted" -readonly -nobrowse "$dmg"
        mounted="$PWD/$work/mounted"
        spctl --assess --type execute --verbose "$mounted/Federra.app"
        hdiutil detach "$mounted"
        mounted=
    fi
    # The image can still be busy immediately after creation.
    if ! hdiutil verify "$dmg"; then
        sleep 2
        hdiutil verify "$dmg"
    fi
    mv "$dmg" target/dist/
    shasum -a 256 "target/dist/$image.dmg"
fi
# Replace the generated bundle only after verifying the new copy.
if [[ -e "$dest" ]]; then mv "$dest" "$work/previous.app"; fi
mv "$app" "$dest"
echo "$dest"
