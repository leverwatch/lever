# Internal security review

This is the Lever team's own review, done on 22 Dec 2026. It is not an audit.

## What was checked

- **Dependencies.** `cargo audit` against the RustSec database (1,683 advisories loaded on 22 Dec 2026) found no advisories for the 132 crates in `Cargo.lock`.
- **Secrets.** Lever reads only public chain data and never takes a secret key. Every staged change was scanned before each commit for strings that look like Stellar secret seeds or private-key markers; the scans found none. Recorded fixtures are public RPC and Horizon responses.
- **Third-party code.** Mainnet Wasm belongs to its authors and is not committed. `fixtures/wasm/SOURCES.tsv` lists hashes; `lever fetch-wasm` downloads by hash and refuses any file whose SHA-256 differs. When `--record` is used, contract code is fetched over a separate connection that is never recorded. A check on 22 Dec 2026 found no contract code entries in `fixtures/rpc`.
- **Input handling.** Contract and account IDs are parsed as strkeys before any request. `fetch-wasm` refuses labels that could write outside its folder (test: `fetch_wasm_refuses_labels_that_leave_the_folder`). Generated files (watcher state, alerts, published data) are written to a temporary file and renamed, so readers never see half a file; `publish` writes the `latest.json` pointer last. The Atom feed escapes every text field.
- **Network.** HTTPS through `ureq` with rustls. Retries are bounded (5 attempts, doubling backoff) and only for rate limits, server errors and dropped connections.
- **Simulation.** Callers are confirmed with `simulateTransaction`, which never signs or submits. The simulated source is the all-zero ed25519 key: nobody holds its private key and it holds no role in any mapped contract. A function that takes its caller as an argument is simulated with every role address and with that key as an outsider, so a success for one role is never read as "only this role".
- **CI.** GitHub Actions with `permissions: contents: read`, third-party actions pinned to commit SHAs, no secrets used.
- **Container.** The demo image runs as an unprivileged user (uid 10001), not root.

## Known limitations

- Lever's conclusions are only as good as the chain data and the methods described in `docs/how-it-works.md`. Candidate admin functions are found by name and signature; a simulation that fails leaves a caller unconfirmed.
- Reports reflect the ledger at the time they were read; the watcher exists because control can change later.
- Public RPC and Horizon endpoints can rate-limit or fail; Lever keeps those reads in the report as gaps (an unresolved holder, an asset marked not read, `network_freeze.read: false`, a manifest declaration lookup listed as unread) rather than turning them into a "none".
