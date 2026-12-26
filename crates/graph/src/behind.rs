//! Who stands behind a contract that signs for another: a timelock, a multisig, or a contract
//! with an owner. Read from its storage and from the getters such contracts share
//! (`get_role_member`, `get_min_delay`, `get_config`), then followed to the keys.

use serde::Serialize;
use stellar_xdr::{ScMap, ScSymbol, ScVal};

use lever_rpc::{Horizon, Rpc, Transport};

use crate::account::{self, Control};
use crate::report::{is_pending, is_role};
use crate::value::call;
use crate::{fetch_instance, Address, Error};

const MAX_DEPTH: usize = 3;
/// Mainnet closes a ledger about every five seconds; delays kept in ledgers are shown as time.
const LEDGER_SECONDS: u64 = 5;
/// Roles that can start or force an action; cancellers and executors cannot choose one.
const ROLES: &[&str] = &[
    "PROPOSER", "BYPASSER", "ADMIN", "proposer", "bypasser", "admin",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Behind {
    /// `timelock` when it reports a delay, `multisig` when it reports signers, else `contract`.
    pub kind: &'static str,
    pub delay_seconds: Option<u64>,
    /// Fewest signers that can act, and how many there are.
    pub signers: Option<(u32, u32)>,
    pub roles: Vec<BehindRole>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BehindRole {
    pub role: String,
    pub address: String,
    /// `1 of 1`, `locked`, ... for an account; `contract` for a contract.
    pub keys: String,
    /// The role is named as one that acts without the delay.
    pub skips_delay: bool,
    pub behind: Option<Box<Behind>>,
}

pub fn follow<T: Transport>(
    rpc: &Rpc<T>,
    horizon: &Horizon<T>,
    contract: &str,
) -> Result<Behind, Error> {
    walk(rpc, horizon, contract, 0, &mut vec![contract.to_string()])
}

fn walk<T: Transport>(
    rpc: &Rpc<T>,
    horizon: &Horizon<T>,
    contract: &str,
    depth: usize,
    seen: &mut Vec<String>,
) -> Result<Behind, Error> {
    let inst = fetch_instance(rpc, contract)?;
    let mut found: Vec<(String, String)> = inst
        .addresses()
        .filter(|(p, _)| is_role(p) && !is_pending(p))
        .map(|(p, a)| (p.to_string(), a.to_string()))
        .collect();
    for role in ROLES {
        for a in members(rpc, contract, role)? {
            found.push((role.to_string(), a));
        }
    }
    let delay_seconds = match call(rpc, contract, "get_min_delay", vec![])? {
        Ok(ScVal::U32(ledgers)) => Some(u64::from(ledgers) * LEDGER_SECONDS),
        Ok(ScVal::U64(seconds)) => Some(seconds),
        _ => None,
    };
    let signers = match call(rpc, contract, "get_config", vec![])? {
        Ok(ScVal::Map(Some(m))) => signer_quorum(&m),
        _ => None,
    };
    let mut roles: Vec<BehindRole> = Vec::new();
    for (role, address) in found {
        // a contract that administers itself, or one already on the way here, adds nobody
        if seen.contains(&address) || roles.iter().any(|r| r.address == address && r.role == role) {
            continue;
        }
        let (keys, behind) = if address.starts_with('C') {
            seen.push(address.clone());
            let b = if depth + 1 < MAX_DEPTH {
                Some(Box::new(walk(rpc, horizon, &address, depth + 1, seen)?))
            } else {
                None
            };
            ("contract".to_string(), b)
        } else {
            (account_keys(horizon, &address)?, None)
        };
        roles.push(BehindRole {
            skips_delay: role.to_ascii_lowercase().contains("bypass"),
            role,
            address,
            keys,
            behind,
        });
    }
    Ok(Behind {
        kind: if signers.is_some() {
            "multisig"
        } else if delay_seconds.is_some() {
            "timelock"
        } else {
            "contract"
        },
        delay_seconds,
        signers,
        roles,
    })
}

/// Members of a role, for contracts with the usual access control getters.
fn members<T: Transport>(rpc: &Rpc<T>, contract: &str, role: &str) -> Result<Vec<String>, Error> {
    let sym = ScVal::Symbol(ScSymbol(
        role.try_into()
            .map_err(|_| Error::Unexpected(format!("role {role}")))?,
    ));
    let count = match call(rpc, contract, "get_role_member_count", vec![sym.clone()])? {
        Ok(ScVal::U32(n)) => n.min(10),
        _ => return Ok(vec![]),
    };
    let mut out = Vec::new();
    for i in 0..count {
        if let Ok(ScVal::Address(a)) = call(
            rpc,
            contract,
            "get_role_member",
            vec![sym.clone(), ScVal::U32(i)],
        )? {
            out.push(Address::from(&a).to_string());
        }
    }
    Ok(out)
}

pub(crate) fn account_keys<T: Transport>(
    horizon: &Horizon<T>,
    address: &str,
) -> Result<String, Error> {
    Ok(match horizon.account(address)? {
        Some(acc) => match account::control(&acc).contract_calls {
            Control::Keys { needed, of, .. } => format!("{needed} of {of}"),
            Control::Locked => "locked".into(),
        },
        None => "missing account".into(),
    })
}

/// Fewest signers for a grouped multisig: `signers` each in a `group`, `group_quorums` and
/// `group_parents` as one byte per group, group 0 at the root (the ManyChainMultiSig layout).
fn signer_quorum(m: &ScMap) -> Option<(u32, u32)> {
    let get = |map: &ScMap, name: &str| {
        map.iter()
            .find(|e| matches!(&e.key, ScVal::Symbol(s) if s.to_utf8_string_lossy() == name))
            .map(|e| e.val.clone())
    };
    let bytes = |v: Option<ScVal>| match v {
        Some(ScVal::Bytes(b)) => Some(b.to_vec()),
        _ => None,
    };
    let quorums = bytes(get(m, "group_quorums"))?;
    let parents = bytes(get(m, "group_parents"))?;
    let Some(ScVal::Vec(Some(list))) = get(m, "signers") else {
        return None;
    };
    let groups: Vec<usize> = list
        .iter()
        .filter_map(|s| match s {
            ScVal::Map(Some(x)) => match get(x, "group") {
                Some(ScVal::U32(g)) => Some(g as usize),
                _ => None,
            },
            _ => None,
        })
        .collect();
    if groups.is_empty() || groups.len() != list.len() || quorums.len() != parents.len() {
        return None;
    }
    let need = group_need(0, &quorums, &parents, &groups, 0)?;
    Some((need, groups.len() as u32))
}

fn group_need(
    g: usize,
    quorums: &[u8],
    parents: &[u8],
    signer_groups: &[usize],
    depth: usize,
) -> Option<u32> {
    let quorum = usize::from(*quorums.get(g)?);
    if quorum == 0 || depth > 32 {
        return None;
    }
    let mut costs: Vec<u32> = signer_groups
        .iter()
        .filter(|x| **x == g)
        .map(|_| 1)
        .collect();
    for child in 1..quorums.len() {
        if child != g && usize::from(parents[child]) == g {
            costs.extend(group_need(
                child,
                quorums,
                parents,
                signer_groups,
                depth + 1,
            ));
        }
    }
    costs.sort_unstable();
    (costs.len() >= quorum).then(|| costs[..quorum].iter().sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(head: &[u8]) -> Vec<u8> {
        let mut v = head.to_vec();
        v.resize(32, 0);
        v
    }

    #[test]
    fn grouped_quorums_as_read_from_the_chainlink_multisigs() {
        let zero = bytes(&[]);
        // proposer: the root needs one group, and that group needs 4 of its signers
        assert_eq!(group_need(0, &bytes(&[1, 4]), &zero, &[1; 15], 0), Some(4));
        // bypasser: the root needs both groups, 4 signers of one and 1 of the other
        let mixed: Vec<usize> = [vec![1; 9], vec![2; 6]].concat();
        assert_eq!(group_need(0, &bytes(&[2, 4, 1]), &zero, &mixed, 0), Some(5));
        // too few signers can never act
        assert_eq!(group_need(0, &bytes(&[1, 4]), &zero, &[1; 3], 0), None);
    }
}
