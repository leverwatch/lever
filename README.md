# Lever

Who can change, pause or drain a Stellar DeFi protocol, read from the chain instead of taken on faith.

Work in progress. So far: the CLI skeleton, the RPC and Horizon read layer (`crates/rpc`), tested offline against mainnet responses recorded from 20 to 22 Dec 2026 (`fixtures/rpc`), and the Wasm reader (`crates/wasm`) that tells from a contract's imports whether it can replace its own code, and lists the functions its spec declares that look like admin actions (a candidate list by name and signature; the spec does not say whose authorization a function checks). `crates/graph` reads a contract's instance: which code it runs (Wasm hash, Stellar Asset Contract, or a Protocol 28 shared executable owned by another contract) and every value in its storage with the path that reached it, such as `Config.admin`. It also works out who can act for a G account: how many keys must sign a contract call (the account's medium threshold, ed25519 keys only, as the Soroban host checks it) and how many can change its signers (high threshold), or that no set of keys can. When an admin is a contract, it is classified from its code (custom account, timelock, governance, owner-controlled, Stellar Asset Contract, or unknown), its callable functions are listed, and the first four are followed to the accounts they hold power for, with a depth limit; anything that cannot be read stays in the map as unresolved. All of it comes together as a versioned JSON report per contract (code, roles and who holds them, pause switches, dependencies, candidate admin functions, evidence for each claim, and stated limits); `fixtures/reports` holds eight reviewed examples, including Blend's "Fixed v2.1" pool, whose admin is an owner-controlled contract held by a 4 of 7 multisig.

Reports also cover powers outside the protocol: for each Stellar asset contract it depends on, the asset, the issuer's signers, whether the issuer can freeze the protocol's balance (AUTH_REVOCABLE) or claw it back (the clawback flag on that balance entry), and who administers the asset contract, following an admin contract's own roles; plus any CAP-77 network freeze that touches the contract or its role accounts.

For each candidate admin function, Lever asks the network who must authorize it: it builds the call with current storage values (role addresses as candidate callers) and runs it through `simulateTransaction`, which reports every authorization the call needs. Nothing is signed or submitted. A call that fails in simulation leaves its caller unconfirmed rather than guessed.

Protocol adapters add what code alone cannot show, each with where it was checked. The Blend v2 pool adapter marks who can call each admin function (from `require_auth` in Blend's pool source: `update_status` and `set_reserve` are open to anyone), the 7-day queue on reserve changes, the fixed oracle, the pool status, and the asset powers over every reserve the pool holds.

A protocol can publish a powers manifest: the machine-readable form of the privileged roles and upgrade paths SDF's DeFi security standards ask protocols to disclose. `lever_graph::manifest::check` gives each claim a verdict (matches, differs, cannot check) and lists powers seen on chain that the manifest does not mention. `manifests/examples` has four manifests drafted from Blend, Soroswap, DeFindex and Aquarius public docs, each claim with its quote and URL; none was written or approved by those protocols.

A protocol can also declare its manifest on chain: the Lever registry (`leverwatch/lever-contracts`, testnet `CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ`) records the manifest's SHA-256 under the declaring address. `lever check` looks up declarations only from addresses that hold a role in the contract, and says whether the declared hash matches the file being checked, so a declaration by anyone else carries no weight. `manifests/demo-protocol.json` is declared this way by the admin of Lever's own testnet demo protocol (transaction `8fb176f408a5a39d9b90dcf054ff37c4d36d29a6689351756f8de2b76d7d87d8`); no mainnet protocol has declared one yet.

`lever_graph::watch` watches contracts two ways: `executable_update` system events (emitted whenever a contract replaces its code; RPC keeps about 7 days of them) and a snapshot diff of each contract's code, role addresses and switches, which also catches changes made while nothing was watching. Alerts come out as JSON and as an Atom feed. A contract that cannot be read keeps its last snapshot and raises an "unreadable" alert instead of being forgotten.

Mainnet Wasm used by the golden tests is not stored here (it belongs to its authors). `fixtures/wasm/SOURCES.tsv` lists each contract and Wasm SHA-256; `cargo run -p lever-wasm --example record_wasm` fetches them by hash, then `cargo test -- --ignored` runs those tests.

## Run the demo

One command, with Docker (nothing else needed):

```sh
docker build -t lever . && docker run --rm lever
```

Or with Rust 1.96.0: `cargo build --release && ./demo.sh`.

The demo downloads the contracts' code from mainnet by hash (each checked by SHA-256), then shows: who controls the Soroswap aggregator and a Blend lending pool, three protocols' documented claims checked against the chain, a manifest declared on chain by the admin of Lever's testnet demo protocol, and one live read of the aggregator as it is now. Steps 1 to 4 replay responses recorded on 20 and 22 Dec 2026, so they give the same answer every run; step 5 is live.

## Independent validation

`scripts/validate.py` re-checks every report in `fixtures/reports` without any Lever code: it fetches each contract's Wasm with the Stellar CLI and parses the import section itself, reads instance storage with `stellar contract read` and finds each role at the reported path, recomputes signer thresholds from raw Horizon responses, and compares Lever's host-function table with `env.json` from soroban-env-common 30.0.1. `--self-test` plants errors in a report and fails unless they are caught. Run on 22 Dec 2026: all 8 reports agreed and the self-test caught every planted error. It reads mainnet live, so a later mismatch can also mean the chain changed.

```sh
python3 scripts/validate.py --self-test && python3 scripts/validate.py   # needs Stellar CLI 30+ on PATH
```

## Use

```sh
lever scan <contract-id>              # who can change, pause or drain it (add --json for the report)
lever check manifests/examples/blend.json   # verdict per claim; exits 1 if any claim differs
lever watch                            # one watcher run over protocols.json; writes watch-out/alerts.json, alerts.atom and a run log runs.json
lever publish                          # reports for protocols.json, manifest checks and watcher files under public/data/<version>/, pointer written last
```

All commands read mainnet live by default. `--record <dir>` saves every response a command reads; `--offline` replays the responses recorded in `fixtures/rpc` and needs the contracts' Wasm locally: `lever fetch-wasm` downloads it by hash. The watcher only runs live.

## Build

Requires Rust 1.96.0 (pinned in `rust-toolchain.toml`).

```sh
cargo build --release
./target/release/lever --help
```

## License

MIT
