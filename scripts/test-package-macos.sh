#!/bin/bash
# Exercise the release script without signing, submitting or mounting a real image.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/scripts" "$tmp/target/release" "$tmp/prototype" "$tmp/bin"
cp "$(dirname "$0")/package-macos.sh" "$tmp/scripts/"
cd "$tmp"
touch target/release/federra prototype/LUCIDE-LICENSE
for cmd in codesign xcrun sips iconutil plutil grep; do ln -s /usr/bin/true "bin/$cmd"; done
printf '#!/bin/sh\necho fixture#0.1.9\n' >bin/cargo
cat >bin/hdiutil <<'EOF'
#!/bin/bash
case $1 in
    create) touch "${!#}" ;;
    attach) mkdir -p "$3/Federra.app"; touch attached ;;
    detach) touch detached ;;
esac
EOF
cat >bin/spctl <<'EOF'
#!/bin/bash
echo "${!#}" >> assessed
exit "$ASSESS_STATUS"
EOF
chmod +x bin/{cargo,hdiutil,spctl}
export PATH="$tmp/bin:$PATH" MACOS_SIGN_IDENTITY=test MACOS_NOTARY_PROFILE=test
unset CARGO_TARGET_DIR BUILD_NUMBER
if ASSESS_STATUS=0 bash scripts/package-macos.sh --distribution; then
    echo 'Distribution reused the default build number' >&2
    exit 1
fi
export BUILD_NUMBER=29
if ASSESS_STATUS=3 bash scripts/package-macos.sh --distribution; then
    echo 'Gatekeeper rejection did not stop distribution' >&2
    exit 1
fi
[[ -f attached && -f detached && ! -d target/release/Federra.app ]]
[[ $(cat assessed) == */mounted/Federra.app ]]
if compgen -G 'target/dist/*.dmg' >/dev/null; then exit 1; fi
ASSESS_STATUS=0 bash scripts/package-macos.sh --distribution
compgen -G 'target/dist/*.dmg' >/dev/null
ASSESS_STATUS=3 bash scripts/package-macos.sh --signed-local
[[ $(wc -l <assessed) -eq 2 ]]
