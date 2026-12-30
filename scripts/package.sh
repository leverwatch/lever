#!/usr/bin/env sh
# Builds lever and packs it with its demo: dist/lever-<name>.tar.gz and its SHA-256.
# On Windows, from Git Bash, it is a .zip.
# usage: scripts/package.sh <name> [rust-target]
set -eu
cd "$(dirname "$0")/.."
name="lever-$1"
target_dir="${CARGO_TARGET_DIR:-target}"
if [ -n "${2:-}" ]; then
  cargo build --release --locked -p lever-cli --target "$2"
  bin="$target_dir/$2/release/lever"
else
  cargo build --release --locked -p lever-cli
  bin="$target_dir/release/lever"
fi
demo=demo.sh
pack="$name.tar.gz"
case "$1" in *-windows) bin="$bin.exe" demo=demo.cmd pack="$name.zip" ;; esac
rm -rf "dist/lever" "dist/$pack"
mkdir -p dist/lever
cp "$bin" "$demo" protocols.json README.md LICENSE dist/lever/
git ls-files fixtures manifests | tar -cf - -T - | tar -xf - -C dist/lever
case "$pack" in
  *.zip) (cd dist && 7z a -bso0 "$pack" lever) ;;
  *) tar -czf "dist/$pack" -C dist lever ;;
esac
rm -rf dist/lever
cd dist
if command -v sha256sum >/dev/null; then sha256sum "$pack"; else shasum -a 256 "$pack"; fi > "$pack.sha256"
cat "$pack.sha256"
