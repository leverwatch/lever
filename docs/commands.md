# Commands

Build first with `cargo build --release` (Rust 1.96.0). The binary is `./target/release/lever`; `lever --help` lists every option.

```sh
lever scan <contract-id>              # who can change, pause or drain it (add --json for the report)
lever compare <contract-id> new.wasm  # release check: what a new build could do that the running code cannot; exits 1 on a new power
lever compare <contract-id> --scheduled   # the same for an upgrade the contract has already scheduled
lever activity <G-account>            # when a role account last sent a transaction, how often, and its privileged-looking calls (90 days of Horizon history)
lever census --directory <public-directory clone>   # every contract in StellarExpert's directory: can its code be replaced, and by whom
lever upgrades --out check.json      # every code upgrade the RPC still keeps (about 7 days), checked against who Lever names
lever holdings <contract-id>          # what it holds, priced by the on-chain oracle the mapped Blend pools use
lever check manifests/examples/blend.json   # verdict per claim; exits 1 if any claim differs, 3 if none could be checked
lever watch                            # one watcher run over protocols.json; writes watch-out/alerts.json, alerts.atom and a run log runs.json
lever publish                          # reports for protocols.json, manifest checks, keys.json (activity of every role account), values.json (holdings priced by that oracle) and watcher files under public/data/<version>/, pointer written last
```

All commands read mainnet live by default. `--record <dir>` saves every response a command reads; `--offline` replays the responses recorded in `fixtures/rpc` and needs the contracts' Wasm locally: `lever fetch-wasm` downloads it by hash. The watcher only runs live. The release check has [its own page](release-check.md), with the GitHub Action.

## What the demo shows

The demo downloads the contracts' code from mainnet by hash (each checked by SHA-256), then shows: who controls the Soroswap aggregator and a Blend lending pool, three protocols' documented claims checked against the chain, a manifest declared on chain by the admin of Lever's testnet demo protocol, then three live reads: the aggregator as it is now, its admin key's history (including the 23 Nov 2026 upgrade and the Wasm hash it installed), and what Blend's "Fixed v2.1" pool holds, priced by the oracle the pool uses. Steps 1 to 4 replay responses recorded on 20 and 22 Dec 2026, so they give the same answer every run; steps 5 to 7 are live.

## The independent validator

`scripts/validate.py` re-checks every report in `fixtures/reports` without any Lever code: it fetches each contract's Wasm with the Stellar CLI and parses the import section itself, reads instance storage with `stellar contract read` and finds each role at the reported path, recomputes signer thresholds from raw Horizon responses, and compares Lever's host-function table with `env.json` from soroban-env-common 30.0.1. `--self-test` plants errors in a report and fails unless they are caught. Run on 26 Dec 2026: all 8 reports agreed and the self-test caught every planted error. It reads mainnet live, so a later mismatch can also mean the chain changed.
