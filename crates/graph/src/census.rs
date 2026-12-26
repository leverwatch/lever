//! A wide, lighter pass over many contracts: can each one replace its own code, and whose
//! signature does that take? Instances are read in batches and each Wasm once; only the
//! functions that replace code are simulated. Full reports stay with the mapped contracts.

use std::collections::HashMap;
use std::sync::Mutex;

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
        std::thread::sleep(std::time::Duration::from_secs(10));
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
