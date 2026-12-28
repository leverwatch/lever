#!/usr/bin/env sh
# Unpacks a package into an empty folder, runs its demo there and checks what it said.
# usage: scripts/try-package.sh dist/lever-<name>.tar.gz
set -eu
dir=$(mktemp -d)
tar -xzf "$1" -C "$dir"
cd "$dir/lever"
./demo.sh | tee demo.log
for expected in \
  "Code: CAN be replaced (update_current_contract_wasm)" \
  "Code: cannot be replaced by this contract" \
  "hash matches this file" \
  "==== 7. Live:"; do
  grep -qF "$expected" demo.log || { echo "the demo never said: $expected"; exit 1; }
done
rm -rf "$dir"
echo "the packaged demo works"
