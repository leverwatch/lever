#!/usr/bin/env sh
# Lever demo: who can change, pause or drain real Stellar DeFi contracts.
# Steps 1 to 4 replay responses recorded on 20 and 22 Dec 2026 (fixtures/rpc), so they
# give the same answer every time. Step 5 reads mainnet live, so it shows today's state.
set -e
LEVER="${LEVER:-lever}"
command -v "$LEVER" >/dev/null 2>&1 || LEVER=./target/release/lever

section() { printf '\n==== %s ====\n' "$1"; }

section "0. Contract code: fetched from mainnet by hash, each checked by SHA-256"
"$LEVER" fetch-wasm

section "1. Soroswap aggregator v3 (recorded 20 to 22 Dec 2026)"
"$LEVER" scan CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4 --offline

section "2. Blend lending pool \"Fixed\" (recorded 20 to 22 Dec 2026)"
"$LEVER" scan CAJJZSGMMM3PD7N33TAPHGBUGTB43OC73HVIK2L2G6BNGGGYOSSYBXBD --offline

section "3. What protocols say vs what the chain shows (manifests drafted from public docs)"
"$LEVER" check manifests/examples/blend.json --offline
"$LEVER" check manifests/examples/soroswap.json --offline
"$LEVER" check manifests/examples/aquarius.json --offline

section "4. A manifest signed on chain by the contract's own admin (Lever's testnet demo protocol)"
"$LEVER" check manifests/demo-protocol.json --network testnet --offline --wasm-dir fixtures/wasm/own

section "5. Live: the aggregator right now"
"$LEVER" scan CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4 --no-simulate \
  || echo "Live read failed (network or RPC limits); the recorded results above still stand."
