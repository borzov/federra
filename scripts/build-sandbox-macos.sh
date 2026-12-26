#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
crate=gpui_platform_macos-0.3.0
archive="${CARGO_HOME:-$HOME/.cargo}/registry/cache/index.crates.io-1949cf8c6b5b557f/$crate.crate"
if [[ ! -f $archive ]]; then
    cargo fetch --locked --target "$(rustc -vV | sed -n 's/^host: //p')"
fi
echo "c824aeadb7d718d6407c7cb61912844a89e948085419446b641af737657d3afd  $archive" | shasum -a 256 -c -
mkdir -p target/sandbox
work=$(mktemp -d target/sandbox/gpui.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
tar -xzf "$archive" -C "$work"
patch -d "$work/$crate" -p1 < packaging/gpui-macos.patch
if [[ ${1:-} == --production ]]; then
    unset FEDERRA_SANDBOX_PREVIEW
    cargo build --config "paths=['$work/$crate']" --locked --release --features desktop --bin federra --target-dir target/sandbox
else
    FEDERRA_SANDBOX_PREVIEW=1 cargo build --config "paths=['$work/$crate']" --locked --release --features desktop --bin federra --target-dir target/sandbox
fi
cp "$work/$crate/LICENSE-APACHE" target/sandbox/GPUI-LICENSE.txt
