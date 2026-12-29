# How Lever works

The method behind each answer, and the code that does it. The short version is in the [README](../README.md#how-it-works).

## In short

It reads each contract from the chain: the Wasm (whether it imports a host function that replaces its own code), instance storage (every address under a role-like name), each role holder's signers and thresholds on Horizon, contracts that hold roles, the assets the contract holds and who can freeze or claw them back, and CAP-77 network freezes.

It then asks the network, through `simulateTransaction`, whose signature each admin function needs; where a function takes its caller as an argument, it tries every role and an outsider, so one role passing is never read as "only this role". A protocol can publish a powers manifest; Lever checks each claim against the chain and lists the powers the manifest leaves out.

## Reading the chain

The RPC and Horizon read layer (`crates/rpc`), tested offline against mainnet responses recorded from 20 to 25 Dec 2026 (`fixtures/rpc`), and the Wasm reader (`crates/wasm`) that tells from a contract's imports whether it can replace its own code, and lists the functions its spec declares that look like admin actions (a candidate list by name and signature; the spec does not say whose authorization a function checks).

`crates/graph` reads a contract's instance: which code it runs (Wasm hash, Stellar Asset Contract, or a Protocol 28 shared executable owned by another contract) and every value in its storage with the path that reached it, such as `Config.admin`. It also works out who can act for a G account: how many keys must sign a contract call (the account's medium threshold, ed25519 keys only, as the Soroban host checks it) and how many can change its signers (high threshold), or that no set of keys can.

When an admin is a contract, it is classified from its code (custom account, timelock, governance, owner-controlled, Stellar Asset Contract, or unknown), its callable functions are listed, and the first four are followed to the accounts they hold power for, with a depth limit; anything that cannot be read stays in the map as unresolved.

All of it comes together as a versioned JSON report per contract (code, roles and who holds them, pause switches, dependencies, candidate admin functions, evidence for each claim, and stated limits); `fixtures/reports` holds eight reviewed examples, including Blend's "Fixed v2.1" pool, whose admin is an owner-controlled contract held by a 4 of 7 multisig.

## Powers outside the protocol

Reports also cover powers outside the protocol: for each Stellar asset contract it depends on, the asset, the issuer's signers, whether the issuer can freeze the protocol's balance (AUTH_REVOCABLE) or claw it back (the clawback flag on that balance entry), and who administers the asset contract, following an admin contract's own roles; plus any CAP-77 network freeze that touches the contract or its role accounts.

## Whose signature each call needs

For each candidate admin function, Lever asks the network who must authorize it: it builds the call with current storage values (role addresses as candidate callers) and runs it through `simulateTransaction`, which reports every authorization the call needs. Nothing is signed or submitted. A call that fails in simulation leaves its caller unconfirmed rather than guessed.

## What the keys have done

`lever_graph::activity` reads each role account's operations from Horizon: the newest one it sent, the days in the last 30 on which it sent anything (days, because one batch can hold hundreds of calls), and every contract call in the last 90 days whose function name the same classifier marks as privileged, including the calls inside a batch (a call passed as a contract, a function name and its arguments, as Aquarius's admins send theirs), with the Wasm hash a code call names and the on/off value a switch call sets. That hash is how the site can say an upgrade installed the code running now. Horizon lists only operations the account sent itself, and public Horizon keeps about a year of history; both limits are written into each result.

## The whole directory

`lever_graph::census` makes the wide pass: instances in batches, each Wasm once, and only the functions that replace code are simulated. Whether a call replaces code is not decided by its name but by the network's own `executable_update` event in the simulation; a call that only writes a deadline is reported with its wait. `lever_graph::pending` finds upgrades already scheduled (a stored upgrade deadline and the code waiting), and `lever_graph::behind` follows a contract that signs, such as a timelock or a grouped multisig, through its storage and its `get_role_member`, `get_min_delay` and `get_config` getters to the keys. The roles it lists are the ones that contract keeps; only the upgrade signer itself is proven by simulation.

In the census, "one signature at once" means an account that needs one signature (its only key, or any one of several) for a call that, simulated on mainnet, replaced the code there and then. On 26 Dec 2026 that was 51 contracts: 39 with a single key and 12 where any one of two or three keys is enough. Two of the 51 had an upgrade already scheduled and ready to apply.

A wait is what the normal upgrade call shows. Whether it holds is tested next.

## Can the wait be skipped?

On 6 Dec 2026 Aquarius's emergency mode skipped a 3-day wait on the five contracts mapped here. `lever_graph::skip` looks for that in every contract with a wait. It runs a whole upgrade in one simulated transaction: a call that might remove the wait, then the first step, then the second. `simulateTransaction` takes one call, so the steps go through a batch contract already on mainnet, `CBZX5A64HWVYXGGXSSWGYZZTUYFNGVKLAESK3XOZDJXYKLOY7MTCFAEV`, which has no owner and cannot replace its code. The code put in place is the code the contract already runs. Nothing is signed or sent.

Two controls run first. The first step alone must succeed, or a later refusal would say nothing about the wait. Both steps with no switch must be refused, because that is the wait doing its job. Then Lever tries every function that takes a true or false, and every one that sets a delay (at zero), up to 60 attempts for each contract. The wait counts as skipped only when the network's own `executable_update` event names that contract.

While an upgrade is waiting, a contract can refuse to schedule another, and that refusal hides who may do it. So for those contracts Lever also calls the waiting one off and schedules again, in one simulated transaction, and reads the signers and the new wait from that. Lever added this on 29 Dec 2026, when 205 Aquarius contracts had an upgrade waiting.

On 29 Dec 2026, of 213 contracts with a wait:

| Result | Contracts | Who has to sign |
| --- | --- | --- |
| Skipped | 205 of Aquarius | the emergency key (1 of 1) and the admin (2 of 3) |
| Skipped | 1 of Normal | one key, which holds both roles |
| Every attempt refused | 5 of Peridot, 2 of Matrixdock | |

"Refused" is not proof that no other way exists. The arguments are current storage values or placeholders, and a wait kept by a separate timelock contract is described with that contract, not tested.

## Checking the answers against real upgrades

`lever_graph::upgrades` checks those answers against reality: it reads every recent `executable_update` event on mainnet and compares the addresses that authorized each transaction with the signer Lever names.

On 26 Dec 2026 it saw 33 upgrades and could check 30. All 30 matched: 8 were signed by the key Lever names, 15 were smart wallets authorizing their own upgrade, and 7 went through the governance contract Lever names. For the other 3 it had no signer to compare. The current list is `upgrade-check.json` in each data version.

## What a contract holds

`lever_graph::value` prices what a contract holds with a SEP-40 oracle read by simulation. The default is the oracle both mapped Blend pools store as `Config.oracle` (code fixed, admin locked), whose `base()` is USD and which prices XLM, USDC and EURC. Lever checks the contract's balance of every token that oracle lists plus every token the contract references; other tokens are not seen, and funds a contract has lent out or placed in another contract are not counted.

## Protocol adapters

Protocol adapters add what code alone cannot show, each with where it was checked. The Blend v2 pool adapter marks who can call each admin function (from `require_auth` in Blend's pool source: `update_status` and `set_reserve` are open to anyone), the 7-day queue on reserve changes, the fixed oracle, the pool status, and the asset powers over every reserve the pool holds.

## Powers manifests

A protocol can publish a powers manifest: the machine-readable form of the privileged roles and upgrade paths SDF's DeFi security standards ask protocols to disclose. `lever_graph::manifest::check` gives each claim a verdict (matches, differs, cannot check) and lists powers seen on chain that the manifest does not mention. `manifests/examples` has four manifests drafted from Blend, Soroswap, DeFindex and Aquarius public docs, each claim with its quote and URL; none was written or approved by those protocols.

A protocol can also declare its manifest on chain: the Lever registry (`leverwatch/lever-contracts`, testnet `CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ`) records the manifest's SHA-256 under the declaring address. `lever check` looks up declarations only from addresses that hold a role in the contract, and says whether the declared hash matches the file being checked, so a declaration by anyone else carries no weight. `manifests/demo-protocol.json` is declared this way by the admin of Lever's own testnet demo protocol (transaction `8fb176f408a5a39d9b90dcf054ff37c4d36d29a6689351756f8de2b76d7d87d8`); no mainnet protocol has declared one yet.

## Watching for changes

`lever_graph::watch` watches contracts two ways: `executable_update` system events (emitted whenever a contract replaces its code; RPC keeps about 7 days of them) and a snapshot diff of each contract's code, role addresses and switches, which also catches changes made while nothing was watching. Alerts come out as JSON and as an Atom feed. A contract that cannot be read keeps its last snapshot and raises an "unreadable" alert instead of being forgotten.

## Tests on mainnet code

Mainnet Wasm used by the golden tests is not stored here (it belongs to its authors). `fixtures/wasm/SOURCES.tsv` lists each contract and Wasm SHA-256; `cargo run -p lever-wasm --example record_wasm` fetches them by hash, then `cargo test -- --ignored` runs those tests.
