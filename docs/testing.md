# Tests and coverage

423 tests, run on every push. All but the forecast's 17 also run on Windows. GitHub also measures line coverage of the contracts and the engine each time, and fails the push if the contracts drop below 100% or the engine below 80%. The site was measured on 29 Dec 2026.

| Part | Tests | Lines covered |
| --- | --- | --- |
| Guard, exit, registry and demo protocol contracts | 56 | **100%** |
| Site: reading and checking a transaction, a wallet, a signer, the forecast or the early calls (their page display code is not unit tested; instead, GitHub [opens every page in Chrome](https://github.com/leverwatch/lever-web/blob/main/scripts/live-check.mjs) on each push, at desktop and phone width) | 141 | 94%, before the forecast |
| Forecast: scheduled or uploaded code on a copy of mainnet | 17 | not measured |
| Engine: reading compiled code (`crates/wasm`) | included below | 96% |
| Engine: finding who must sign (`callers.rs`) | included below | 94% |
| Engine: trying to skip a wait (`skip.rs`) | included below | 97% |
| Engine: the directory scan (`census.rs`) | included below | 96% |
| Engine, all of it | 209 | 80% |

Most of the engine's gap is the command line itself and code that reads the live network. The demo runs the main commands on every push, and Lever's answers are checked against [real upgrades](how-it-works.md#checking-the-answers-against-real-upgrades).

We also break the code on purpose, one small change at a time, and see whether a test notices ([cargo-mutants](https://github.com/sourcefrog/cargo-mutants)). This found real gaps in our tests, now closed. GitHub runs it again when this code changes and every week, for [the engine](https://github.com/leverwatch/lever/actions/workflows/planted-bugs.yml) and [the contracts](https://github.com/leverwatch/lever-contracts/actions/workflows/planted-bugs.yml), and fails if a single change goes unnoticed. Changes that did not compile are left out.

| Part | Breaks the tests caught |
| --- | --- |
| Guard, registry and demo protocol contracts | **30 of 30** |
| Exit contract | **51 of 51** |
| Engine: reading compiled code | **126 of 126** |
| Engine: finding who must sign, and the wait (`callers.rs`, `account.rs`) | **111 of 111** |
| Engine: trying to skip a wait (`skip.rs`) | **39 of 39** |
| Engine: the directory scan (`census.rs`) | **36 of 36** |

To measure it yourself, with [cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov): `cargo run -p lever-cli -- fetch-wasm`, then `cargo llvm-cov --workspace -- --include-ignored`.
