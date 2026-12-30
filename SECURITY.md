# Internal security review

This is the Lever team's own review, first done on 22 Dec 2026 and updated on 26 Dec for the directory census, scheduled upgrades and the upgrade check, and on 27 Dec for the release check. It is not an audit. The website has its own page: [lever-web/SECURITY.md](https://github.com/leverwatch/lever-web/blob/main/SECURITY.md).

What could go wrong, and the test that stops each case, is listed in [docs/threats.md](docs/threats.md).

## What was checked

- **Dependencies.** `cargo audit` against the RustSec database (1,691 advisories loaded on 26 Dec 2026) found no advisories for the 132 crates in `Cargo.lock`. Since 30 Dec GitHub [repeats this](https://github.com/leverwatch/lever/actions/workflows/dependencies.yml) by itself.
- **Secrets.** Lever reads only public chain data and never takes a secret key. Every staged change was scanned before each commit for strings that look like Stellar secret seeds or private-key markers; the scans found none. Recorded fixtures are public RPC and Horizon responses.
- **Third-party code.** Mainnet Wasm belongs to its authors and is not committed. `fixtures/wasm/SOURCES.tsv` lists hashes; `lever fetch-wasm` downloads by hash and refuses any file whose SHA-256 differs. When `--record` is used, contract code is fetched over a separate connection that is never recorded. A check on 22 Dec 2026 found no contract code entries in `fixtures/rpc`.
- **Input handling.** Contract and account IDs are parsed as strkeys before any request. `fetch-wasm` refuses labels that could write outside its folder (test: `fetch_wasm_refuses_labels_that_leave_the_folder`). Generated files (watcher state, alerts, published data) are written to a temporary file and renamed, so readers never see half a file; `publish` writes the `latest.json` pointer last. The Atom feed escapes every text field.
- **Network.** HTTPS through `ureq` with rustls. Retries are bounded (5 attempts, doubling backoff) and only for rate limits, server errors and dropped connections.
- **Simulation.** Callers are confirmed with `simulateTransaction`, which never signs or submits. The simulated source is the all-zero ed25519 key: nobody holds its private key and it holds no role in any mapped contract. A function that takes its caller as an argument is simulated with every role address and with that key as an outsider, so a success for one role is never read as "only this role".
- **Wrong answers.** For a tool like this, a wrong "nobody can change it" is the worst bug. A call counts as an upgrade only when the network's own `executable_update` event appears in the simulation, never because of its name. A failed read is an error or "not read", never "no": a review on 26 Dec found one place where a failed clock read was published as "no wait", and it now has a test (`an_unread_clock_is_an_error_not_a_missing_wait`).
- **Checks against reality.** Recent mainnet upgrades are compared with the signer Lever names, and `scripts/validate.py` rechecks the reviewed reports without Lever's code.
- **Release check.** The GitHub Action passes its inputs as environment variables, never as part of a script, and uses no secrets. An error exits 2, so it is never read as a pass. Known gaps are listed in [docs/release-check.md](docs/release-check.md#what-it-does-not-see).
- **CI.** GitHub Actions with `permissions: contents: read`, third-party actions pinned to commit SHAs, no secrets used.
- **Container.** The demo image runs as an unprivileged user (uid 10001), not root.

## Known limitations

- Lever's conclusions are only as good as the chain data and the methods described in `docs/how-it-works.md`. Candidate admin functions are found by name and signature; a simulation that fails leaves a caller unconfirmed.
- Reports reflect the ledger at the time they were read; the watcher exists because control can change later.
- A wait is what the normal upgrade call shows. Lever then tries to skip it in simulation, with the emergency switches and delay settings it finds. When every attempt is refused, another way may still exist. A wait kept by a separate timelock contract is read, not tested.
- Public RPC and Horizon endpoints can rate-limit or fail; Lever keeps those reads in the report as gaps (an unresolved holder, an asset marked not read, `network_freeze.read: false`, a manifest declaration lookup listed as unread) rather than turning them into a "none".
