//! A wide, lighter pass over many contracts: can each one replace its own code, and whose
//! signature does that take? Instances are read in batches and each Wasm once; only the
//! functions that replace code are simulated. Full reports stay with the mapped contracts.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;

use lever_rpc::{Horizon, Rpc, Transport};
use lever_wasm::{Category, WasmFacts};

use crate::behind::{account_keys, follow, Behind};
use crate::callers::{who_can_call, Wait};
use crate::holder::CodeSource;
use crate::instance::{fetch_instances, Executable, Instance};
use crate::pending::{pending_upgrade, PendingUpgrade};
use crate::{Address, Error};

#[derive(Debug, Clone)]
pub struct Listed {
    pub contract: String,
    pub name: String,
    pub domain: String,
}

#[derive(Debug, Serialize)]
pub struct CensusEntry {
    pub contract: String,
    pub name: String,
    pub domain: String,
    /// `wasm`, `stellar_asset` or `external_ref`.
    pub code: String,
    pub wasm: Option<String>,
    pub replaceable: Option<bool>,
    pub replace_via: Vec<&'static str>,
    /// For each function that replaces code: who the simulation asks for, and their keys.
    pub upgrade: Vec<UpgradePath>,
    /// The wait a first step writes (commit_upgrade and the like), when one was read.
    pub wait_seconds: Option<u64>,
    /// One key can replace the code at once: an account that needs one signature (its only
    /// key, or any one of several) authorizes a call that, simulated, replaced the code
    /// there and then.
    pub one_key: bool,
    /// New code already scheduled, waiting for its deadline.
    pub pending: Option<PendingUpgrade>,
    /// Who can call a scheduled upgrade off.
    pub can_cancel: Vec<Signer>,
    pub error: Option<String>,
    /// The error was a rate limit or a dropped connection, so another try may answer.
    #[serde(skip)]
    pub transient: bool,
}

#[derive(Debug, Serialize)]
pub struct UpgradePath {
    pub function: String,
    pub needs: Vec<Signer>,
    /// The simulated call replaced the code there and then.
    pub at_once: bool,
}

#[derive(Debug, Serialize)]
pub struct Signer {
    pub address: String,
    /// `1 of 1`, `2 of 3`, `locked`, `contract`, or `not read`.
    pub keys: String,
    /// For a contract: its delay, signers and role holders, followed to the keys.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behind: Option<Behind>,
}

/// How long to leave a busy server alone before asking again.
const RETRY_PAUSE: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 10 });

type KeyCache = Mutex<HashMap<String, (String, Option<Behind>)>>;

pub fn run<T, C>(
    rpc: &Rpc<T>,
    horizon: &Horizon<T>,
    code: &C,
    list: &[Listed],
    workers: usize,
) -> Result<Vec<CensusEntry>, Error>
where
    T: Transport + Sync,
    C: CodeSource + Sync,
{
    let now = rpc.latest_close_time()?;
    let ids: Vec<String> = list.iter().map(|l| l.contract.clone()).collect();
    let instances = fetch_instances(rpc, &ids)?;
    let facts: Mutex<HashMap<String, Result<std::sync::Arc<WasmFacts>, String>>> =
        Mutex::new(HashMap::new());
    let keys_cache: KeyCache = Mutex::new(HashMap::new());
    let jobs: Vec<(usize, &Listed, &Result<Instance, Error>)> = list
        .iter()
        .zip(instances.iter())
        .enumerate()
        .map(|(i, (l, inst))| (i, l, inst))
        .collect();
    let out: Mutex<Vec<(usize, CensusEntry)>> = Mutex::new(Vec::new());
    let next = Mutex::new(0usize);
    std::thread::scope(|s| {
        for _ in 0..workers.max(1) {
            s.spawn(|| loop {
                let job = {
                    let mut n = next.lock().unwrap();
                    let j = jobs.get(*n);
                    *n += 1;
                    j
                };
                let Some((i, listed, inst)) = job else { break };
                let entry = one(rpc, horizon, code, now, listed, inst, &facts, &keys_cache);
                out.lock().unwrap().push((*i, entry));
            });
        }
    });
    let mut v = out.into_inner().unwrap();
    v.sort_by_key(|(i, _)| *i);
    // a rate limit is not an answer: ask again one at a time, up to three rounds
    for _ in 0..3 {
        let again: Vec<usize> = (0..v.len()).filter(|i| v[*i].1.transient).collect();
        if again.is_empty() {
            break;
        }
        std::thread::sleep(RETRY_PAUSE);
        for i in again {
            v[i].1 = one(
                rpc,
                horizon,
                code,
                now,
                &list[i],
                &instances[i],
                &facts,
                &keys_cache,
            );
        }
    }
    Ok(v.into_iter().map(|(_, e)| e).collect())
}

#[allow(clippy::too_many_arguments)]
fn one<T: Transport, C: CodeSource>(
    rpc: &Rpc<T>,
    horizon: &Horizon<T>,
    code: &C,
    now: u64,
    listed: &Listed,
    inst: &Result<Instance, Error>,
    facts: &Mutex<HashMap<String, Result<std::sync::Arc<WasmFacts>, String>>>,
    keys_cache: &KeyCache,
) -> CensusEntry {
    let mut e = CensusEntry {
        contract: listed.contract.clone(),
        name: listed.name.clone(),
        domain: listed.domain.clone(),
        code: String::new(),
        wasm: None,
        replaceable: None,
        replace_via: vec![],
        upgrade: vec![],
        wait_seconds: None,
        one_key: false,
        pending: None,
        can_cancel: vec![],
        error: None,
        transient: false,
    };
    let inst = match inst {
        Ok(i) => i,
        Err(err) => {
            e.error = Some(err.to_string());
            return e;
        }
    };
    let hash = match &inst.executable {
        Executable::Wasm { hash } => hash.clone(),
        Executable::StellarAsset => {
            e.code = "stellar_asset".into();
            e.replaceable = Some(false);
            return e;
        }
        Executable::ExternalRef { owner, .. } => {
            e.code = "external_ref".into();
            e.error = Some(format!(
                "code is set by its owner {owner}; not followed here"
            ));
            return e;
        }
    };
    e.code = "wasm".into();
    e.wasm = Some(hash.clone());
    let cached = facts.lock().unwrap().get(&hash).cloned();
    let f = match cached {
        Some(f) => f,
        None => {
            let read = code.wasm(&hash);
            e.transient = read.as_ref().is_err_and(is_transient);
            let f = read
                .map_err(|x| x.to_string())
                .and_then(|w| lever_wasm::analyze(&w).map_err(|x| x.to_string()))
                .map(std::sync::Arc::new);
            if !e.transient {
                facts.lock().unwrap().insert(hash.clone(), f.clone());
            }
            f
        }
    };
    let f = match f {
        Ok(f) => f,
        Err(err) => {
            e.error = Some(err);
            return e;
        }
    };
    e.replaceable = Some(f.can_replace_own_code());
    e.replace_via = f
        .host_fns
        .iter()
        .filter(|h| h.power == Some(lever_wasm::Power::ReplaceOwnCode))
        .map(|h| h.name)
        .collect();
    if !f.can_replace_own_code() {
        return e;
    }
    e.pending = pending_upgrade(inst, now);
    let fns = match f.privileged() {
        Ok(p) => p,
        Err(err) => {
            e.error = Some(err.to_string());
            return e;
        }
    };
    // role-like storage addresses first, as the full report tries them
    let mut candidates: Vec<(String, Address)> = inst
        .addresses()
        .map(|(p, a)| (p.to_string(), a.clone()))
        .collect();
    candidates.sort_by_key(|(p, _)| !crate::report::is_role(p));
    for (func, cat) in fns {
        let cancels = crate::callers::is_cancel(&func.name);
        if cat != Category::ReplaceCode || (cancels && e.pending.is_none()) {
            continue;
        }
        match who_can_call(rpc, inst, &func, Some(&hash), &candidates) {
            Ok(Some(c)) if c.check.succeeded => {
                if let Some(Wait { seconds, .. }) = c.check.wait {
                    e.wait_seconds = Some(seconds);
                }
                let mut needs = Vec::new();
                for a in &c.check.needs_auth_from {
                    let (keys, behind) = keys_of(rpc, horizon, a, &inst.contract, keys_cache);
                    needs.push(Signer {
                        address: a.clone(),
                        keys,
                        behind,
                    });
                }
                if cancels {
                    e.can_cancel = needs;
                } else if c.check.replaced_code || !needs.is_empty() {
                    // a call that asks for nobody and replaces nothing is a read
                    e.upgrade.push(UpgradePath {
                        function: func.name.clone(),
                        needs,
                        at_once: c.check.replaced_code,
                    });
                }
            }
            Ok(_) => {}
            Err(err) => {
                e.transient |= is_transient(&err);
                e.error = Some(format!("simulating {}: {err}", func.name));
            }
        }
    }
    e.transient |= e.can_cancel.iter().any(|n| n.keys == NOT_READ);
    e.transient |= e
        .upgrade
        .iter()
        .any(|u| u.needs.iter().any(|n| n.keys == NOT_READ));
    e.one_key = e
        .upgrade
        .iter()
        .any(|u| u.at_once && u.needs.len() == 1 && u.needs[0].keys.starts_with("1 of "));
    e
}

fn keys_of<T: Transport>(
    rpc: &Rpc<T>,
    horizon: &Horizon<T>,
    address: &str,
    upgraded: &Address,
    cache: &KeyCache,
) -> (String, Option<Behind>) {
    // a smart wallet that signs its own upgrade has nobody else behind it to follow
    if address == upgraded.as_str() {
        return ("the contract itself".into(), None);
    }
    if let Some(k) = cache.lock().unwrap().get(address) {
        return k.clone();
    }
    let read = if address.starts_with('G') {
        account_keys(horizon, address).map(|k| (k, None))
    } else {
        follow(rpc, horizon, address).map(|b| ("contract".to_string(), Some(b)))
    };
    let Ok(k) = read else {
        return (NOT_READ.into(), None);
    };
    cache.lock().unwrap().insert(address.to_string(), k.clone());
    k
}

const NOT_READ: &str = "not read";

fn is_transient(e: &Error) -> bool {
    matches!(e, Error::Rpc(r) if r.is_transient())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::sync::atomic::{AtomicU32, Ordering};
    use stellar_xdr::{
        ContractDataEntry, ContractEvent, ContractEventBody, ContractEventType, ContractEventV0,
        ContractExecutable, ContractExecutableExternalRef, ContractId, DiagnosticEvent,
        ExtensionPoint, Hash, InvokeContractArgs, LedgerEntryData, LedgerKey, Limits, ReadXdr,
        ScAddress, ScContractInstance, ScString, ScVal, SorobanAddressCredentials,
        SorobanAuthorizationEntry, SorobanAuthorizedFunction, SorobanAuthorizedInvocation,
        SorobanCredentials, WriteXdr,
    };

    // our own test contract: one `upgrade(hash)` function (fixtures/wasm/upg)
    const UPGRADABLE: &[u8] = include_bytes!("../../../fixtures/wasm/upg/upg-v1.wasm");
    const ADMIN: &str = "GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER";

    fn id(n: u8) -> ContractId {
        ContractId(Hash([n; 32]))
    }
    fn contract(n: u8) -> String {
        Address::from(&ScAddress::Contract(id(n))).to_string()
    }
    fn listed(n: u8) -> Listed {
        Listed {
            contract: contract(n),
            name: format!("contract {n}"),
            domain: "example.org".into(),
        }
    }

    /// A made-up chain. Contract 1 is upgradable, 2 is not, 3 is a Stellar asset, 4 runs shared
    /// code, 5 does not exist, 6 runs code nobody can fetch.
    struct Chain {
        /// Weights of the admin's keys, and the weight a contract call needs. None: not readable.
        keys: Option<(Vec<u8>, u8)>,
        /// The simulated `upgrade` call replaces the code there and then.
        replaces: bool,
        simulations: AtomicU32,
    }

    impl Chain {
        fn new(keys: Option<(Vec<u8>, u8)>, replaces: bool) -> Self {
            Chain {
                keys,
                replaces,
                simulations: AtomicU32::new(0),
            }
        }
    }

    fn instance_entry(key: &str) -> Option<Value> {
        let LedgerKey::ContractData(k) = LedgerKey::from_xdr_base64(key, Limits::none()).unwrap()
        else {
            panic!()
        };
        let ScAddress::Contract(ContractId(Hash(h))) = &k.contract else {
            panic!()
        };
        let executable = match h[0] {
            1 | 2 | 6 => ContractExecutable::Wasm(Hash(*h)),
            3 => ContractExecutable::StellarAsset,
            4 => ContractExecutable::ExternalRef(ContractExecutableExternalRef {
                executable_owner: ScAddress::Contract(id(1)),
                tag: ScString("v1".try_into().unwrap()),
            }),
            _ => return None,
        };
        let data = LedgerEntryData::ContractData(ContractDataEntry {
            ext: ExtensionPoint::V0,
            contract: k.contract,
            key: k.key,
            durability: k.durability,
            val: ScVal::ContractInstance(ScContractInstance {
                executable,
                storage: None,
            }),
        });
        Some(json!({
            "key": key,
            "xdr": data.to_xdr_base64(Limits::none()).unwrap(),
            "lastModifiedLedgerSeq": 7
        }))
    }

    impl Transport for Chain {
        fn post(&self, _url: &str, body: &Value) -> Result<Value, lever_rpc::Error> {
            let result = match body["method"].as_str().unwrap() {
                "getLatestLedger" => json!({ "sequence": 7, "closeTime": "1000" }),
                "getLedgerEntries" => {
                    let keys = body["params"]["keys"].as_array().unwrap();
                    let found: Vec<Value> = keys
                        .iter()
                        .filter_map(|k| instance_entry(k.as_str().unwrap()))
                        .collect();
                    json!({ "entries": found })
                }
                "simulateTransaction" => {
                    self.simulations.fetch_add(1, Ordering::Relaxed);
                    let admin = crate::assets::sc_address(&Address::Account(ADMIN.into())).unwrap();
                    let auth = SorobanAuthorizationEntry {
                        credentials: SorobanCredentials::Address(SorobanAddressCredentials {
                            address: admin,
                            nonce: 0,
                            signature_expiration_ledger: 0,
                            signature: ScVal::Void,
                        }),
                        root_invocation: SorobanAuthorizedInvocation {
                            function: SorobanAuthorizedFunction::ContractFn(InvokeContractArgs {
                                contract_address: ScAddress::Contract(id(1)),
                                function_name: "upgrade".try_into().unwrap(),
                                args: Default::default(),
                            }),
                            sub_invocations: Default::default(),
                        },
                    };
                    let replaced = DiagnosticEvent {
                        in_successful_contract_call: true,
                        event: ContractEvent {
                            ext: ExtensionPoint::V0,
                            contract_id: Some(id(1)),
                            type_: ContractEventType::System,
                            body: ContractEventBody::V0(ContractEventV0 {
                                topics: vec![ScVal::Symbol(
                                    "executable_update".try_into().unwrap(),
                                )]
                                .try_into()
                                .unwrap(),
                                data: ScVal::Void,
                            }),
                        },
                    };
                    let events: Vec<String> = self
                        .replaces
                        .then(|| replaced.to_xdr_base64(Limits::none()).unwrap())
                        .into_iter()
                        .collect();
                    json!({
                        "results": [{ "auth": [auth.to_xdr_base64(Limits::none()).unwrap()], "xdr": "AAAAAQ==" }],
                        "events": events,
                        "latestLedger": 7
                    })
                }
                other => panic!("unexpected {other}"),
            };
            Ok(json!({ "result": result }))
        }

        fn get(&self, url: &str) -> Result<Option<Value>, lever_rpc::Error> {
            let Some((weights, needed)) = &self.keys else {
                return Err(lever_rpc::Error::Http {
                    status: 429,
                    url: url.into(),
                });
            };
            let signers: Vec<Value> = weights
                .iter()
                .map(|w| json!({ "key": ADMIN, "weight": w, "type": "ed25519_public_key" }))
                .collect();
            Ok(Some(json!({
                "account_id": ADMIN,
                "last_modified_ledger": 7,
                "thresholds": { "low_threshold": needed, "med_threshold": needed, "high_threshold": needed },
                "flags": { "auth_required": false, "auth_revocable": false, "auth_immutable": false, "auth_clawback_enabled": false },
                "signers": signers
            })))
        }
    }

    /// Serves the code of contracts 1 and 2; the first `busy` reads are turned away.
    struct Shelf {
        busy: AtomicU32,
        reads: AtomicU32,
    }

    impl Shelf {
        fn new(busy: u32) -> Self {
            Shelf {
                busy: AtomicU32::new(busy),
                reads: AtomicU32::new(0),
            }
        }
    }

    impl CodeSource for Shelf {
        fn wasm(&self, hash: &str) -> Result<Vec<u8>, Error> {
            self.reads.fetch_add(1, Ordering::Relaxed);
            if self.busy.load(Ordering::Relaxed) > 0 {
                self.busy.fetch_sub(1, Ordering::Relaxed);
                return Err(lever_rpc::Error::Http {
                    status: 429,
                    url: "x".into(),
                }
                .into());
            }
            match &hash[..2] {
                "01" => Ok(UPGRADABLE.to_vec()),
                "02" => Ok(wat::parse_str("(module (func (export \"get\")))").unwrap()),
                _ => Err(Error::Unexpected("no such code".into())),
            }
        }
    }

    fn census(chain: &Chain, shelf: &Shelf, list: &[u8], workers: usize) -> Vec<CensusEntry> {
        let list: Vec<Listed> = list.iter().map(|n| listed(*n)).collect();
        run(
            &Rpc::new("http://rpc", chain),
            &Horizon::new("http://horizon", chain),
            shelf,
            &list,
            workers,
        )
        .unwrap()
    }

    #[test]
    fn one_key_that_replaces_code_at_once_is_counted() {
        let chain = Chain::new(Some((vec![1], 1)), true);
        let e = &census(&chain, &Shelf::new(0), &[1], 1)[0];
        assert_eq!((e.replaceable, e.one_key), (Some(true), true), "{e:?}");
        assert_eq!(e.replace_via, ["update_current_contract_wasm"]);
        let [path] = &e.upgrade[..] else {
            panic!("{e:?}")
        };
        assert_eq!((path.function.as_str(), path.at_once), ("upgrade", true));
        assert_eq!(
            (path.needs[0].address.as_str(), path.needs[0].keys.as_str()),
            (ADMIN, "1 of 1")
        );
    }

    #[test]
    fn several_keys_or_a_call_that_replaces_nothing_is_not_one_key_at_once() {
        for (keys, replaces, shown) in [
            ((vec![1, 1, 1], 2), true, "2 of 3"),
            ((vec![1], 1), false, "1 of 1"),
        ] {
            let chain = Chain::new(Some(keys), replaces);
            let e = &census(&chain, &Shelf::new(0), &[1], 1)[0];
            assert_eq!(e.upgrade[0].needs[0].keys, shown);
            assert_eq!(e.upgrade[0].at_once, replaces);
            assert!(!e.one_key, "{e:?}");
            assert_eq!(e.replaceable, Some(true));
        }
    }

    #[test]
    fn keys_that_could_not_be_read_are_never_called_one_key() {
        let count = |keys| {
            let chain = Chain::new(keys, true);
            let e = census(&chain, &Shelf::new(0), &[1], 1).remove(0);
            (e, chain.simulations.load(Ordering::Relaxed))
        };
        let (_, one_round) = count(Some((vec![1], 1)));
        let (e, asked) = count(None);
        assert_eq!(e.upgrade[0].needs[0].keys, NOT_READ);
        assert!(!e.one_key && e.transient);
        assert_eq!(asked, 4 * one_round, "asked again for three more rounds");
    }

    #[test]
    fn what_was_not_read_is_never_called_fixed() {
        let chain = Chain::new(Some((vec![1], 1)), true);
        let v = census(&chain, &Shelf::new(0), &[2, 3, 4, 5, 6], 2);
        let seen: Vec<_> = v
            .iter()
            .map(|e| (e.code.as_str(), e.replaceable, e.error.is_some()))
            .collect();
        assert_eq!(
            seen,
            [
                ("wasm", Some(false), false),
                ("stellar_asset", Some(false), false),
                ("external_ref", None, true),
                ("", None, true),
                ("wasm", None, true),
            ]
        );
        assert_eq!(chain.simulations.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_busy_server_is_asked_again_and_its_answer_used() {
        let chain = Chain::new(Some((vec![1], 1)), true);
        let shelf = Shelf::new(2);
        let e = &census(&chain, &shelf, &[2], 1)[0];
        assert_eq!((e.replaceable, e.transient), (Some(false), false));
        assert_eq!(shelf.reads.load(Ordering::Relaxed), 3);

        // it gives up after three more rounds, and says so
        let shelf = Shelf::new(99);
        let e = &census(&chain, &shelf, &[2], 1)[0];
        assert_eq!((e.replaceable, e.error.is_some()), (None, true));
        assert_eq!(shelf.reads.load(Ordering::Relaxed), 4);
    }

    #[test]
    fn answers_keep_the_order_of_the_list_and_code_is_read_once() {
        let chain = Chain::new(Some((vec![1], 1)), true);
        let shelf = Shelf::new(0);
        let list = [3, 2, 5, 1, 3, 2, 4, 1];
        let v = census(&chain, &shelf, &list, 4);
        let got: Vec<&str> = v.iter().map(|e| e.contract.as_str()).collect();
        assert_eq!(got, list.map(contract).each_ref().map(String::as_str));

        let shelf = Shelf::new(0);
        census(&chain, &shelf, &[1, 1, 1], 1);
        assert_eq!(shelf.reads.load(Ordering::Relaxed), 1);
    }
}
