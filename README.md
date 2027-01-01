# Lever

**Who can drain the Stellar contract holding your money? See the keys. Stop the payment. Get out in time.**

[![A real swap is checked on the live site. It can run 17 contracts, and one key can replace the code of the contract it calls, at once](docs/images/check-swap.gif)](https://leverwatch.pages.dev/sign.html#try=1)

*The live site checking a real swap, filmed on 1 Jan 2027. The swap is from 26 Dec. Press the picture to run the same check now.*

**[See a real swap checked, live](https://leverwatch.pages.dev/sign.html#try=1)** · **[Demo video, 2 minutes](https://www.youtube.com/watch?v=HNnNRJXty5k)** · **[Try it now](#try-it-now-3-steps-about-4-minutes)** · **[Judges: start here](#judges-start-here)**

[Live site](https://leverwatch.pages.dev/) · [Get out in time: run the test](https://leverwatch.pages.dev/#exit) · [What the waiting code will pay](https://leverwatch.pages.dev/forecast.html) · [Upgrades named before they happened](https://leverwatch.pages.dev/early.html) · [Search 470 contracts](https://leverwatch.pages.dev/directory.html) · [Verify it yourself](#check-our-work) · [How it works](docs/how-it-works.md)

[![ci](https://github.com/leverwatch/lever/actions/workflows/ci.yml/badge.svg)](https://github.com/leverwatch/lever/actions/workflows/ci.yml) Built for Stellar Hacks: Full Orbit.

**It has moved real money on mainnet.** On 31 Dec 2026, Lever took [19.76 XLM and 2.14 USDC](https://stellar.expert/explorer/public/tx/99503e6f5439c8cb30f700d4ee18de2d1746f73d351adf2e1be927747c4aaa5e) of our own out of a real Aquarius pool, 22 hours before that pool's new code could go live. Aquarius scheduled that code, not us. [Every step](#used-on-mainnet-with-real-money).

## The problem

A swap looks like one step. This real one can run 17 contracts, and one key can replace the code of the contract it calls, at once. New code can take the money a contract holds, and it is hard to see who has that power before you sign. On other chains, stolen upgrade keys have already cost users [about $58M in two attacks](#why-it-matters).

## Try it now: 3 steps, about 4 minutes

No wallet, no account, nothing to install.

1. **See who can change a real swap.** Open [this swap](https://leverwatch.pages.dev/sign.html#try=1). The check runs by itself. Look for **Soroswap aggregator v3**: one key can replace its code at once.

Then two tests you start with one press. Your browser runs each one on Stellar testnet, with test accounts it makes:

2. **Stop a payment**, about a minute. Press **Run this test now** under [Lever Guard](https://leverwatch.pages.dev/#guard). The contract is changed after the payment is approved, and the guard refuses it.
3. **Get out in time**, about a minute and a half. Press **Run this test now** under [Lever Exit](https://leverwatch.pages.dev/#exit). Bad new code is scheduled: one person gets out, the other loses everything.

## What Lever does

Lever is a website for anyone with money in Stellar apps, an npm package for wallets, and two contracts that act when code changes.

- **See the keys.** Paste a transaction or an address. Lever shows who can replace each contract's code, and the most your signature can cost you. For the 22 contracts it maps in full, it also shows who can pause them. *Live on mainnet, no wallet needed.*
- **Stop the payment.** If the code or the fee changes after you approve a payment, [Lever's guard](#stop-a-payment-if-the-contract-changes) refuses it. *On testnet, and used once on mainnet.*
- **Get out in time.** Sign your withdrawal in advance. If new code is scheduled, [anyone can send it for you](#get-out-before-the-new-code-arrives) while the old code still runs. *On testnet, and [used once on mainnet](#used-on-mainnet-with-real-money).*

## What Lever found on mainnet

- **New code is ready for 205 Aquarius contracts and can go live at any time.** The wait ended on 1 Jan 2027, 08:34 UTC. At 13:44 UTC none had switched ([live count](https://leverwatch.pages.dev/forecast.html)). Their 2-of-3 admin scheduled it on 29 Dec, in 15 transactions ([one with 32 contracts](https://stellarchain.io/transactions/9d81c21a92a21f2dc9b846c90157bce93f4118d4dd3fba6d58f6ed8a36a056fb)). Lever's watcher published it about an hour later. The admin can still call it off. Lever's [forecast](#know-what-the-new-code-pays-before-it-goes-live) is that it pays the same, and [this page](https://leverwatch.pages.dev/forecast.html) shows it for each pool.
- **Lever named two upgrades before they happened.** Each time it recorded on Stellar which contract a newly uploaded code was for. [One contract switched to it 11 seconds later](https://stellar.expert/explorer/public/tx/2ff701c4a174e58b46a8548302c943703899af862485d36b28a7986cc6b9a95a), on 31 Dec. [The other switched 26 seconds later](https://stellar.expert/explorer/public/tx/49f9cdf42436a750beaba826645ecd713ab7c91036fccc7c3f9544fff055d667), on 1 Jan. Neither is ours. [The times, and the limits](#spot-new-code-before-the-switch).
- **One signature can replace the code of 51 contracts at once, across 24 projects.** Lever checked all 470 contracts in StellarExpert's public directory. [Search them](https://leverwatch.pages.dev/directory.html).
- **At least one of those keys has been used.** On 23 Nov 2026 a single key replaced the code of the Soroswap aggregator v3. That code is what runs today. [See the transaction](https://stellarchain.io/transactions/a63e8e58a88623b4a22a0a4cab19c1514ebcc0d28702f04e384bc615e634ad33).
- **A safety wait can often be skipped.** 213 of the 470 contracts make an upgrade wait, most for 3 days. In simulation, Lever got past that wait on 206 of them. 205 are Aquarius contracts, where it takes the emergency key and the 2-of-3 admin. The other, from Normal, takes a single key.
- **It has really happened.** On 6 Dec 2026 one Aquarius key switched on emergency mode, and the 2-of-3 admin then replaced the code of all 5 Aquarius contracts Lever maps, with no wait. [See the router's upgrade](https://stellarchain.io/transactions/a1d7c2ad2989b0ddfe48b999524d3127fcdab178027af161b1a4d4f38b7e913a).

These powers are not proof of bad intent: teams use them to fix bugs. The point is that you can now see them before your money moves. Counts are from 26 Dec 2026, the waits from 29 Dec; the live site shows the latest complete reading.

## How each part works

### Stop a payment if the contract changes

**A report about a contract goes out of date the moment the contract changes. Lever turns the report into a rule the chain enforces.**

On Stellar you can approve a call and let a relayer, a wallet's backend or an agent send it later. Your approval names the contract, not its code or its settings. So on testnet we approved the same 100 XLM payment twice, let the contract's admin change it, then sent both:

| What the admin changed | The plain approval | Through Lever's guard |
| --- | --- | --- |
| The fee, from 1% to 90% | **Goes through.** The shop gets 10 XLM, the admin 90 ([transaction](https://stellar.expert/explorer/testnet/tx/3aec7ed1a817a5967ed48f82e6056bc5e2501209c492d5e6eb193ef13540449b)) | **Refused.** The user loses nothing ([transaction](https://stellar.expert/explorer/testnet/tx/be2d1d0a41238517cc1dab92c8feb6edcabbea99292fbb77ed4111553063da38)) |
| The code | **Goes through.** The shop gets 10 XLM, the admin 90 ([transaction](https://stellar.expert/explorer/testnet/tx/bb813305b4a6d07edb9087cbed83841f1ea8484a5aedb27d4e427e9da054a630)) | **Refused.** The user loses nothing ([transaction](https://stellar.expert/explorer/testnet/tx/430a5c88300416f0f60c3c26d5b59d82b0221435a818b8f91db347ffe0276836)) |

This is about approvals that someone else sends later. A transaction you fully prepared yourself already fails if the code changes, but not if a fee does.

**Try it:** press "Run this test now" on [the home page](https://leverwatch.pages.dev/#guard). Your browser sends these payments itself, with test accounts it makes. No wallet needed.

The check and the guard work together. [Check](https://leverwatch.pages.dev/sign.html) finds who could change each contract in your transaction, then "Make the pins" lists the code and settings to hold each one to: those are its pins. You sign the call together with those pins, and nobody can remove them later. [How it works and its limits](https://github.com/leverwatch/lever-contracts#guard).

### Get out before the new code arrives

Some pools make new code wait, often three days, so that people can leave first. That helps only the people who notice. With Lever Exit you sign your withdrawal in advance and leave it on chain. Once new code is waiting, **anyone can send it for you**. The money goes to you, and whoever sends it earns the small tip you chose.

On testnet, two people saved 1,000 XLM each in the same pool, and its admin scheduled code that keeps every withdrawal:

| | What happened | Got back |
| --- | --- | --- |
| **Signed an exit order** | One of three watchers saw the waiting code and a stranger sent the order in time ([transaction](https://stellar.expert/explorer/testnet/tx/945d932def68d721646531195a44793901e8a0927d89121fb6efc7760be5e472)) | **1,000 XLM**, less a 0.5 XLM tip |
| **Signed nothing** | Withdrew after the new code went live ([transaction](https://stellar.expert/explorer/testnet/tx/84e1b1d35ac7c09b1c868eca0ff1142aa17465f742b9f4a0909bb38f4c069cac)) | **0.** The admin got it all |

**Try it:** press "Run this test now" under Lever Exit on [the home page](https://leverwatch.pages.dev/#exit). It helps only if the new code has to wait, and if a watcher you named reports it in time. We run the first three watchers ourselves, on Cloudflare, GitHub and Render. [How it works and its limits](https://github.com/leverwatch/lever-contracts#exit).

### Used on mainnet with real money

On 31 Dec 2026 we used both contracts on Stellar mainnet, with about $4 of our own, on an Aquarius pool we do not control. It was one of the 205 contracts with new code waiting.

1. [Swapped 20 XLM for USDC through the guard](https://stellar.expert/explorer/public/tx/1c2bfd2715556c15c28404edbf5fd6ba3cae5485bb85cf259bf6f88d3cacc3a7), held to the pool's code and fee.
2. [Put 19.78 XLM and 2.14 USDC in the pool](https://stellar.expert/explorer/public/tx/970bb264f78532718f3516fdc958971567775ed0a433b1c3ba73c3c8ff0d3689), and [left an exit order on chain](https://stellar.expert/explorer/public/tx/9341493ff6e21e1f68ad36fa7f12177bf7a5cc71951ed481fad50b5df9dc9f52). Asked to send it at once, the exit refused: no alarm yet.
3. [Our watcher reported Aquarius's waiting code](https://stellar.expert/explorer/public/tx/cbcbbe2cf10ddcdabddaff446f1563af5db51a51e325d1a363f718b881a91a50).
4. [Another account sent the order](https://stellar.expert/explorer/public/tx/99503e6f5439c8cb30f700d4ee18de2d1746f73d351adf2e1be927747c4aaa5e). **The money came back: 19.76 XLM and 2.14 USDC, less a 0.5 XLM tip,** 22 hours before the new code could go live.

This proves the contracts work on a real protocol, against an upgrade someone else scheduled. It is not a rescue and not a customer: all three accounts are ours, and we expect the new code to [pay the same](#know-what-the-new-code-pays-before-it-goes-live). The contracts have had no outside audit. [Every step, and a command that checks it without a key](https://github.com/leverwatch/lever-contracts#on-mainnet).

### Know what the new code pays before it goes live

Lever puts the waiting Aquarius code in place on a copy of mainnet, and asks every pool the same questions before and after. On 30 Dec 2026:

- **It installs on all 205 contracts**, and all 160 pools that hold money quote the same amounts with it. 10 XLM gave 1.0982175 USDC, before and after.
- **19 real depositors' withdrawals pay the same too** (the number changes as people deposit and leave). On the copy, Lever Exit got each of them out of the real pool's code before the upgrade.

So for these payments, this upgrade looks harmless. We recorded that [on Stellar](https://stellar.expert/explorer/testnet/tx/73bf1b6edcd6bd90df028f21510560dd988b6d80cceb151641085c1910380f3f) more than two days before the code could go live. Lever refreshes the forecast until then, and puts the real numbers beside it afterwards, misses included.

**Try it:** open [the forecast](https://leverwatch.pages.dev/forecast.html), or check it with no keys: `node scripts/forecast.mjs` in [lever-web](https://github.com/leverwatch/lever-web#the-forecast). It covers these swaps and withdrawals, not everything the new code can do. [How it works and its limits](https://github.com/leverwatch/lever-contracts#forecast).

### Spot new code before the switch

**Twice now, Lever has named an upgrade on Stellar mainnet before it happened.** Neither contract is ours. This is the first:

| 31 Dec 2026, UTC | What happened |
| --- | --- |
| 13:57:13 | Someone [uploads new code](https://stellar.expert/explorer/public/tx/b956d7cd53bd78cb89abec1713f3c9c876b3af0c4943471d0c3183a2d2970bbc) to mainnet. The upload does not say which contract it is for |
| 13:57:22 | Lever names the contract and [records it on Stellar testnet](https://stellar.expert/explorer/testnet/tx/a41cd780476c0d59d8c9ac1006f3a4157c92245feb3ca0ac3e06806793ec7c94) |
| 13:57:33 | That same contract [switches to that same code](https://stellar.expert/explorer/public/tx/2ff701c4a174e58b46a8548302c943703899af862485d36b28a7986cc6b9a95a) on mainnet |

**It happened again on 1 Jan, with another contract and another uploader.** It is an NFT collection named Stellar PFP: [code uploaded at 14:02:09](https://stellar.expert/explorer/public/tx/a68c161fdbf81e5eadc427d52276bbed50be8ccaf5293c0435618089c3cc2e36), [named by Lever at 14:02:18](https://stellar.expert/explorer/testnet/tx/ab2c5fc1577c647bbf67b4e066907468d7421466b87a372e3e7db72b709b0b46), [switched at 14:02:44](https://stellar.expert/explorer/public/tx/49f9cdf42436a750beaba826645ecd713ab7c91036fccc7c3f9544fff055d667). That is 26 seconds before.

Between 30 Dec, 02:04 UTC, when Lever began watching, and 1 Jan, 14:32 UTC, two upgrades on mainnet went live and stayed. Lever named both before they happened. Two other contracts changed code and put the old code back inside the same transaction.

This matters because most contracts can switch code with no wait and no notice. But on Stellar the new code has to be uploaded first. So Lever reads every upload on mainnet, works out which contract it is for, and records that before the switch. Then it runs calls people really made to that contract on a copy of mainnet, with the old and the new code, and shows what differs.

**How often is it right?** Live so far: 6 calls, 2 right, 0 wrong, 4 with no switch yet. Before that we tried the rule on the 21 new codes that went live in the week to 30 Dec: it named the right contract for 14, a wrong one for 1, and none for 6.

**Its limits.** The notice was 11 and 26 seconds: enough to prove the match, not enough for a person to act on. What each change does, Lever worked out only after the switch. For the first, of 10 read-only calls, 9 answer the same and `config` gains a sixth value, which is what the live contract then answered. For the second, all 4 answer the same. It could not replay the real calls people had made, 9 and 3. One of the 4 waiting calls will never come true: it named a contract that cannot replace its code, before we fixed the rule. Both contracts had also changed their code in the days before, which made them easier to match. Someone who switches faster can still beat it.

**Try it:** [every call is on one page](https://leverwatch.pages.dev/early.html), right or wrong. Or check them with no keys, in [lever-web](https://github.com/leverwatch/lever-web): `node scripts/early.mjs`, and `node scripts/early-past.mjs` for the earlier week.

## Why it matters

Stolen upgrade keys have already cost users on other chains:

| What happened | Signatures needed | Lost |
| --- | --- | --- |
| **Ankr, Dec 2022.** An attacker got the developer key and [altered the token's contract](https://ankr.com/blog/the-abnbc-token-report). Ankr's own report blames, in part, ["a single point of failure in our developer key"](https://www.ankr.com/blog/after-action-report-our-findings-from-abnbc-token-exploit/). | 1 | about $5M |
| **Radiant Capital, Oct 2024.** The attacker took control of the contract that manages its pools and [upgraded them to a malicious version](https://www.halborn.com/blog/post/explained-the-radiant-capital-hack-october-2024). | 3 of 11 | about $53M |

Neither contract was on Stellar, but the same kind of power exists here, and it is hard to see. The Stellar Development Foundation's own standards say: "Users and integrators should be able to see the full set of powers that exist over a protocol" ([source](https://stellar.org/blog/ecosystem/stellar-defi-security-standards-and-best-practices)).

Today you mostly have the protocol's own docs. The Soroswap docs we read never say the aggregator's code can be replaced. The Aquarius docs we read never say who can replace the router's code, or how long an upgrade waits.

## Judges: start here

**Short on time?** Do the three steps in [Try it now](#try-it-now-3-steps-about-4-minutes), about 4 minutes for all three. Reading the code? [Start with these seven files](#read-the-code-in-this-order).

Everything else, one row each:

| Do this | What you will see | Time | You need |
| --- | --- | --- | --- |
| Watch the [demo video](https://www.youtube.com/watch?v=HNnNRJXty5k) | A swap and a wallet checked, the forecast, the upgrade Lever named before it happened, money leaving an Aquarius pool on mainnet, and the guard refusing a payment on testnet (AI-generated voice, captions on screen) | 2 minutes | nothing |
| [Open a real swap, and the check runs by itself](https://leverwatch.pages.dev/sign.html#try=1) | The most that can leave the account (10 XLM), all 17 contracts the swap can run, and who can change each one, or that it is not confirmed. This swap is from 26 Dec and its account has dropped USDC since, so the page can't also try the new code on it | 1 minute | nothing |
| Open [a swap with new code waiting](https://leverwatch.pages.dev/sign.html#try=3) | What 1 XLM buys today, and what it would buy with the scheduled code of 2 contracts. They belong to a second deployment labelled Aquarius, not to the 205 above, and their code has been ready since 26 Dec. If that upgrade has landed or been called off since, the page shows no such box | 1 minute | nothing |
| Open [Wallet](https://leverwatch.pages.dev/wallet.html) and press **A wallet that swaps**, or paste your own Stellar address | Every contract its last 200 transactions ran, who can change each one, which waits can be skipped, and what changed since an earlier reading | 1 minute | nothing |
| Open [Signers](https://leverwatch.pages.dev/signer.html) and press **See them** on the first row | Every contract one signer has a part in changing, and whether it needs anyone else | 1 minute | nothing |
| Open the [home page](https://leverwatch.pages.dev/). Under the address box, press **AllBridge**, **An Aquarius pool** or **Blend's pool factory**. Or paste any contract address and press **Check it** | Three different answers: replaceable at once by one key, new code scheduled (or normally after 3 days, when none is waiting), and never | 1 minute | nothing |
| Search a project in the [Directory](https://leverwatch.pages.dev/directory.html) | Who must sign to replace its code, any wait, and upgrades already scheduled | 1 minute | nothing |
| Open the [Soroswap aggregator v3 report](https://leverwatch.pages.dev/contract.html?id=CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4) | The path down to one key, with the evidence for each step | 1 minute | nothing |
| Press **Run this test now** on the [home page](https://leverwatch.pages.dev/#guard), under Lever Guard | Your browser sends an approved payment on testnet after the contract's fee is raised, and after its code is replaced. The guard refuses both | 1 minute | nothing |
| Press **Run this test now** on the [home page](https://leverwatch.pages.dev/#exit), under Lever Exit | Two people in the same pool on testnet. Bad new code is scheduled: the one who signed in advance gets out, the other loses everything | 1.5 minutes | nothing |
| Open [the exit on mainnet](https://stellar.expert/explorer/public/tx/99503e6f5439c8cb30f700d4ee18de2d1746f73d351adf2e1be927747c4aaa5e) | 19.76 XLM and 2.14 USDC leaving a real Aquarius pool through Lever Exit, sent by a different account from the owner's | 1 minute | nothing |
| Open the [forecast](https://leverwatch.pages.dev/forecast.html) | What the code waiting for 205 Aquarius contracts will pay, recorded on Stellar before it goes live, then the real numbers beside it | 1 minute | nothing |
| Open the [early calls](https://leverwatch.pages.dev/early.html) | Two real mainnet upgrades that Lever named 11 and 26 seconds before they happened, and every other call, right or wrong, each recorded on Stellar | 1 minute | nothing |
| [Download `lever`](#how-to-run) and run its demo, on Linux, Windows or a Mac | The engine, on recorded and live mainnet data | 1 minute | a terminal |
| Or build it yourself: `docker build -t lever . && docker run --rm lever` here | The same demo, built from this source | 4 to 7 minutes | Docker |

## Who it is for

Two groups come first. **People with money in Stellar apps** cannot easily see who controls the contracts they rely on. **Wallets** can show them at the moment they sign, so nobody has to paste anything. The others below use the same answers.

| Who | When they use it | What Lever tells them | Try it |
| --- | --- | --- | --- |
| **Someone about to swap or deposit** | Before they sign | The most the signature can cost, every contract the transaction can run, and who can change each one | [Open Check](https://leverwatch.pages.dev/sign.html) and press **A real swap** |
| **Anyone who already uses Stellar apps** | When they want to know what they rely on, and each time they come back | Every contract their latest transactions ran, who can change each one, and what changed since their last visit. No wallet connection | [Open Wallet](https://leverwatch.pages.dev/wallet.html) and paste your address, or press **A wallet that swaps** |
| **Wallets and apps** | On each transaction | The check (with Lever's published data, it also names who must sign), what new code still waiting would do to the call, and the guard's list, on npm as [`lever-check`](https://www.npmjs.com/package/lever-check), with no outside dependencies | `npm install lever-check`, then [copy the code](https://github.com/leverwatch/lever-web#check-before-you-sign-in-your-own-wallet-or-app) |
| **Relayers, passkey wallets and agents** | When they send a call the user approved earlier | Whether the code and settings are still what the user checked. If not, the guard contract refuses the call | [Run the test](https://leverwatch.pages.dev/#guard) |
| **Anyone with savings in a pool** | Once, when they deposit | Nothing to watch: a withdrawal signed in advance can be sent for them when new code is waiting (testnet) | [Run the test](https://leverwatch.pages.dev/#exit) |
| **Aggregators, vaults and lending markets** | Before they route money through a contract, and after | How many keys control it, plus a [feed](https://leverwatch.pages.dev/alerts.html) of upgrades and changes | [Check AllBridge's contract](https://leverwatch.pages.dev/?check=CAWGFKEL4XSE7JHVZLFIXSDVK7HNI57VFU4OPVRV7NHECRXCZ3ZNDNTR), or [search for yours](https://leverwatch.pages.dev/directory.html) |
| **Protocol teams** | Before they release new code | What the new build can do that the running code cannot, as [a command and a GitHub Action](docs/release-check.md) that stops the release | [Watch it stop an unsafe build](docs/release-check.md#try-it-now) |
| **Protocols** | When they publish their admin powers | Each claim checked against the chain, and the powers they left out | [See the checked examples](https://leverwatch.pages.dev/manifests.html) |

Security scanners read source code before launch and look for bugs. Lever reads what is already running, even when its source is not public, and answers a different question: who can change it today?

Checking one address is not enough either. The swap above runs 17 contracts. Lever checks all of them, follows each admin through multisigs and timelocks to real keys, and compares its answers with upgrades that really happened.

## What it has done so far

Since 22 Dec 2026:

| Done | Result | Proof |
| --- | --- | --- |
| Checked every contract in StellarExpert's directory | 470 contracts, 57 projects. 287 can have their code replaced, and Lever names who must sign for more than 280 | [Directory](https://leverwatch.pages.dev/directory.html) |
| Tested its answers against real upgrades | On 26 Dec: 33 mainnet upgrades in the 7 days before. Lever could check 30, and all 30 matched: 8 signed by the key it names, 7 through the contract it names, and 15 smart wallets upgrading themselves ([how](docs/how-it-works.md#checking-the-answers-against-real-upgrades)) | [Data of 26 Dec](https://leverwatch.pages.dev/data/20261226T203605Z/upgrade-check.json), [today's check](https://leverwatch.pages.dev/alerts.html) |
| Tried to skip every wait | 213 contracts with a wait, on 29 Dec. 206 were skipped in simulation. The other 7 refused every attempt, which does not prove no other way exists ([how](docs/how-it-works.md#can-the-wait-be-skipped)) | [Directory](https://leverwatch.pages.dev/directory.html), or run `lever scan CASIVPOHIUDNW2Q6H4EFJXUB6FCB3CYNFIQCISRCS6DTQY3RENHJEILH`, a contract from Normal. A scan of an Aquarius contract no longer shows this, because that wait ended on 1 Jan |
| Tested "the most you can lose" against real transactions | 801 mainnet transactions from the 7 days before 28 Dec. None let out more than Lever's limit | [How, and the script](https://github.com/leverwatch/lever-web#the-most-a-signature-can-cost) |
| Found new code already scheduled | On 23 Dec one key scheduled new code for 97 contracts of a second deployment labelled Aquarius, one that its docs do not list. 2 of the 97 are in the Directory. Those 2 still had the new code waiting on 1 Jan, 12:16 UTC, and this key has often reverted earlier schedules | The 4 mainnet transactions, by number of contracts: [32](https://stellarchain.io/transactions/3557a991bd1a6da350e9ab837a9791342574b0e74ad1d20aa0cd68911b847e11), [32](https://stellarchain.io/transactions/49aa7dc3bb9492307185cc7746c8eec8f5ada26671f556edf7eaf40ed8747df0), [32](https://stellarchain.io/transactions/ef7b7c00a668b365e4be7630f9d159c994d40b6dcc977f9df74c378fe74e679f), [1](https://stellarchain.io/transactions/1391e150e1aa5d24687b8639b3bb12080fd256d00de34bb84db914daaf9234eb). [The 2 in the Directory](https://leverwatch.pages.dev/directory.html?q=aqua), [record of 26 Dec](https://stellar.expert/explorer/testnet/tx/056d55c335f0a15c2d6848f98db014a932b3232080774c6509f65fe9463f254a) |
| Mapped 22 contracts in full | Blend, Soroswap, Aquarius, DeFindex and FxDAO: roles, keys, pause switches and about $98M held on 26 Dec | [Register](https://leverwatch.pages.dev/) |
| Kept a public record | More than 50 data versions, several added each day, each with its fingerprint recorded on Stellar testnet | [First record](https://stellar.expert/explorer/testnet/tx/a08b2afbf4cc18fdcd756aa2df8340ac0a785a9a8961474ee0506d980eb718e4), [all of them](https://leverwatch.pages.dev/data/anchors.json) |

A scheduled job refreshes the data several times a day. GitHub has started it every 4 to 9 hours. On 29 Dec 2026 its watcher caught its first change in the mapped contracts: new code scheduled for all 5 Aquarius ones ([Alerts](https://leverwatch.pages.dev/alerts.html)).

## How it works

![A contract or a transaction goes in. Lever reads the code, simulates the upgrade, follows the signer and reads the history. An answer with its evidence comes out, and its fingerprint is recorded on Stellar testnet.](docs/images/how-it-works.svg)

1. **Read the code that is running.** A contract can replace itself only if its compiled code asks the network for that power, so no source is needed.
2. **Ask the network who must sign.** Lever simulates the upgrade on mainnet. Nothing is signed or sent. It counts as an upgrade only when the network's own upgrade event appears.
3. **Follow the signer to real keys.** Through a timelock or multisig, to its wait, its signers and any role that can skip the wait.
4. **Try to skip the wait.** Lever runs the whole upgrade in one simulated transaction, with each switch or delay setting that might remove the wait. If the code is replaced, the wait can be skipped, and the network names who has to sign.
5. **Read what those keys have done.** The last 90 days of admin calls. Each code or control change on a mapped contract links to its transaction.

The same reading works on code that is not live yet. `lever compare` shows what a new build, or an upgrade already scheduled, could do that the running code cannot. On 27 Dec 2026 it showed that the code waiting for one Aquarius-labelled router adds the power to publish code that other contracts run ([how](docs/release-check.md)). And when your transaction runs a contract with new code waiting, the Check page puts that code in place in a simulation, makes your call, and shows what you would get then beside what you get now ([how](https://github.com/leverwatch/lever-web#your-call-under-the-waiting-code)).

The full method, with the source file for each part, is in [docs/how-it-works.md](docs/how-it-works.md).

## What it uses from Stellar

Two of the powers Lever looks for did not exist before 2026: validators can now freeze a contract's data (Protocol 26), and one update can now change a whole fleet of contracts (Protocol 28). Both help teams, and both are new things a user should be able to see.

| Need | Stellar feature | Where in the code |
| --- | --- | --- |
| Prove a contract can replace its code without reading its source | The `update_current_contract_wasm` (`l.6`) and `update_current_contract_executable_ref` (`l.j`) host imports, the second **new in 2026 with Protocol 28** | `crates/wasm/src/host.rs` |
| Know whose signature an admin call needs, with nothing signed | `simulateTransaction` in recording mode returns every authorization a call requires | `crates/graph/src/callers.rs` |
| Count the keys behind an admin | Account signers and the medium threshold, as the Soroban host checks them | `crates/graph/src/account.rs` |
| Say who can freeze funds a protocol holds | Stellar Asset Contracts: the issuer's AUTH_REVOCABLE flag and each balance entry's clawback flag | `crates/graph/src/assets.rs` |
| Catch freezes at the network level | CAP-77 frozen ledger keys (config settings 17 and 19), **new in 2026 with Protocol 26** | `crates/graph/src/freeze.rs` |
| Catch upgrades as they happen | `executable_update` system events | `crates/graph/src/watch.rs` |
| Refuse a call when a contract's code or settings changed | A contract can read the code hash another contract runs now, and ask it for a setting such as its fee. A signed approval covers the whole call, pins included | [lever-contracts](https://github.com/leverwatch/lever-contracts/blob/main/contracts/guard/src/lib.rs) |
| Send a withdrawal its owner signed in advance | The owner's authorization covers the order and not the sender, so anyone can send it, and the sender is paid in the same transaction | [lever-contracts](https://github.com/leverwatch/lever-contracts/blob/main/contracts/exit/src/lib.rs) |
| Let a protocol sign its powers on chain | A Soroban registry where each address records the hash of its own list of powers (a manifest); Lever counts only declarations by addresses that hold a role in the contract | [lever-contracts](https://github.com/leverwatch/lever-contracts) |

## How it meets the judging criteria

| Scored | Where to look |
| --- | --- |
| **Working product (30):** "Does it build, run and do what your README says?" | The live site needs no wallet. The engine is a [ready-made download](#how-to-run) for Linux, Mac and Windows, or one Docker command. GitHub runs its demo on every push. A keyless script [rechecks every published version](#check-our-work). The registry, the guard and the exit are live on testnet, and CI checks their source against the deployed code. The guard and the exit have also [moved real money on mainnet](#used-on-mainnet-with-real-money). |
| **Innovation (25):** "Is this new for Stellar, or a real twist on a known idea?" | **It acts on what it finds.** [The guard](#stop-a-payment-if-the-contract-changes) refuses a payment if a contract changed after you approved it. [The exit](#get-out-before-the-new-code-arrives) pays a stranger to send your withdrawal while new code is still waiting. [On mainnet](#used-on-mainnet-with-real-money), it took our own money out of a real Aquarius pool before that pool's scheduled code could go live. **It tests its answers.** Lever simulates the upgrade itself to see whose signature it takes, tries to skip each safety wait, and runs your swap under code that is scheduled but not live. **It says what will happen first.** It records on Stellar [what waiting code will pay](#know-what-the-new-code-pays-before-it-goes-live), and [which contract new code is for](#spot-new-code-before-the-switch), before the switch. Then it shows how each one turned out. [It named two real mainnet upgrades before they happened](#spot-new-code-before-the-switch), by 11 and 26 seconds, on contracts that are not ours. |
| **Market fit (25):** "Who is it for, and would they actually use it?" | **Who:** people with money in Stellar apps, and the wallets that ask them to sign ([each user, and when](#who-it-is-for)). **Would they use it?** Two developers who tried it on 30 Dec said yes. [An independent one](https://github.com/leverwatch/lever/issues/3) said its worst case and next version results "are genuinely useful and solve a real blind spot on Soroban". [The other](https://github.com/leverwatch/lever/issues/2) would use it "before signing a large swap or a deposit on an app I don't know"; they know the builder and also entered this hackathon. Both want it inside a wallet: one says most people won't paste a transaction by hand before every swap. That is what the npm package is for, and on the Wallet page you paste only your address. On 31 Dec [a third developer](https://github.com/leverwatch/lever/issues/4), who has contributed to an earlier project of ours and is not in this hackathon, checked their own wallet: 3 of the 16 contracts it had run can have their code replaced. **Why:** on 30 Dec, a busy sample wallet had run 43 contracts in its last 200 transactions, and 16 had new code waiting. **What is missing:** wallets can add the check from [npm](https://www.npmjs.com/package/lever-check). No wallet has added it yet. |
| **Code quality (20):** "Would another developer trust it and build on it?" | [Seven files to read, in order](#read-the-code-in-this-order). Separate crates for network reads, Wasm and the power map, and one file per command. [423 tests with their coverage](#tests-and-coverage), many on real mainnet contracts, a validator that uses none of Lever's code, pinned CI, an [internal security review](SECURITY.md), and [a list of what could go wrong](docs/threats.md) that names the test for each case, or says nothing stops it. |

## On-chain references

Lever's own, on Stellar **mainnet**, all from 31 Dec 2026:

| What | Contract or transaction |
| --- | --- |
| Lever's exit | [`CAWAJGJIHBGHIS5NZ7TACE6BAAZFGTVSVESPVN6GUVU77HQM5OWFE3TJ`](https://stellar.expert/explorer/public/contract/CAWAJGJIHBGHIS5NZ7TACE6BAAZFGTVSVESPVN6GUVU77HQM5OWFE3TJ), [deployed here](https://stellar.expert/explorer/public/tx/4325ac36ce04ad56fa11d1f846ede160ecfce3419725f889bafc61c63c4df883) |
| Real money out of an Aquarius pool with new code waiting | [Deposit](https://stellar.expert/explorer/public/tx/970bb264f78532718f3516fdc958971567775ed0a433b1c3ba73c3c8ff0d3689), [order](https://stellar.expert/explorer/public/tx/9341493ff6e21e1f68ad36fa7f12177bf7a5cc71951ed481fad50b5df9dc9f52), [alarm](https://stellar.expert/explorer/public/tx/cbcbbe2cf10ddcdabddaff446f1563af5db51a51e325d1a363f718b881a91a50), [out](https://stellar.expert/explorer/public/tx/99503e6f5439c8cb30f700d4ee18de2d1746f73d351adf2e1be927747c4aaa5e) |
| Lever's guard | [`CC3L74AUEZQTH5HJE4VBPWRLXG6BIZ6BKJX3BEIXFBBV5S3KPAW6RPL7`](https://stellar.expert/explorer/public/contract/CC3L74AUEZQTH5HJE4VBPWRLXG6BIZ6BKJX3BEIXFBBV5S3KPAW6RPL7), [deployed here](https://stellar.expert/explorer/public/tx/330df1189588b5e8189573b76aebc026edb785e90cb1749b932f672515bfde21) |
| A real swap through the guard | [20 XLM for 2.1624 USDC](https://stellar.expert/explorer/public/tx/1c2bfd2715556c15c28404edbf5fd6ba3cae5485bb85cf259bf6f88d3cacc3a7) |

Lever's own, on Stellar **testnet**:

| What | Contract or transaction |
| --- | --- |
| Lever registry, where each data version is recorded | [`CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ`](https://stellar.expert/explorer/testnet/contract/CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ), [deployed here](https://stellar.expert/explorer/testnet/tx/ddbaf91e5f1e785072f7c54e64e2a533c5dcb33e20e52df3a26fde579239cf55) |
| Lever's guard | [`CD5VNWKC7VY5GVR5C5VGK42OE5DAGT6FNFDLB5GIP3XG6QONYDBMDVLW`](https://stellar.expert/explorer/testnet/contract/CD5VNWKC7VY5GVR5C5VGK42OE5DAGT6FNFDLB5GIP3XG6QONYDBMDVLW), [deployed here](https://stellar.expert/explorer/testnet/tx/4e1f0bfd47fb4bca14ba7e16d51684b6d428e9acc1c235fbb8e94fea86cf8b94) |
| The guard refusing a payment after a fee was raised, and the same payment without it | [Refused](https://stellar.expert/explorer/testnet/tx/be2d1d0a41238517cc1dab92c8feb6edcabbea99292fbb77ed4111553063da38), [goes through](https://stellar.expert/explorer/testnet/tx/3aec7ed1a817a5967ed48f82e6056bc5e2501209c492d5e6eb193ef13540449b) |
| The same after the code was replaced | [Refused](https://stellar.expert/explorer/testnet/tx/430a5c88300416f0f60c3c26d5b59d82b0221435a818b8f91db347ffe0276836), [goes through](https://stellar.expert/explorer/testnet/tx/bb813305b4a6d07edb9087cbed83841f1ea8484a5aedb27d4e427e9da054a630) |
| Lever's exit | [`CCGOE7GA6UG6EBA2PAKCCSYZCP3IOYPIE7PYTSMRMRG4NUVMOZCGJYV2`](https://stellar.expert/explorer/testnet/contract/CCGOE7GA6UG6EBA2PAKCCSYZCP3IOYPIE7PYTSMRMRG4NUVMOZCGJYV2), [deployed here](https://stellar.expert/explorer/testnet/tx/75353dd7a91959a35f01633860560456edd97433f414ad1c217ae2861daba77c) |
| Two people in one pool: with an exit order, and without | [Out in time](https://stellar.expert/explorer/testnet/tx/945d932def68d721646531195a44793901e8a0927d89121fb6efc7760be5e472), [too late](https://stellar.expert/explorer/testnet/tx/84e1b1d35ac7c09b1c868eca0ff1142aa17465f742b9f4a0909bb38f4c069cac) |
| Lever's demo protocol | [`CDEFOOEGJMAV5XWDHXKSLEYQJXWORA3TI7VGKGCIBQZPWNNX4PRQQE3Z`](https://stellar.expert/explorer/testnet/contract/CDEFOOEGJMAV5XWDHXKSLEYQJXWORA3TI7VGKGCIBQZPWNNX4PRQQE3Z), [deployed here](https://stellar.expert/explorer/testnet/tx/f3dbe83e67cfb09c60d6ea0edeea424a3b605395167f01256c8e54418f9abe58) |
| Its admin signing a list of its powers | [Transaction 8fb176f4](https://stellar.expert/explorer/testnet/tx/8fb176f408a5a39d9b90dcf054ff37c4d36d29a6689351756f8de2b76d7d87d8) |
| The first forecast of the Aquarius upgrade, and the first early call | [Forecast](https://stellar.expert/explorer/testnet/tx/73bf1b6edcd6bd90df028f21510560dd988b6d80cceb151641085c1910380f3f), [early call](https://stellar.expert/explorer/testnet/tx/9df403dae08e1c179498a600bf42f5e41721c2aea9dd41c7e9c12ce975bc0d47) |
| The first early call that came true, 31 Dec | [Uploaded on mainnet, 13:57:13](https://stellar.expert/explorer/public/tx/b956d7cd53bd78cb89abec1713f3c9c876b3af0c4943471d0c3183a2d2970bbc), [called on testnet, 13:57:22](https://stellar.expert/explorer/testnet/tx/a41cd780476c0d59d8c9ac1006f3a4157c92245feb3ca0ac3e06806793ec7c94), [switched on mainnet, 13:57:33](https://stellar.expert/explorer/public/tx/2ff701c4a174e58b46a8548302c943703899af862485d36b28a7986cc6b9a95a) |
| The second, 1 Jan | [Uploaded on mainnet, 14:02:09](https://stellar.expert/explorer/public/tx/a68c161fdbf81e5eadc427d52276bbed50be8ccaf5293c0435618089c3cc2e36), [called on testnet, 14:02:18](https://stellar.expert/explorer/testnet/tx/ab2c5fc1577c647bbf67b4e066907468d7421466b87a372e3e7db72b709b0b46), [switched on mainnet, 14:02:44](https://stellar.expert/explorer/public/tx/49f9cdf42436a750beaba826645ecd713ab7c91036fccc7c3f9544fff055d667) |
| Every published data version | [The full list, each with its transaction](https://leverwatch.pages.dev/data/anchors.json) |

The other mainnet transactions on this page are **not ours**. They were sent by the protocols named beside them, and Lever only reads them. The site, the engine and the npm package never send a mainnet transaction.

## Check our work

You need no account and no keys.

```sh
# 1. every published data version (about 30 seconds, Node 18+)
git clone https://github.com/leverwatch/lever-web && cd lever-web
node scripts/verify.mjs https://leverwatch.pages.dev/

# 2. in this repo: 8 reports, without Lever's code (1 minute, Stellar CLI 30+)
python3 scripts/validate.py --self-test && python3 scripts/validate.py
```

The first compares every file with its fingerprint on Stellar testnet and ends in PASS or FAIL. The second reads mainnet live, so a mismatch can also mean the chain has changed. On 26 Dec 2026 all 8 reports agreed, and it caught every error planted to test it.

An outside service has checked the contracts too. [Soroban Verifier](https://sv.blocksmith.co), listed in Stellar's docs, rebuilt our [exit](https://results.sv.blocksmith.co/reports/37ad150b978876459cfa6bc5f114019f4c0866933276ee4f1c6ee0180e26997c.json), [guard](https://results.sv.blocksmith.co/reports/46df8bb41e0d1e2fcba6d89f19dda4e06db848e00bc2a575bb54302fb40907f3.json), [registry](https://results.sv.blocksmith.co/reports/f6609a962830b33139495d6802e3d9a7637451c35bd7ad2c72786b41e857521c.json) and [demo protocol](https://results.sv.blocksmith.co/reports/ab8c45d8e5425c5eb1248836f0f9c45c77df5dd51b79db73066922fa8f3e1e60.json) from source and got exactly the deployed code. For the exit and the guard, that is the code on mainnet as well as on testnet. It does not judge whether the code is safe.

## Read the code in this order

Seven files hold the rules that matter most.

| | File | What to look for |
| --- | --- | --- |
| 1 | [`guard/src/lib.rs`](https://github.com/leverwatch/lever-contracts/blob/main/contracts/guard/src/lib.rs), 115 lines | `call` compares every pinned contract before your call and again after it. Any difference undoes everything. The guard has no admin and no upgrade function |
| 2 | [`exit/src/lib.rs`](https://github.com/leverwatch/lever-contracts/blob/main/contracts/exit/src/lib.rs) | `run` sends a withdrawal its owner signed earlier. Each check that can refuse it has its own error, and the sender is paid in the same transaction |
| 3 | [`callers.rs`](crates/graph/src/callers.rs) | Who must sign a call, asked of the network itself. Nothing is signed or sent |
| 4 | [`skip.rs`](crates/graph/src/skip.rs) | Whether the wait before an upgrade can be skipped, by running the whole upgrade in one simulated transaction |
| 5 | [`report.rs`](crates/graph/src/report.rs) | One contract's answer, where every statement says which ledger entry, code or account it came from |
| 6 | [`loss.js`](https://github.com/leverwatch/lever-web/blob/main/assets/loss.js) | The most a signature can let out of your account |
| 7 | [`early.js`](https://github.com/leverwatch/lever-web/blob/main/assets/early.js) | The rules that match new code to a contract before it switches, with no network access, so the site, the job and the checker share them |

To change something here, run `cargo test --workspace --locked`. It needs no keys.

## Tests and coverage

423 tests run on every push: 56 for the contracts, 209 for the engine, 141 for the site and 17 for the forecast. All but the forecast's 17 also run on Windows. A push fails if line coverage of our four contracts drops below **100%**, or of the engine below 80%.

We also break the code on purpose, one small change at a time, to see whether a test notices. The tests catch **all 393** changes that compile, and GitHub repeats this every week. The full tables, the gaps, and how to measure it yourself are in [docs/testing.md](docs/testing.md).

## How to run

You need an internet connection. There are no environment variables, keys or accounts to set up.

**Fastest: download it.** This gets the ready-made program and runs the demo, in about a minute:

```sh
curl -fsSL https://github.com/leverwatch/lever/releases/latest/download/lever-x86_64-linux.tar.gz | tar xz
cd lever && ./demo.sh
```

Step 5 of the demo is a quick live read, so it names no signers. To see them live, run `./lever scan CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4` in the same folder.

**On Windows,** in PowerShell:

```powershell
curl.exe -fsSLO https://github.com/leverwatch/lever/releases/latest/download/lever-x86_64-windows.zip
Expand-Archive lever-x86_64-windows.zip .
cd lever; .\demo.cmd
```

On a Mac, use `lever-aarch64-macos` (Apple chips) or `lever-x86_64-macos` (Intel) in the link. On ARM Linux, use `lever-aarch64-linux`. GitHub builds each file from the tagged source, and [a separate check](https://github.com/leverwatch/lever/actions/workflows/try-release.yml) downloads each one and runs the whole demo with it. [All files and their SHA-256](https://github.com/leverwatch/lever/releases/latest).

**From source, with Docker.** One command builds it and starts the demo:

```sh
git clone https://github.com/leverwatch/lever && cd lever
docker build -t lever . && docker run --rm lever
```

**From source, with Rust.** In the same folder, with Rust 1.96.0 (pinned in `rust-toolchain.toml`):

```sh
cargo build --release
./demo.sh                                    # the same demo
./target/release/lever scan <contract-id>    # who can change, pause or drain it
./target/release/lever compare <contract-id> new.wasm   # what a new build adds, before release
cargo test --workspace --locked              # the tests
```

All commands are listed in [docs/commands.md](docs/commands.md).

## What is real, and what is not

- **Real:** all mainnet data, read live or replayed from saved mainnet responses. The demo says which steps are which.
- **Worked out on a copy of mainnet:** the forecast, and what the early calls say will change. The copy uses real mainnet data but has nobody's keys, so every signature counts as given.
- **Real, and small:** one use of the guard and the exit [on mainnet](#used-on-mainnet-with-real-money), with about $4 of our own. The owner, the watcher and the sender are all us.
- **Testnet:** the registry that stores the fingerprints, the guard and the exit with the contracts we made to test them, and Lever's own small demo protocol, which shows how a team can declare its powers on chain. No mainnet protocol has declared one yet.
- **Barely tested by outsiders:** Four people tried Lever and wrote down what they found. Three did on 30 Dec 2026: [the builder of Warden](https://github.com/leverwatch/lever/issues/1), another Stellar project, which we had also tested; [a developer who knows us and entered the same hackathon](https://github.com/leverwatch/lever/issues/2); and [an independent developer](https://github.com/leverwatch/lever/issues/3), who tried our samples. We don't know whether they entered it too. Those three found the same misleading label, "can change now" on code that still has to wait. It is fixed, with most of what else they reported. The independent developer also found that Check and Wallet did not say who can pause a contract. They do now, for the contracts Lever maps in full. The Warden builder says the test reinforces adding clear state badges and live on-chain checks to their own status page. The fourth, [a developer who has contributed to an earlier project of ours](https://github.com/leverwatch/lever/issues/4), checked their own wallet on 31 Dec because we asked them to try Lever. They did not enter this hackathon. They found the total unclear and the warning too easy to miss, and the Wallet page now fixes both. We know of no other outside users.
- **Drafted by us:** the powers lists for Blend, Soroswap, DeFindex and Aquarius, taken from their public docs with quotes and links. Those teams did not write or approve them.

## Limits

- Lever says who **can** change a contract, not whether they will, and not whether the code is safe.
- "One signature" is about keys. It cannot tell whether one person or several people hold them.
- When a read or a simulation fails, the answer says "not confirmed". It never guesses.
- When Lever says a wait was not skipped, it means every attempt was refused. Another way may exist. A wait kept by a separate timelock contract is read, not tested.
- The result under waiting code is for your call at that moment. The same result does not prove the new code is safe.
- The directory is the contracts StellarExpert lists, not every contract on Stellar.
- The fingerprints live on testnet, which Stellar resets a few times a year. The [2027 dates](https://developers.stellar.org/docs/networks) are not announced yet. A reset removes the records and the testnet guard and exit, and we would deploy them again.
- The fingerprints prove when data was published, not that it is right. That is what the validator is for.
- "The most you can lose" covers this signature only: not the network fee, allowances you gave earlier, or money a contract already holds. For a token that is not a Stellar asset, the token's own code keeps the limit, and Lever says so.
- The guard holds only what you pin, and a setting only if the contract lets others read it. When only the code changes, a transaction fully prepared before the change already fails on Stellar without it.
- Lever Exit helps only if the new code has to wait, and if a watcher you named reports it in time. We run the first three watchers ourselves, on Cloudflare, GitHub and Render. All three run the same program, so they can share a mistake. If an admin can replace the code at once, nobody gets out in time.

## What's next

None of this is built yet.

- **Put the check inside wallets.** The module works in any browser app today. The next step is a wallet that shows the warning on its own signing screen.
- **Alerts that reach you.** The Wallet page says what changed in your contracts when you come back to it. The next step is a message sent when it happens. Today there is one feed for all mapped contracts.
- **Powers declared by the protocols themselves.** Move the registry to mainnet, so teams can sign their own list of admin powers and Lever can check it against the chain.

## The three repositories

| Repo | What it holds |
| --- | --- |
| [lever](https://github.com/leverwatch/lever) (this one) | The engine and the `lever` command |
| [lever-web](https://github.com/leverwatch/lever-web) | The site, its data, the scheduled job and the verify script |
| [lever-contracts](https://github.com/leverwatch/lever-contracts) | The Soroban contracts: the guard, the exit, the registry (testnet `CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ`) and the demo protocol |

## When it was built, and what it uses

**All of Lever's own code was written during the hackathon.** Submissions opened on 14 Dec 2026. The first commit is from [20 Dec](https://github.com/leverwatch/lever/commit/7f5a38f), and the full history of all three repositories is public.

Lever builds on other people's work, with thanks:

| What | Used for |
| --- | --- |
| [Stellar SDK for JavaScript](https://github.com/stellar/js-stellar-sdk), [Soroban SDK](https://github.com/stellar/rs-soroban-sdk), [stellar-xdr](https://github.com/stellar/rs-stellar-xdr) and the [Stellar CLI](https://github.com/stellar/stellar-cli) | The contracts, the guard test, and reading Stellar's data. The site carries an unchanged copy of the JavaScript SDK, with its Apache 2.0 license |
| [wasmparser](https://github.com/bytecodealliance/wasm-tools) and the other Rust libraries in [Cargo.toml](Cargo.toml) | Reading compiled contracts, and the command line tool |
| [StellarExpert's public directory](https://github.com/stellar-expert/public-directory) | The names and the list of 470 contracts |
| Stellar's Horizon, and the public RPC servers of Lightsail Network and Gateway.fm | Reading mainnet |
| The price oracle that the mapped Blend pools use | Dollar values |
| [Soroban Verifier](https://sv.blocksmith.co) | Rebuilding our contracts from source, independently: the exit and the guard (mainnet and testnet), the registry and the demo protocol (testnet) |
| GitHub Actions, Cloudflare Pages and npm | Scheduled jobs, the site and the package |
| Manrope, Newsreader and DM Mono, from Google Fonts | The site's text |
| [Claude Code](https://claude.com/claude-code) | AI coding assistant, used to write, test and review the code. I directed the work and made the product decisions |
| [ElevenLabs](https://elevenlabs.io) | The demo video's AI-generated voice |

## License

MIT
