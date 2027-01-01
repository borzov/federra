#!/bin/bash
# Exercise the release script without signing, submitting or mounting a real image.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/scripts" "$tmp/target/release" "$tmp/prototype" "$tmp/bin"
cp "$(dirname "$0")/package-macos.sh" "$tmp/scripts/"
cp "$(dirname "$0")/localize.py" "$tmp/scripts/"
icon=ios/Resources/Assets.xcassets/AppIcon.appiconset/AppIcon.png
mkdir -p "$tmp/$(dirname "$icon")" "$tmp/packaging"
cp "$(dirname "$0")/../$icon" "$tmp/$icon"
cp "$(dirname "$0")/../packaging/PrivacyInfo.xcprivacy" "$tmp/packaging/"
cp "$(dirname "$0")/../ios/localization.json" "$tmp/ios/"
cp -R "$(dirname "$0")/../locales" "$tmp/"
cd "$tmp"
echo original >target/release/federra
mkdir -p media/{LiveKitWebRTC.framework,RustLiveKitFFI.framework,LiveKit_LiveKit.bundle}
touch media/{libCallMedia.dylib,LiveKitWebRTC.framework/LiveKitWebRTC,RustLiveKitFFI.framework/RustLiveKitFFI}
printf '#!/bin/bash\necho media\n' >bin/swift
chmod +x bin/swift
sdk=packaging/macos-calls/.build
mkdir -p "$sdk/checkouts/client-sdk-swift/Sources/CLiveKitProto" "$sdk/artifacts/webrtc-xcframework/LiveKitWebRTC/LiveKitWebRTC.xcframework"
mkdir -p "$sdk/checkouts/"{livekit-ffi-xcframework,webrtc-xcframework}
touch "$sdk/checkouts/"{client-sdk-swift,livekit-ffi-xcframework,webrtc-xcframework}/LICENSE
touch "$sdk/checkouts/client-sdk-swift/"{NOTICE,Sources/CLiveKitProto/LICENSE-nanopb.txt}
touch "$sdk/artifacts/webrtc-xcframework/LiveKitWebRTC/LiveKitWebRTC.xcframework/LICENSE"
touch prototype/LUCIDE-LICENSE
for cmd in codesign grep; do ln -s /usr/bin/true "bin/$cmd"; done
cat >bin/xcrun <<'EOF'
#!/bin/bash
case $1 in
    swiftc) touch "${!#}" ;;
    nm) echo 'T _federra_call_command'; echo "${EXTRA_SYMBOL:-}" ;;
    vtool)
        if [[ $3 == */FederraVideo ]]; then
            echo "minos ${VIDEO_MINOS:-13.0}"
        else
            echo "minos 13.0"
        fi ;;
    dwarfdump) echo 'UUID: 1234 (arm64) federra' ;;
    strip) [[ $2 == -x ]] && echo stripped >"$3" ;;
esac
EOF
printf '#!/bin/sh\necho fixture#0.1.9\n' >bin/cargo
cat >bin/hdiutil <<'EOF'
#!/bin/bash
case $1 in
    create) [[ $* == *"-format ULFO "* ]] && touch "${!#}" ;;
    verify) if [[ ! -e verify-retry ]]; then touch verify-retry; exit 1; fi ;;
    attach) mkdir -p "$3/Federra.app"; touch attached ;;
    detach) touch detached ;;
esac
EOF
cat >bin/spctl <<'EOF'
#!/bin/bash
echo "${!#}" >> assessed
exit "$ASSESS_STATUS"
EOF
chmod +x bin/{cargo,hdiutil,spctl,xcrun}
export PATH="$tmp/bin:$PATH" MACOS_SIGN_IDENTITY=test MACOS_NOTARY_PROFILE=test
unset CARGO_TARGET_DIR BUILD_NUMBER MACOS_BUNDLE_ID
if ASSESS_STATUS=0 bash scripts/package-macos.sh --distribution; then
    echo 'Distribution reused the default build number' >&2
    exit 1
fi
export BUILD_NUMBER=29
for symbol in TestSignals WindowLab _federra_lab_window; do
    if EXTRA_SYMBOL="$symbol" bash scripts/package-macos.sh --signed-local >signals.log 2>&1; then
        echo "Accepted $symbol in a release library" >&2
        exit 1
    fi
    [[ $(cat signals.log) == *"Unexpected CallMedia symbols"* ]]
done
if VIDEO_MINOS=14.0 ASSESS_STATUS=0 bash scripts/package-macos.sh --distribution >minimum.log 2>&1; then
    echo 'Accepted a video helper requiring macOS 14' >&2
    exit 1
fi
[[ $(cat minimum.log) == *"Check macOS deployment target:"*"/FederraVideo"* ]]
if ASSESS_STATUS=3 bash scripts/package-macos.sh --distribution; then
    echo 'Gatekeeper rejection did not stop distribution' >&2
    exit 1
fi
[[ -f attached && -f detached && ! -d target/release/Federra.app ]]
[[ $(cat assessed) == */mounted/Federra.app ]]
if compgen -G 'target/dist/*.dmg' >/dev/null; then exit 1; fi
ASSESS_STATUS=0 bash scripts/package-macos.sh --distribution
compgen -G 'target/dist/*.dmg' >/dev/null
[[ $(cat target/release/federra) == original ]]
[[ $(cat target/symbols/federra-1234) == original ]]
[[ $(cat target/release/Federra.app/Contents/MacOS/federra) == stripped ]]
cmp packaging/PrivacyInfo.xcprivacy target/release/Federra.app/Contents/Resources/PrivacyInfo.xcprivacy
for component in LiveKitWebRTC.framework RustLiveKitFFI.framework libCallMedia.dylib; do
    test -e "target/release/Federra.app/Contents/Frameworks/$component"
done
test -d target/release/Federra.app/Contents/Resources/LiveKit_LiveKit.bundle
for catalog in locales/*.json; do
    lang=$(basename "$catalog" .json)
    file="target/release/Federra.app/Contents/Resources/$lang.lproj/InfoPlist.strings"
    /usr/bin/grep -q NSCameraUsageDescription "$file"
    /usr/bin/grep -q NSMicrophoneUsageDescription "$file"
done
mkdir target/debug
cp target/release/federra target/debug/
bash scripts/package-macos.sh
cmp target/debug/federra target/debug/Federra.app/Contents/MacOS/federra
ASSESS_STATUS=3 bash scripts/package-macos.sh --signed-local
[[ $(wc -l <assessed) -eq 2 ]]
bundle=target/release/Federra.app/Contents
test "$(plutil -extract CFBundleIdentifier raw "$bundle/Info.plist")" = com.borzov.Federra
file=$(plutil -extract CFBundleIconFile raw "$bundle/Info.plist")
test "$file" = "Federra-$(shasum -a 256 "$icon" | cut -c1-12).icns" || {
    echo "Unexpected CFBundleIconFile: $file" >&2
    exit 1
}
iconutil -c iconset "$bundle/Resources/$file" -o packaged.iconset
# Round-trip the reference through ICNS too. The small 1x images change during encoding.
mkdir reference.iconset
for size in 16 32; do
    base="reference.iconset/icon_${size}x$size"
    sips -Z "$size" "$icon" --out "$base.png" >/dev/null
    sips -Z "$((size*2))" "$icon" --out "$base@2x.png" >/dev/null
done
iconutil -c icns reference.iconset -o reference.icns
iconutil -c iconset reference.icns -o expected.iconset
for image in reference.iconset/*.png; do
    cmp "expected.iconset/${image##*/}" "packaged.iconset/${image##*/}"
done
mkdir -p target/sandbox/release
cp target/release/federra target/sandbox/release/
touch target/sandbox/GPUI-LICENSE.txt
for cmd in build-sandbox-macos sign-sandbox-macos check-appkit; do
    ln -s /usr/bin/true "scripts/$cmd.sh"
done
echo keep >target/release/Federra.app/marker
BUILD_NUMBER=123 bash scripts/package-macos.sh --sandbox
test "$(plutil -extract CFBundleIdentifier raw target/sandbox/Federra.app/Contents/Info.plist)" = org.federra.sandbox-preview
[[ -f target/sandbox/Federra.app/Contents/Resources/GPUI-LICENSE.txt ]]
[[ -f target/release/Federra.app/marker ]]
if compgen -G 'target/dist/*-123-*.dmg' >/dev/null; then exit 1; fi
echo different >target/release/federra
if bash scripts/package-macos.sh --release; then
    echo 'Reused a UUID with different symbols' >&2
    exit 1
fi
[[ $(cat target/symbols/federra-1234) == original ]]
