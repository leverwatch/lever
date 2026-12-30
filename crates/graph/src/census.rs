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
use crate::skip::{restart_test, skip_test, Outcome};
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
    /// Whether the wait can be skipped, tried in simulation. `None` when there is no wait.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait_skip: Option<WaitSkip>,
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
pub struct WaitSkip {
    pub outcome: Outcome,
    /// The calls that replaced the code in one simulated transaction, in order.
    pub steps: Vec<String>,
    /// Everyone who has to sign them.
    pub needs: Vec<Signer>,
    pub tried: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    pub ledger: u32,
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
        wait_skip: None,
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
    let named = |addresses: &[String]| -> Vec<Signer> {
        addresses
            .iter()
            .map(|a| {
                let (keys, behind) = keys_of(rpc, horizon, a, &inst.contract, keys_cache);
                Signer {
                    address: a.clone(),
                    keys,
                    behind,
                }
            })
            .collect()
    };
    let mut first_step = None;
    let mut cancel = None;
    for (func, cat) in &fns {
        let cancels = crate::callers::is_cancel(&func.name);
        if *cat != Category::ReplaceCode || (cancels && e.pending.is_none()) {
            continue;
        }
        match who_can_call(rpc, inst, func, Some(&hash), &candidates) {
            Ok(Some(c)) if c.check.succeeded => {
                if let Some(Wait { seconds, .. }) = c.check.wait {
                    e.wait_seconds = Some(seconds);
                    first_step = c.check.needs_auth_from.first().map(|a| (func, a.clone()));
                }
                let needs = named(&c.check.needs_auth_from);
                if cancels {
                    cancel = c.check.needs_auth_from.first().map(|a| (func, a.clone()));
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
    let scheduled = e.pending.as_ref().is_some_and(|p| p.waiting(now));
    // scheduling again was refused because an upgrade is waiting, so its signer is still unknown
    if let (true, None, Some((f, by))) = (scheduled, e.wait_seconds, &cancel) {
        match restart_test(rpc, inst, &fns, Some(&hash), &candidates, (*f, by.as_str())) {
            Ok(Some(r)) => {
                e.wait_seconds = Some(r.wait.seconds);
                if !e.upgrade.iter().any(|u| u.function == r.function) {
                    e.upgrade.push(UpgradePath {
                        function: r.function,
                        needs: named(&r.needs),
                        at_once: false,
                    });
                }
            }
            Ok(None) => {}
            Err(err) => {
                e.transient |= is_transient(&err);
                e.error = Some(format!("scheduling again after calling off: {err}"));
            }
        }
    }
    // still waiting: only the second step is left to try
    if scheduled || (e.pending.is_none() && first_step.is_some()) {
        let first = first_step.as_ref().filter(|_| !scheduled);
        let first = first.map(|(f, a)| (*f, a.as_str()));
        match skip_test(rpc, inst, &fns, Some(&hash), &candidates, first) {
            Ok(t) => {
                e.wait_skip = Some(WaitSkip {
                    outcome: t.outcome,
                    steps: t.steps,
                    needs: named(&t.needs),
                    tried: t.tried,
                    why: t.why,
                    ledger: t.ledger,
                })
            }
            Err(err) => {
                e.transient |= is_transient(&err);
                e.error = Some(format!("testing whether the wait can be skipped: {err}"));
            }
        }
    }
    e.transient |= e
        .wait_skip
        .iter()
        .any(|w| w.needs.iter().any(|n| n.keys == NOT_READ));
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
        ScAddress, ScContractInstance, ScMap, ScMapEntry, ScSpecEntry, ScSpecFunctionInputV0,
        ScSpecFunctionV0, ScSpecTypeDef, ScString, ScVal, SorobanAddressCredentials,
        SorobanAuthorizationEntry, SorobanAuthorizedFunction, SorobanAuthorizedInvocation,
        SorobanCredentials, TransactionEnvelope, WriteXdr,
    };

    // our own test contract: one `upgrade(hash)` function (fixtures/wasm/upg)
    const UPGRADABLE: &[u8] = include_bytes!("../../../fixtures/wasm/upg/upg-v1.wasm");
    const ADMIN: &str = "GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER";
    /// Signs the emergency switch when a chain has `other_key`; its keys can never be read.
    const OTHER: &str = "GCGZ6E5RBUKLNB4VZ5RC65C4QMBSBJ3COVRRJCWAMCXJC36LB7YYWEKM";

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
    /// code, 5 does not exist, 6 runs code nobody can fetch. 7 to 9 can schedule an upgrade and
    /// call it off, and take the caller as an argument: 7 has nothing scheduled, 8 does, 9 does
    /// not store its admin. 10 has an upgrade scheduled and can only call it off.
    /// 11 has a wait that its emergency switch removes. 12 has an upgrade scheduled and refuses
    /// another until that one is called off. 13 is like 12, and has a second way to upgrade.
    struct Chain {
        /// Weights of the admin's keys, and the weight a contract call needs. None: not readable.
        keys: Option<(Vec<u8>, u8)>,
        /// The simulated `upgrade` call replaces the code there and then.
        replaces: bool,
        simulations: AtomicU32,
        /// This many simulations are turned away first.
        busy: AtomicU32,
        /// The emergency switch of contract 11 needs a second account.
        other_key: bool,
        /// This many batches are turned away first.
        busy_batches: AtomicU32,
        /// Simulations that call an upgrade off and then try another call.
        restarts: AtomicU32,
    }

    const NOW: u64 = 1_798_000_000;
    const READY: u64 = NOW + 3 * 86_400;
    /// When the upgrade already waiting for contract 12 is ready.
    const SOON: u64 = NOW + 86_400;

    fn storage(contract: u8) -> Option<ScMap> {
        let entry = |k: &str, val| ScMapEntry {
            key: ScVal::Symbol(k.try_into().unwrap()),
            val,
        };
        // more addresses than Lever tries, all ahead of the admin
        let mut all: Vec<_> = (20..32)
            .map(|n| {
                entry(
                    &format!("Asset{n}"),
                    ScVal::Address(ScAddress::Contract(id(n))),
                )
            })
            .collect();
        if contract != 9 {
            let admin = crate::assets::sc_address(&Address::Account(ADMIN.into())).unwrap();
            all.push(entry("SuperAdmin", ScVal::Address(admin)));
        }
        if matches!(contract, 8 | 10) {
            all.push(entry("UpgradeDeadline", ScVal::U64(READY)));
        }
        if matches!(contract, 12 | 13) {
            all.push(entry("UpgradeDeadline", ScVal::U64(SOON)));
        }
        (contract >= 7).then(|| ScMap(all.try_into().unwrap()))
    }

    /// Code that can replace itself and describes these functions, each taking its caller.
    fn code_with(functions: &[&str]) -> Vec<u8> {
        let spec: String = functions
            .iter()
            .flat_map(|name| {
                let input = |name: &str, type_| ScSpecFunctionInputV0 {
                    doc: Default::default(),
                    name: name.try_into().unwrap(),
                    type_,
                };
                let mut inputs = vec![input("admin", ScSpecTypeDef::Address)];
                if name.starts_with("set_") {
                    inputs.push(input("value", ScSpecTypeDef::Bool));
                }
                ScSpecEntry::FunctionV0(ScSpecFunctionV0 {
                    doc: Default::default(),
                    name: (*name).try_into().unwrap(),
                    inputs: inputs.try_into().unwrap(),
                    outputs: Default::default(),
                })
                .to_xdr(Limits::none())
                .unwrap()
            })
            .map(|b| format!("\\{b:02x}"))
            .collect();
        wat::parse_str(format!(
            r#"(module (import "l" "6" (func (param i64) (result i64)))
                (@custom "contractspecv0" "{spec}"))"#
        ))
        .unwrap()
    }

    /// The function a simulated transaction calls, and whether it names someone other than
    /// the admin as its caller.
    fn asked(body: &Value) -> (String, bool) {
        let b64 = body["params"]["transaction"].as_str().unwrap();
        let TransactionEnvelope::Tx(t) =
            TransactionEnvelope::from_xdr_base64(b64, Limits::none()).unwrap()
        else {
            panic!()
        };
        let stellar_xdr::OperationBody::InvokeHostFunction(op) = &t.tx.operations[0].body else {
            panic!()
        };
        let stellar_xdr::HostFunction::InvokeContract(call) = &op.host_function else {
            panic!()
        };
        let stranger = matches!(call.args.first(), Some(ScVal::Address(a)) if Address::from(a).as_str() != ADMIN);
        (call.function_name.to_utf8_string_lossy(), stranger)
    }

    /// The contract a simulated transaction calls.
    fn asked_of(body: &Value) -> String {
        let b64 = body["params"]["transaction"].as_str().unwrap();
        let TransactionEnvelope::Tx(t) =
            TransactionEnvelope::from_xdr_base64(b64, Limits::none()).unwrap()
        else {
            panic!()
        };
        let stellar_xdr::OperationBody::InvokeHostFunction(op) = &t.tx.operations[0].body else {
            panic!()
        };
        let stellar_xdr::HostFunction::InvokeContract(call) = &op.host_function else {
            panic!()
        };
        Address::from(&call.contract_address).to_string()
    }

    impl Chain {
        fn new(keys: Option<(Vec<u8>, u8)>, replaces: bool) -> Self {
            Chain {
                keys,
                replaces,
                simulations: AtomicU32::new(0),
                busy: AtomicU32::new(0),
                other_key: false,
                busy_batches: AtomicU32::new(0),
                restarts: AtomicU32::new(0),
            }
        }
    }

    /// The names of the calls in a simulated batch, or nothing when it is not a batch.
    fn batched(body: &Value) -> Vec<String> {
        let b64 = body["params"]["transaction"].as_str().unwrap();
        let TransactionEnvelope::Tx(t) =
            TransactionEnvelope::from_xdr_base64(b64, Limits::none()).unwrap()
        else {
            panic!()
        };
        let stellar_xdr::OperationBody::InvokeHostFunction(op) = &t.tx.operations[0].body else {
            panic!()
        };
        let stellar_xdr::HostFunction::InvokeContract(call) = &op.host_function else {
            panic!()
        };
        let Some(ScVal::Vec(Some(calls))) = call.args.get(1) else {
            return vec![];
        };
        let name = |c: &ScVal| match c {
            ScVal::Vec(Some(c)) => match &c[1] {
                ScVal::Symbol(s) => s.to_utf8_string_lossy(),
                _ => panic!(),
            },
            _ => panic!(),
        };
        calls.iter().map(name).collect()
    }

    /// What starting an upgrade writes: a deadline three days ahead.
    fn deadline_written(contract: u8) -> String {
        let deadline = ScMapEntry {
            key: ScVal::Symbol("UpgradeDeadline".try_into().unwrap()),
            val: ScVal::U64(READY),
        };
        stellar_xdr::LedgerEntry {
            last_modified_ledger_seq: 7,
            data: LedgerEntryData::ContractData(ContractDataEntry {
                ext: ExtensionPoint::V0,
                contract: ScAddress::Contract(id(contract)),
                key: ScVal::LedgerKeyContractInstance,
                durability: stellar_xdr::ContractDataDurability::Persistent,
                val: ScVal::ContractInstance(ScContractInstance {
                    executable: ContractExecutable::Wasm(Hash([contract; 32])),
                    storage: Some(ScMap(vec![deadline].try_into().unwrap())),
                }),
            }),
            ext: stellar_xdr::LedgerEntryExt::V0,
        }
        .to_xdr_base64(Limits::none())
        .unwrap()
    }

    fn instance_entry(key: &str) -> Option<Value> {
        let LedgerKey::ContractData(k) = LedgerKey::from_xdr_base64(key, Limits::none()).unwrap()
        else {
            panic!()
        };
        let ScAddress::Contract(ContractId(Hash(h))) = &k.contract else {
            panic!()
        };
        let storage = storage(h[0]);
        let executable = match h[0] {
            1 | 2 | 6 | 10..=13 => ContractExecutable::Wasm(Hash(*h)),
            7..=9 => ContractExecutable::Wasm(Hash([7; 32])),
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
                storage,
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
                "getLatestLedger" => json!({ "sequence": 7, "closeTime": NOW.to_string() }),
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
                    if self.busy.load(Ordering::Relaxed) > 0 {
                        self.busy.fetch_sub(1, Ordering::Relaxed);
                        return Err(lever_rpc::Error::Http {
                            status: 429,
                            url: "x".into(),
                        });
                    }
                    let (function, stranger) = asked(body);
                    if function == "batch" && self.busy_batches.load(Ordering::Relaxed) > 0 {
                        self.busy_batches.fetch_sub(1, Ordering::Relaxed);
                        return Err(lever_rpc::Error::Http {
                            status: 429,
                            url: "x".into(),
                        });
                    }
                    let admin = crate::assets::sc_address(&Address::Account(ADMIN.into())).unwrap();
                    let batch = batched(body);
                    let has = |name: &str| batch.iter().any(|c| c == name);
                    if batch.len() == 2 && batch[0] == "revert_upgrade" {
                        self.restarts.fetch_add(1, Ordering::Relaxed);
                    }
                    let auth = |address| SorobanAuthorizationEntry {
                        credentials: SorobanCredentials::Address(SorobanAddressCredentials {
                            address,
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
                    let mut auths = vec![auth(admin)];
                    if self.other_key && has("set_emergency_mode") {
                        let other = Address::Account(OTHER.into());
                        auths.push(auth(crate::assets::sc_address(&other).unwrap()));
                    }
                    let auths: Vec<String> = auths
                        .iter()
                        .map(|a| a.to_xdr_base64(Limits::none()).unwrap())
                        .collect();
                    let skips = has("set_emergency_mode") && has("commit_upgrade");
                    let replaced = DiagnosticEvent {
                        in_successful_contract_call: true,
                        event: ContractEvent {
                            ext: ExtensionPoint::V0,
                            contract_id: Some(id(if skips { 11 } else { 1 })),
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
                    let mut answer = json!({
                        "results": [{ "auth": auths, "xdr": "AAAAAQ==" }],
                        "events": if function == "upgrade" || skips { events } else { vec![] },
                        "latestLedger": 7
                    });
                    if function == "commit_upgrade" {
                        answer["stateChanges"] =
                            json!([{ "key": "", "after": deadline_written(11) }]);
                        // contracts 12 and 13 have one waiting, and say so to everyone
                        if [contract(12), contract(13)].contains(&asked_of(body)) {
                            answer["error"] = json!("another upgrade is waiting");
                        }
                    }
                    if batch == ["revert_upgrade", "commit_upgrade"] {
                        answer["stateChanges"] = json!([
                            { "key": "", "after": deadline_written(12) },
                            { "key": "", "after": deadline_written(13) }
                        ]);
                    }
                    let early = has("apply_upgrade") && !has("set_emergency_mode");
                    if function == "apply_upgrade" || early {
                        answer["error"] = json!("the wait is not over");
                    }
                    if stranger {
                        answer["error"] = json!("not the admin");
                    }
                    answer
                }
                other => panic!("unexpected {other}"),
            };
            Ok(json!({ "result": result }))
        }

        fn get(&self, url: &str) -> Result<Option<Value>, lever_rpc::Error> {
            let readable = self.keys.as_ref().filter(|_| !url.contains(OTHER));
            let Some((weights, needed)) = readable else {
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

    /// Serves the code of every contract but 6; the first `busy` reads are turned away.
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
                "07" => Ok(code_with(&["commit_upgrade", "revert_upgrade"])),
                "0a" => Ok(code_with(&["revert_upgrade"])),
                "0d" => Ok(code_with(&["upgrade", "commit_upgrade", "revert_upgrade"])),
                "0c" => Ok(code_with(&[
                    "apply_upgrade",
                    "commit_upgrade",
                    "revert_upgrade",
                ])),
                "0b" => Ok(code_with(&[
                    "commit_upgrade",
                    "apply_upgrade",
                    "set_emergency_mode",
                ])),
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

    #[test]
    fn who_can_call_off_an_upgrade_is_listed_only_while_one_is_scheduled() {
        let chain = Chain::new(Some((vec![1], 1)), true);
        let v = census(&chain, &Shelf::new(0), &[7, 8], 1);
        for e in &v {
            let [path] = &e.upgrade[..] else {
                panic!("{e:?}")
            };
            // the admin is found although a dozen other addresses are stored before it
            assert_eq!(path.function, "commit_upgrade");
            assert_eq!(path.needs[0].address, ADMIN);
            assert!(!path.at_once && !e.one_key && !e.transient, "{e:?}");
        }
        assert!(v[0].pending.is_none() && v[0].can_cancel.is_empty());
        assert_eq!(v[1].pending.as_ref().unwrap().ready_at, READY);
        let [who] = &v[1].can_cancel[..] else {
            panic!("{v:?}")
        };
        assert_eq!((who.address.as_str(), who.keys.as_str()), (ADMIN, "1 of 1"));
        // only a contract with a wait is asked whether it can be skipped; this made-up one has
        // no second step, so there is no answer
        assert!(v[0].wait_skip.is_none());
        assert_eq!(v[1].wait_skip.as_ref().unwrap().outcome, Outcome::NotTested);
    }

    #[test]
    fn who_can_schedule_an_upgrade_is_still_named_while_one_is_waiting() {
        let chain = Chain::new(Some((vec![1, 1, 1], 2)), true);
        let e = &census(&chain, &Shelf::new(0), &[12], 1)[0];
        assert_eq!(e.pending.as_ref().unwrap().ready_at, SOON);
        let [path] = &e.upgrade[..] else {
            panic!("{e:?}")
        };
        assert_eq!(path.function, "commit_upgrade");
        let [who] = &path.needs[..] else {
            panic!("{path:?}")
        };
        assert_eq!((who.address.as_str(), who.keys.as_str()), (ADMIN, "2 of 3"));
        // the wait a new upgrade starts, not what is left of the one waiting
        assert_eq!(e.wait_seconds, Some(3 * 86_400));
        assert_eq!(chain.restarts.load(Ordering::Relaxed), 1);
        assert!(!path.at_once && !e.one_key && e.error.is_none(), "{e:?}");
    }

    #[test]
    fn scheduling_again_is_listed_beside_another_way_to_upgrade() {
        let chain = Chain::new(Some((vec![1], 1)), true);
        let e = &census(&chain, &Shelf::new(0), &[13], 1)[0];
        let names: Vec<&str> = e.upgrade.iter().map(|u| u.function.as_str()).collect();
        assert_eq!(names, ["upgrade", "commit_upgrade"], "{e:?}");
        assert_eq!(e.wait_seconds, Some(3 * 86_400));
    }

    #[test]
    fn scheduling_again_is_asked_again_when_turned_away() {
        let chain = Chain::new(Some((vec![1], 1)), true);
        chain.busy_batches.store(1, Ordering::Relaxed);
        let e = &census(&chain, &Shelf::new(0), &[12], 1)[0];
        assert!(e.error.is_none(), "{e:?}");
        assert_eq!(e.upgrade[0].needs[0].address, ADMIN);
    }

    #[test]
    fn a_wait_that_can_be_skipped_names_the_steps_and_the_keys() {
        let chain = Chain::new(Some((vec![1], 1)), true);
        let e = &census(&chain, &Shelf::new(0), &[11], 1)[0];
        assert_eq!(e.wait_seconds, Some(3 * 86_400), "{e:?}");
        let skip = e.wait_skip.as_ref().unwrap();
        assert_eq!(skip.outcome, Outcome::Skipped);
        assert_eq!(
            skip.steps,
            [
                "set_emergency_mode(true)",
                "commit_upgrade",
                "apply_upgrade"
            ]
        );
        let signers: Vec<_> = skip.needs.iter().map(|n| (&*n.address, &*n.keys)).collect();
        assert_eq!(signers, [(ADMIN, "1 of 1")]);
        // two steps, so not counted among the contracts one call can change
        assert!(!e.one_key && !e.transient && e.error.is_none());
    }

    #[test]
    fn a_rate_limit_before_the_skip_test_is_not_forgotten_after_it() {
        // the first call is turned away, the skip test then runs: the contract is still asked again
        let chain = Chain::new(Some((vec![1], 1)), true);
        chain.busy.store(1, Ordering::Relaxed);
        let e = &census(&chain, &Shelf::new(0), &[8], 1)[0];
        assert!(e.wait_skip.is_some() && e.error.is_none(), "{e:?}");
        assert_eq!(e.upgrade[0].needs[0].address, ADMIN);
    }

    #[test]
    fn a_skip_test_turned_away_is_asked_again() {
        let chain = Chain::new(Some((vec![1], 1)), true);
        chain.busy_batches.store(1, Ordering::Relaxed);
        let e = &census(&chain, &Shelf::new(0), &[11], 1)[0];
        assert!(e.error.is_none(), "{e:?}");
        assert_eq!(e.wait_skip.as_ref().unwrap().outcome, Outcome::Skipped);
    }

    #[test]
    fn a_skip_whose_signer_could_not_be_read_is_asked_for_again() {
        let chain = Chain {
            other_key: true,
            ..Chain::new(Some((vec![1], 1)), true)
        };
        let e = &census(&chain, &Shelf::new(0), &[11], 1)[0];
        assert_eq!(e.wait_skip.as_ref().unwrap().needs[1].keys, NOT_READ);
        assert_eq!(e.upgrade[0].needs[0].keys, "1 of 1");
        assert!(e.transient);
    }

    #[test]
    fn a_refused_call_names_nobody() {
        let chain = Chain::new(Some((vec![1], 1)), true);
        let e = &census(&chain, &Shelf::new(0), &[9], 1)[0];
        assert_eq!(e.replaceable, Some(true));
        assert!(e.upgrade.is_empty() && !e.one_key, "{e:?}");
        assert!(chain.simulations.load(Ordering::Relaxed) > 0);
    }

    #[test]
    fn keys_that_can_call_off_an_upgrade_are_asked_for_again_when_not_read() {
        let e = census(&Chain::new(None, true), &Shelf::new(0), &[10], 1).remove(0);
        assert_eq!(e.can_cancel[0].keys, NOT_READ);
        assert!(e.upgrade.is_empty() && e.transient, "{e:?}");
    }

    #[test]
    fn a_simulation_turned_away_is_asked_again() {
        let chain = Chain::new(Some((vec![1], 1)), true);
        chain.busy.store(1, Ordering::Relaxed);
        let e = &census(&chain, &Shelf::new(0), &[1], 1)[0];
        assert!(e.one_key && e.error.is_none() && !e.transient, "{e:?}");
        assert_eq!(chain.simulations.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn an_answer_that_will_not_change_is_not_asked_for_again() {
        let chain = Chain::new(Some((vec![1], 1)), true);
        let shelf = Shelf::new(0);
        let e = &census(&chain, &shelf, &[6], 1)[0];
        assert!(e.error.is_some() && !e.transient);
        assert_eq!(shelf.reads.load(Ordering::Relaxed), 1);
    }
}
