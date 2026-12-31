#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
target=${1:-aarch64-apple-ios-sim}
profile=${2:-debug}
case "$target" in
  aarch64-apple-ios|aarch64-apple-ios-sim) ;;
  *) echo "Unsupported iOS target: $target" >&2; exit 2 ;;
esac
case "$profile" in
  release) set -- --release ;;
  debug) set -- ;;
  *) echo "Expected debug or release" >&2; exit 2 ;;
esac
export IPHONEOS_DEPLOYMENT_TARGET=17.0
cargo build --locked --timings --lib --target "$target" --target-dir target/mobile "$@"
cargo run --locked --timings -p federra-bindgen -- generate --metadata-no-deps \
  "target/mobile/$target/$profile/libelement_native.a" -l swift -o target/ios --no-format
version=$(cargo pkgid --locked)
version=${version##*#}
printf 'MARKETING_VERSION = %s\n' "${version##*@}" >target/ios/Version.xcconfig
python3 scripts/localize.py ios target/ios/Localized
cp ios/Resources/Assets.xcassets/AppIcon.appiconset/AppIcon.png target/ios/Raven.png
xcodegen generate --spec ios/project.yml
pins=ios/Federra.xcodeproj/project.xcworkspace/xcshareddata/swiftpm
mkdir -p "$pins"
cp packaging/macos-calls/Package.resolved "$pins/"
