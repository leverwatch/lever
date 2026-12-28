#!/usr/bin/env sh
# Builds lever and packs it with its demo: dist/lever-<name>.tar.gz and its SHA-256.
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
rm -rf "dist/lever" "dist/$name.tar.gz"
mkdir -p dist/lever
cp "$bin" demo.sh protocols.json README.md LICENSE dist/lever/
git ls-files fixtures manifests | tar -cf - -T - | tar -xf - -C dist/lever
tar -czf "dist/$name.tar.gz" -C dist lever
rm -rf dist/lever
cd dist
if command -v sha256sum >/dev/null; then sha256sum "$name.tar.gz"; else shasum -a 256 "$name.tar.gz"; fi > "$name.tar.gz.sha256"
cat "$name.tar.gz.sha256"
