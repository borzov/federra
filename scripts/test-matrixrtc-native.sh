#!/bin/bash
# Exercise the standalone macOS module without changing the shipped app.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin ]] || { echo "macOS required" >&2; exit 2; }
package=packaging/macos-calls
swift test --traits CallLab --disable-automatic-resolution --package-path "$package"
bin=$(swift build --package-path "$package" --show-bin-path)
rustc --edition 2024 "$package/Tests/smoke.rs" -L "$bin" -C link-arg=-Wl,-rpath,"$bin" -o "$bin/rust-smoke"
"$bin/rust-smoke"
if [[ ${1:-} == --audio || ${1:-} == --sticky || ${1:-} == --element ]]; then
    swift build --traits CallLab --disable-automatic-resolution --package-path "$package" --product AudioProbe
    rustc --edition 2024 "$package/Tests/audio.rs" -L "$bin" -C link-arg=-Wl,-rpath,"$bin" -o "$bin/audio-probe"
    export FEDERRA_AUDIO_PROBE="$bin/audio-probe"
    bash scripts/test-matrixrtc-media.sh "--native-${1#--}"
fi
