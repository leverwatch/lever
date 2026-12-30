#!/usr/bin/env sh
# Unpacks a package into an empty folder, runs its demo there and checks what it said.
# usage: scripts/try-package.sh dist/lever-<name>.tar.gz (or .zip, on Windows)
set -eu
dir=$(mktemp -d)
case "$1" in
  *.zip) 7z x -bso0 -o"$dir" "$1"; cd "$dir/lever"; ./demo.cmd | tee demo.log ;;
  *) tar -xzf "$1" -C "$dir"; cd "$dir/lever"; ./demo.sh | tee demo.log ;;
esac
for expected in \
  "Code: CAN be replaced (update_current_contract_wasm)" \
  "Code: cannot be replaced by this contract" \
  "hash matches this file" \
  "==== 7. Live:"; do
  grep -qF "$expected" demo.log || { echo "the demo never said: $expected"; exit 1; }
done
rm -rf "$dir"
echo "the packaged demo works"
