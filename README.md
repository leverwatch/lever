# Lever

**Who can change, pause or drain a Stellar contract, read from the chain instead of taken on faith.**

Before you put money into a DeFi protocol, you should know who can change its rules. On Stellar mainnet, one key can replace the code of the Soroswap aggregator v3: its `upgrade` call, simulated on mainnet, asks for the signature of `Config.admin` alone, an account whose single key meets its threshold. And that key has used it: on 23 Nov 2026 it called `upgrade` and installed the code the aggregator runs today ([transaction a63e8e58…ad33](https://stellar.expert/explorer/public/tx/a63e8e58a88623b4a22a0a4cab19c1514ebcc0d28702f04e384bc615e634ad33); the Wasm hash it names, `72138d72…901f`, is the one deployed). On 6 Dec 2026, a single key at Aquarius, its EmergencyAdmin, switched on emergency mode, which in Aquarius's code lets an upgrade skip its waiting time; the 2-of-3 admin then replaced the code of all five mapped Aquarius contracts, committing and applying each upgrade in the same transaction, and emergency mode was switched off again by 21:32 UTC (router upgrade: [transaction a1d7c2ad…913a](https://stellar.expert/explorer/public/tx/a1d7c2ad2989b0ddfe48b999524d3127fcdab178027af161b1a4d4f38b7e913a)). Lever finds facts like this for any contract and shows the evidence for each one.

[![ci](https://github.com/leverwatch/lever/actions/workflows/ci.yml/badge.svg)](https://github.com/leverwatch/lever/actions/workflows/ci.yml)

**Live:** [leverwatch.pages.dev](https://leverwatch.pages.dev/), nothing to install and no wallet. Same site on GitHub Pages: [leverwatch.github.io/lever-web](https://leverwatch.github.io/lever-web/).

**Links:** [site and data (lever-web)](https://github.com/leverwatch/lever-web) · [contracts (lever-contracts)](https://github.com/leverwatch/lever-contracts) · [verify the record](https://github.com/leverwatch/lever-web/blob/main/scripts/verify.mjs) · [independent validation](scripts/validate.py) · [open data](https://github.com/leverwatch/lever-web/tree/main/data)

## What it has done so far

Since 22 Dec 2026:

- **22 mainnet contracts mapped** from Blend v2, Soroswap, Aquarius, DeFindex and FxDAO: code, roles, signers, pause switches, asset powers, each with its evidence. 12 since 22 Dec, 10 more (Aquarius pools, a Soroswap pair, DeFindex strategies, FxDAO) since 26 Dec.
- **Every contract in StellarExpert's public directory checked**: 470 contracts from 57 projects, read on 26 Dec 2026. 287 can have their code replaced, one key can do it at once in 39, and Lever names who must sign for 283 of the 287, each confirmed by simulating the upgrade on mainnet. Where a timelock or multisig signs, it is followed to its wait, its signers and any role that can skip the wait (`lever census`, repeated daily).
- **A scheduled upgrade published before it was put in place**: on 23 Dec 2026 one key scheduled new code for 97 contracts of a second Aquarius deployment, ready from 26 Dec 17:03 UTC (not the router Aquarius's docs list, and it had no activity in the day before). Lever's record naming its router and fee collector was [anchored on testnet at 18:27:06 UTC](https://stellar.expert/explorer/testnet/tx/056d55c335f0a15c2d6848f98db014a932b3232080774c6509f65fe9463f254a), while both still ran their old code.
- **The history of every role account**, read from Horizon: when it last sent a transaction, on how many of the last 30 days, and each call it sent in the last 90 days whose name says it changes code, control, funds or a pause switch, including calls made from inside a batch, linked to its mainnet transaction (`keys.json` in each data version).
- **Its answers checked against real upgrades**: every code upgrade on mainnet that the RPC still keeps (about 7 days) is compared with the signer Lever's simulation names. On 26 Dec 2026, all 30 of the 32 upgrades it could check matched: 8 signed by the key Lever names, 15 smart wallets authorizing themselves, 7 made through the governance contract Lever names; the other 2 had no signer Lever could name (`lever upgrades`, and `upgrade-check.json` in each data version).
- **Upgrade waiting times** read from simulation: a first step such as Aquarius's `commit_upgrade` writes a deadline, and Lever reports the wait (3 days for Aquarius).
- **What the mapped contracts hold**, priced by the oracle the mapped Blend pools themselves use (`values.json`).
- **Data versions anchored on Stellar testnet**: several times a day (GitHub has run it every 5 to 9 hours) a scheduled job reads every mapped contract again, publishes a new data version and records the SHA-256 of its file list in the Lever registry. The first is [transaction a08b2afb…18e4](https://stellar.expert/explorer/testnet/tx/a08b2afbf4cc18fdcd756aa2df8340ac0a785a9a8961474ee0506d980eb718e4). Each anchored version and its transaction is listed in lever-web's `data/anchors.json`, and `node scripts/verify.mjs` there rechecks them with no keys.
- **Watcher runs** that compare every contract's code, roles and switches with the previous snapshot and read code-upgrade events in between. None has found a change so far.
- **One manifest declared on chain** by the admin of Lever's testnet demo protocol ([transaction 8fb176f4…87d8](https://stellar.expert/explorer/testnet/tx/8fb176f408a5a39d9b90dcf054ff37c4d36d29a6689351756f8de2b76d7d87d8)).

## Judges: start here

| Path | What you will see | Time | What you need |
| --- | --- | --- | --- |
| [The site's home page](https://leverwatch.pages.dev/): paste any mainnet contract address | Whether its code can be replaced, and who is stored as admin with how many keys, read live in your browser | under 1 minute | nothing |
| [The site's Check page](https://leverwatch.pages.dev/sign.html): press "A real swap", or paste your own transaction | Every contract that transaction can run, nested ones included (17 for that swap), and who can change each one, before anyone signs | 1 minute | nothing |
| [The site's Directory page](https://leverwatch.pages.dev/directory.html): search a project by name | For any of 470 listed contracts: can its code be replaced, whose signature that takes, any wait, and upgrades already scheduled | 1 minute | nothing |
| [The contract page for the Soroswap aggregator v3](https://leverwatch.pages.dev/contract.html?id=CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4) | The authority path down to one key, every admin call with its mainnet simulation | 1 minute | nothing |
| `node scripts/verify.mjs https://leverwatch.pages.dev/` in lever-web | Every published file checked against its testnet anchor, ending in PASS or FAIL | 15 seconds | Node 18+ |
| `docker build -t lever . && docker run --rm lever` here | The full demo: two contracts mapped, three docs-vs-chain checks, an on-chain manifest declaration, then three live reads: the aggregator, its admin key's history (the 23 Nov upgrade included) and what Blend's largest pool holds | about 4 to 7 minutes | Docker |
| `python3 scripts/validate.py` here | Every reviewed report re-checked without Lever's code | about 1 minute | Stellar CLI 30+ |

## Who it is for

- **Depositors and their wallets**, before money goes in: who can upgrade, pause or freeze it.
- **Integrators** (aggregators, vaults, lending markets) deciding which contracts to route funds through, and watching them afterwards.
- **Protocols** that want to publish their powers in a form anyone can check against the chain.

## How it differs from a security scanner

Scanners read a contract's source before it ships and flag risky code patterns. Lever reads what is already deployed on mainnet, including contracts whose source is not public (the Soroswap aggregator v3's is not), and answers a different question, for a contract or for a transaction you are about to sign: who can change, pause or drain it today, how many keys that takes, what those keys have done, and how much is at stake.

## The problem

SDF's DeFi security standards say: "Users and integrators should be able to see the full set of powers that exist over a protocol" ([Stellar DeFi security standards and best practices](https://stellar.org/blog/ecosystem/stellar-defi-security-standards-and-best-practices)). Today that view comes from each protocol's own docs, which are written by the party holding the powers and can be incomplete. In the public docs Lever read, Soroswap's call the AMM non-upgradeable and warn that protocols the aggregator calls may upgrade their code, but never say that the aggregator's own code can be replaced, or by how many keys; Aquarius's say nothing about who can replace the router's code or how long an upgrade waits. Of the 22 contracts Lever maps, 8 can have their code replaced (see the manifests in lever-web).

## What Lever does

It reads each contract from the chain: the Wasm (whether it imports a host function that replaces its own code), instance storage (every address under a role-like name), each role holder's signers and thresholds on Horizon, contracts that hold roles, the assets the contract holds and who can freeze or claw them back, and CAP-77 network freezes. It then asks the network, through `simulateTransaction`, whose signature each admin function needs; where a function takes its caller as an argument, it tries every role and an outsider, so one role passing is never read as "only this role". A protocol can publish a powers manifest; Lever checks each claim against the chain and lists the powers the manifest leaves out.

## Why it only works on Stellar

| Need | Stellar feature | Where in the code |
| --- | --- | --- |
| Prove a contract can replace its code without reading its source | The `update_current_contract_wasm` (`l.6`) and `update_current_contract_executable_ref` (`l.j`) host imports | `crates/wasm/src/host.rs` |
| Know whose signature an admin call needs, with nothing signed | `simulateTransaction` in recording mode returns every authorization a call requires | `crates/graph/src/callers.rs` |
| Count the keys behind an admin | Account signers and the medium threshold, as the Soroban host checks them | `crates/graph/src/account.rs` |
| Say who can freeze funds a protocol holds | Stellar Asset Contracts: the issuer's AUTH_REVOCABLE flag and each balance entry's clawback flag | `crates/graph/src/assets.rs` |
| Catch freezes at the network level | CAP-77 frozen ledger keys (config settings 17 and 19) | `crates/graph/src/freeze.rs` |
| Catch upgrades as they happen | `executable_update` system events | `crates/graph/src/watch.rs` |
| Let a protocol sign its powers on chain | A Soroban registry where each address records its own manifest hash; Lever counts only declarations by addresses that hold a role in the contract | `leverwatch/lever-contracts` |

## How it meets the judging criteria

- **Working product (30): "Does it build, run and do what your README says?"** One command runs the demo from recorded mainnet responses plus three live reads; `lever scan`, `lever activity` and `lever holdings` read mainnet live; the site's quick check works on any contract; a scheduled job republishes all 22 contracts several times a day and anchors each version on testnet, and `verify.mjs` rechecks every version with no keys; the registry is deployed on testnet with its source checked against the deployed hash in CI.
- **Innovation (25): "new for Stellar, or a real twist."** It reads what is deployed, not source code: upgradeability proven from Wasm imports, callers confirmed by mainnet simulation with an outsider control, and each role account's history read back from Horizon, so an upgrade can be matched to the exact code running now (the aggregator's key did this on 23 Nov 2026). It finds upgrades already scheduled and publishes them before they happen, and it tests its own answers against every recent upgrade on mainnet. Holdings are priced by an oracle already on chain, next to who could pause or replace the contract. Issuer and CAP-77 powers are in the same map; manifests are checked against the chain and declared on chain by role holders.
- **Market fit (25): "who is it for, would they use it."** It answers the SDF standards' own requirement ("Users and integrators should be able to see the full set of powers that exist over a protocol") for depositors, integrators and protocols, and covers every contract in StellarExpert's directory, so a user can search the project they are about to use. Every finding comes with what is at stake (about $98M held by the mapped contracts in the 26 Dec 2026 data; prices move) and is kept current: the register, history and holdings refresh with each scheduled run, and the watcher's alerts are published as an Atom feed anyone can subscribe to.
- **Code quality (20): "would another developer trust it."** Separate crates for reads, Wasm and the power graph; golden tests on real mainnet Wasm; an independent validator; tests added for the findings of an internal review; CI with pinned actions.

## The three repositories

| Repo | What it holds |
| --- | --- |
| `leverwatch/lever` (this one) | The engine and the `lever` CLI: scan, check, watch, publish |
| `leverwatch/lever-contracts` | The Soroban registry (testnet `CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ`) and the demo protocol |
| `leverwatch/lever-web` | The site, its published data, the scheduled track record and the verify script |

## How it works

The RPC and Horizon read layer (`crates/rpc`), tested offline against mainnet responses recorded from 20 to 25 Dec 2026 (`fixtures/rpc`), and the Wasm reader (`crates/wasm`) that tells from a contract's imports whether it can replace its own code, and lists the functions its spec declares that look like admin actions (a candidate list by name and signature; the spec does not say whose authorization a function checks). `crates/graph` reads a contract's instance: which code it runs (Wasm hash, Stellar Asset Contract, or a Protocol 28 shared executable owned by another contract) and every value in its storage with the path that reached it, such as `Config.admin`. It also works out who can act for a G account: how many keys must sign a contract call (the account's medium threshold, ed25519 keys only, as the Soroban host checks it) and how many can change its signers (high threshold), or that no set of keys can. When an admin is a contract, it is classified from its code (custom account, timelock, governance, owner-controlled, Stellar Asset Contract, or unknown), its callable functions are listed, and the first four are followed to the accounts they hold power for, with a depth limit; anything that cannot be read stays in the map as unresolved. All of it comes together as a versioned JSON report per contract (code, roles and who holds them, pause switches, dependencies, candidate admin functions, evidence for each claim, and stated limits); `fixtures/reports` holds eight reviewed examples, including Blend's "Fixed v2.1" pool, whose admin is an owner-controlled contract held by a 4 of 7 multisig.

Reports also cover powers outside the protocol: for each Stellar asset contract it depends on, the asset, the issuer's signers, whether the issuer can freeze the protocol's balance (AUTH_REVOCABLE) or claw it back (the clawback flag on that balance entry), and who administers the asset contract, following an admin contract's own roles; plus any CAP-77 network freeze that touches the contract or its role accounts.

For each candidate admin function, Lever asks the network who must authorize it: it builds the call with current storage values (role addresses as candidate callers) and runs it through `simulateTransaction`, which reports every authorization the call needs. Nothing is signed or submitted. A call that fails in simulation leaves its caller unconfirmed rather than guessed.

`lever_graph::activity` reads each role account's operations from Horizon: the newest one it sent, the days in the last 30 on which it sent anything (days, because one batch can hold hundreds of calls), and every contract call in the last 90 days whose function name the same classifier marks as privileged, including the calls inside a batch (a call passed as a contract, a function name and its arguments, as Aquarius's admins send theirs), with the Wasm hash a code call names and the on/off value a switch call sets. That hash is how the site can say an upgrade installed the code running now. Horizon lists only operations the account sent itself, and public Horizon keeps about a year of history; both limits are written into each result.

`lever_graph::census` makes the wide pass: instances in batches, each Wasm once, and only the functions that replace code are simulated. Whether a call replaces code is not decided by its name but by the network's own `executable_update` event in the simulation; a call that only writes a deadline is reported with its wait. `lever_graph::pending` finds upgrades already scheduled (a stored upgrade deadline and the code waiting), and `lever_graph::behind` follows a contract that signs, such as a timelock or a grouped multisig, through its storage and its `get_role_member`, `get_min_delay` and `get_config` getters to the keys. The roles it lists are the ones that contract keeps; only the upgrade signer itself is proven by simulation.

`lever_graph::upgrades` checks those answers against reality: it reads every recent `executable_update` event on mainnet and compares the addresses that authorized each transaction with the signer Lever names.

`lever_graph::value` prices what a contract holds with a SEP-40 oracle read by simulation. The default is the oracle both mapped Blend pools store as `Config.oracle` (code fixed, admin locked), whose `base()` is USD and which prices XLM, USDC and EURC. Lever checks the contract's balance of every token that oracle lists plus every token the contract references; other tokens are not seen, and funds a contract has lent out or placed in another contract are not counted.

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

The demo downloads the contracts' code from mainnet by hash (each checked by SHA-256), then shows: who controls the Soroswap aggregator and a Blend lending pool, three protocols' documented claims checked against the chain, a manifest declared on chain by the admin of Lever's testnet demo protocol, then three live reads: the aggregator as it is now, its admin key's history (including the 23 Nov 2026 upgrade and the Wasm hash it installed), and what Blend's "Fixed v2.1" pool holds, priced by the oracle the pool uses. Steps 1 to 4 replay responses recorded on 20 and 22 Dec 2026, so they give the same answer every run; steps 5 to 7 are live.

## Independent validation

`scripts/validate.py` re-checks every report in `fixtures/reports` without any Lever code: it fetches each contract's Wasm with the Stellar CLI and parses the import section itself, reads instance storage with `stellar contract read` and finds each role at the reported path, recomputes signer thresholds from raw Horizon responses, and compares Lever's host-function table with `env.json` from soroban-env-common 30.0.1. `--self-test` plants errors in a report and fails unless they are caught. Run on 22 Dec 2026: all 8 reports agreed and the self-test caught every planted error. It reads mainnet live, so a later mismatch can also mean the chain changed.

```sh
python3 scripts/validate.py --self-test && python3 scripts/validate.py   # needs Stellar CLI 30+ on PATH
```

## Use

```sh
lever scan <contract-id>              # who can change, pause or drain it (add --json for the report)
lever activity <G-account>            # when a role account last sent a transaction, how often, and its privileged-looking calls (90 days of Horizon history)
lever census --directory <public-directory clone>   # every contract in StellarExpert's directory: can its code be replaced, and by whom
lever upgrades --out check.json      # every code upgrade the RPC still keeps (about 7 days), checked against who Lever names
lever holdings <contract-id>          # what it holds, priced by the on-chain oracle the mapped Blend pools use
lever check manifests/examples/blend.json   # verdict per claim; exits 1 if any claim differs, 3 if none could be checked
lever watch                            # one watcher run over protocols.json; writes watch-out/alerts.json, alerts.atom and a run log runs.json
lever publish                          # reports for protocols.json, manifest checks, keys.json (activity of every role account), values.json (holdings priced by that oracle) and watcher files under public/data/<version>/, pointer written last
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
