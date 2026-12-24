#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
profile=debug
identity=-
case "${1:-}" in
  "") ;;
  --release) profile=release ;;
  --signed-local|--distribution)
    profile=release
    identity=${MACOS_SIGN_IDENTITY:?Set a Developer ID Application identity}
    if [[ $1 == --distribution ]]; then
        : "${MACOS_NOTARY_PROFILE:?Set a notarytool keychain profile}"
        : "${BUILD_NUMBER:?Set a new build number for distribution}"
    fi
    [[ "$identity" != "-" ]] || exit 2 ;;
  *) echo "Usage: $0 [--release|--signed-local|--distribution]" >&2; exit 2 ;;
esac
build=${CARGO_TARGET_DIR:-target}
version=$(cargo pkgid --locked)
version=${version##*#}
version=${version##*@}
number=${BUILD_NUMBER:-27}
[[ $number =~ ^[1-9][0-9]*$ ]] || { echo "Invalid BUILD_NUMBER" >&2; exit 2; }
if [[ "$profile" = release ]]; then
    cargo build --locked --target-dir "$build" --release --features desktop --bin federra
else
    cargo build --locked --target-dir "$build" --features desktop --bin federra
fi

mkdir -p "target/$profile"
work=$(mktemp -d "target/$profile/package.XXXXXXXX")
dest="target/$profile/Federra.app"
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
auth="$app/Contents/MacOS/FederraAuth"
xcrun swiftc -O packaging/Auth.swift -o "$auth"
if [[ $identity = - ]]; then
    codesign --force --sign - "$auth"
else
    codesign --force --timestamp --options runtime --sign "$identity" "$auth"
fi
video="$app/Contents/MacOS/FederraVideo"
xcrun swiftc -O packaging/Video.swift -o "$video"
if [[ $identity = - ]]; then
    codesign --force --sign - "$video"
else
    codesign --force --timestamp --options runtime --sign "$identity" "$video"
fi
install -m 644 prototype/LUCIDE-LICENSE "$res/LUCIDE-LICENSE.txt"
icon=ios/Resources/Assets.xcassets/AppIcon.appiconset/AppIcon.png
for size in 16 32 128 256 512; do
    base="$work/icon.iconset/icon_${size}x$size"
    sips -Z "$size" "$icon" --out "$base.png" >/dev/null
    sips -Z "$((size*2))" "$icon" --out "$base@2x.png" >/dev/null
done
iconutil -c icns "$work/icon.iconset" -o "$res/Federra.icns"
for language in ru en; do
    mkdir "$res/$language.lproj"
    grep '"NSMicrophoneUsageDescription"' "ios/Resources/$language.lproj/InfoPlist.strings" >"$res/$language.lproj/InfoPlist.strings"
done
plist="$app/Contents/Info.plist"
plutil -create xml1 "$plist"
plutil -insert CFBundleExecutable -string federra "$plist"
plutil -insert CFBundleName -string "Federra" "$plist"
plutil -insert CFBundleIdentifier -string org.example.ElementNative "$plist"
plutil -insert CFBundleDevelopmentRegion -string ru "$plist"
plutil -insert CFBundleIconFile -string Federra.icns "$plist"
plutil -insert CFBundleShortVersionString -string "$version" "$plist"
plutil -insert CFBundleVersion -string "$number" "$plist"
plutil -insert CFBundlePackageType -string APPL "$plist"
plutil -insert NSMicrophoneUsageDescription -string "Микрофон нужен для записи голосовых сообщений." "$plist"
plutil -insert CFBundleURLTypes -json '[{"CFBundleURLName":"Matrix","CFBundleURLSchemes":["matrix"]}]' "$plist"
plutil -lint "$plist"
if [[ $identity = - ]]; then
    codesign --force --sign - "$app"
else
    codesign --force --timestamp --options runtime --entitlements packaging/macOS.entitlements --sign "$identity" "$app"
fi
codesign --verify --strict "$app"
if [[ $profile = release ]]; then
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
    hdiutil verify "$dmg"
    mv "$dmg" target/dist/
    shasum -a 256 "target/dist/$image.dmg"
fi
# Replace the generated bundle only after verifying the new copy.
if [[ -e "$dest" ]]; then mv "$dest" "$work/previous.app"; fi
mv "$app" "$dest"
echo "$dest"
