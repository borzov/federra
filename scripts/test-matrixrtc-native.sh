#!/bin/bash
# Exercise the standalone macOS module without changing the shipped app.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin ]] || { echo "macOS required" >&2; exit 2; }
package=packaging/macos-calls
swift test --disable-automatic-resolution --package-path "$package"
bin=$(swift build --package-path "$package" --show-bin-path)
rustc --edition 2024 "$package/Tests/smoke.rs" -L "$bin" -C link-arg=-Wl,-rpath,"$bin" -o "$bin/rust-smoke"
"$bin/rust-smoke"
