# Release check

`lever compare` answers one question before new code goes live: **what could this build do that the running code cannot?** It reads the compiled code of both, so it needs no source.

## Try it now

This repository has a build that must be stopped: its `upgrade` asks nobody for a signature. Compare it with our demo protocol on testnet:

```sh
git clone https://github.com/leverwatch/lever && cd lever
docker build -t lever .
docker run --rm --entrypoint lever lever compare CDEFOOEGJMAV5XWDHXKSLEYQJXWORA3TI7VGKGCIBQZPWNNX4PRQQE3Z fixtures/wasm/upg/upg-v1.wasm --network testnet
```

It exits 1 and prints, among other lines:

```text
New powers:
  NEW POWER  upgrade(h: BytesN<32>) could ask for a signature before; the new build never does  [upgrade:unsigned]
Who can replace the running code:
  upgrade(wasm_hash: BytesN<32>): authorization from GCEBXLS4CRVLYDVLBRQKPQUXJWC3YV6CM45C2TF22IK5RT6NHMKIXNPE (Config.admin) (simulated at ledger 6475645)
Result: 1 new power to look at. Accept one with --allow and the ID in brackets.
```

The GitHub Action [runs on the same build](https://github.com/leverwatch/lever/actions/workflows/release-check.yml). GitHub shows the logs only when you are signed in.

## For a team, before a release

```sh
lever compare <contract-id> target/wasm32v1-none/release/my_contract.wasm
```

In GitHub Actions, after the step that builds the contract:

```yaml
- uses: leverwatch/lever@main   # better: pin a commit
  with:
    contract: C...
    wasm: target/wasm32v1-none/release/my_contract.wasm
    allow: set_fee              # findings you have looked at and accept
```

The first step builds Lever from source, which takes a few minutes. No key is needed, and nothing is sent to the network but reads. This repository runs [the action on its own demo protocol](../.github/workflows/release-check.yml), including a build it must stop.

It exits 0 when no new power is found, 1 when there is one you have not accepted, and 2 when it could not run.

## For anyone, on an upgrade already scheduled

```sh
lever compare <contract-id> --scheduled
```

Some contracts store the hash of the code that is waiting. Lever fetches that code from the ledger and compares it in the same way. On 27 Dec 2026 it did this for a router labelled Aquarius, [`CA7RQDMM…`](https://leverwatch.pages.dev/directory.html?q=aqua). Its waiting code adds one power: it can publish code that other contracts run, the shared code of Protocol 28. The waiting code of that deployment's fee collector adds none.

## What stops a release

| Finding | Accept it with |
| --- | --- |
| The contract could never be replaced, and now can | `replace-code` |
| A function that can now replace the code, whatever its name | the function's name |
| A function that looks like an admin action, and was not there or did nothing before | the function's name |
| A function that could ask for a signature, and now never does | `name:unsigned` |
| A function that newly changes data or calls other contracts, and never asks for a signature | `name:unsigned` |
| The contract can now deploy contracts, upload code, or publish shared code | `deploy-contracts`, `upload-code`, `publish-code` |

Accepting `upgrade` does not accept an `upgrade` that anyone can call: that one is `upgrade:unsigned`.

Functions removed, switched off or given new arguments are listed but do not stop a release. It also prints who must sign to replace the running code, and says so when different code is already scheduled.

## How it works

From each exported function, Lever follows every call to the host functions it can reach (`crates/wasm/src/compare.rs`). An indirect call counts as reaching every function in the module's tables, so "never asks for a signature" holds for the contract's own code. A function that cannot write data, change code or call another contract is not counted as a power: it can only read or fail.

We ran it on the 23 mainnet upgrades of the 7 days to 27 Dec 2026, listed in [that day's upgrade check](https://leverwatch.pages.dev/data/20261227T132310Z/upgrade-check.json). They are 12 different code changes. 7 added no power. The other 5 were stopped for functions or powers the old code did not have.

## What it does not see

- **When** a check runs. A signature check moved behind a condition, or asked of a different address, looks the same.
- A check made by another contract that the function calls. The finding says "itself" for that reason.
- An admin action under an unusual name. If it asks for a signature, it is listed as an ordinary new function.
- Bugs. It is not a review of the code.
