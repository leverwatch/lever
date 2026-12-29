# AGENTS.md

Instructions for working on this repository.

## Layout

- `crates/rpc`: Stellar RPC and Horizon client. `Transport` is live HTTP or `FixtureTransport` (replay or record by request hash).
- `crates/wasm`: reads a contract's Wasm: imports (host powers), exports, `contractspecv0` functions, candidate admin functions. `compare.rs` follows calls to find what a new build adds.
- `crates/graph`: instance storage paths, account control, contract holders, asset powers, CAP-77, callers by simulation, `skip.rs` (can an upgrade's wait be skipped), the Blend adapter, reports, manifests, registry declarations, the watcher.
- `crates/cli`: the `lever` binary, one file per command; `main.rs` only reads the arguments. `action.yml` runs its `compare` command as a GitHub Action.
- `fixtures/rpc`: recorded responses. `fixtures/reports`: reviewed golden reports. `fixtures/wasm/SOURCES.tsv`: hashes of mainnet Wasm (the binaries are not committed). `fixtures/wasm/own`, `fixtures/wasm/upg`: Lever's own Wasm.
- `manifests/`: powers manifests. `protocols.json`: contracts mapped by default. `scripts/validate.py`: independent re-check of the golden reports.

## Commands

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run --locked -p lever-cli -- fetch-wasm          # mainnet Wasm by hash, needed by the next line
cargo test --workspace --locked -- --ignored            # golden tests on mainnet Wasm
python3 scripts/validate.py --self-test && python3 scripts/validate.py   # needs Stellar CLI 30+ on PATH
./demo.sh                                               # or: docker build -t lever . && docker run --rm lever
scripts/package.sh x86_64-linux && scripts/try-package.sh dist/lever-x86_64-linux.tar.gz   # what release.yml publishes on a tag
```

## Rules

- Mainnet is read only. Never commit secret keys, `.env` files, or third-party Wasm.
- Re-record fixtures with `lever <command> --record fixtures/rpc` or the `record_*` examples. Recording changes responses that carry the current ledger; regenerate golden reports into a scratch folder, validate the JSON, and compare with ledgers and balances masked before replacing them.
- A claim in a report must come with evidence; when a read or simulation fails, the report says unresolved or not known instead of guessing.
