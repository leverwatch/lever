//! A contract's instance: which code it runs and what its instance storage holds.
//!
//! Admin addresses are rarely top-level keys. They sit inside structs stored
//! under enum keys (`[Config] -> {admin: G...}`) or in vectors of roles, so we
//! walk the whole value and record every leaf with the path that reached it.

use lever_rpc::{keys, Rpc, Transport};
use stellar_xdr::{ContractExecutable, LedgerEntryData, ScVal};

use crate::{Address, Error};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Executable {
    Wasm {
        hash: String,
    },
    /// A built-in Stellar Asset Contract: its powers come from the issuer account.
    StellarAsset,
    /// Protocol 28 shared executable: the code is whatever `owner` stores under `tag`.
    ExternalRef {
        owner: Address,
        tag: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeafValue {
    Address(Address),
    Bool(bool),
    /// Any integer type, as text so i128 and u256 fit.
    Int(String),
    Text(String),
    Bytes(String),
    Void,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaf {
    /// e.g. `Config.admin`, `EmPauseAdmins[0]`, `Role(admin)`
    pub path: String,
    pub value: LeafValue,
}

#[derive(Debug, Clone)]
pub struct Instance {
    pub contract: Address,
    pub executable: Executable,
    pub leaves: Vec<Leaf>,
    pub last_modified_ledger: u32,
}

impl Instance {
    pub fn addresses(&self) -> impl Iterator<Item = (&str, &Address)> {
        self.leaves.iter().filter_map(|l| match &l.value {
            LeafValue::Address(a) => Some((l.path.as_str(), a)),
            _ => None,
        })
    }

    pub fn get(&self, path: &str) -> Option<&LeafValue> {
        self.leaves
            .iter()
            .find(|l| l.path == path)
            .map(|l| &l.value)
    }
}

pub fn fetch_instance<T: Transport>(rpc: &Rpc<T>, contract: &str) -> Result<Instance, Error> {
    let id = keys::contract_id(contract)?;
    let entries = rpc.ledger_entries(&[keys::contract_instance(&id)])?;
    let entry = entries
        .first()
        .ok_or_else(|| Error::NoInstance(contract.to_string()))?;
    instance_from_entry(contract, entry)
}

/// Many instances in a few requests (200 keys each); a contract without one is an error in its slot.
pub fn fetch_instances<T: Transport>(
    rpc: &Rpc<T>,
    contracts: &[String],
) -> Result<Vec<Result<Instance, Error>>, Error> {
    let mut keys_list = Vec::new();
    for c in contracts {
        keys_list.push(keys::contract_instance(&keys::contract_id(c)?));
    }
    let entries = rpc.ledger_entries(&keys_list)?;
    let mut by_contract = std::collections::HashMap::new();
    for e in &entries {
        if let LedgerEntryData::ContractData(cd) = &e.data {
            by_contract.insert(Address::from(&cd.contract).to_string(), e);
        }
    }
    Ok(contracts
        .iter()
        .map(|c| match by_contract.get(c) {
            Some(e) => instance_from_entry(c, e),
            None => Err(Error::NoInstance(c.clone())),
        })
        .collect())
}

pub fn instance_from_entry(contract: &str, entry: &lever_rpc::Entry) -> Result<Instance, Error> {
    let LedgerEntryData::ContractData(cd) = &entry.data else {
        return Err(Error::Unexpected(contract.to_string()));
    };
    let ScVal::ContractInstance(inst) = &cd.val else {
        return Err(Error::Unexpected(contract.to_string()));
    };
    let executable = match &inst.executable {
        ContractExecutable::Wasm(h) => Executable::Wasm { hash: hex(&h.0) },
        ContractExecutable::StellarAsset => Executable::StellarAsset,
        ContractExecutable::ExternalRef(r) => Executable::ExternalRef {
            owner: Address::from(&r.executable_owner),
            tag: r.tag.to_utf8_string_lossy(),
        },
    };
    let mut leaves = Vec::new();
    for e in inst.storage.iter().flat_map(|m| m.iter()) {
        walk(&key_path(&e.key), &e.val, &mut leaves);
    }
    Ok(Instance {
        contract: Address::Contract(contract.to_string()),
        executable,
        leaves,
        last_modified_ledger: entry.last_modified_ledger,
    })
}

/// Reads one persistent entry from a contract's own storage, as leaves under `name`.
pub fn read_persistent<T: Transport>(
    rpc: &Rpc<T>,
    contract: &str,
    key: ScVal,
    name: &str,
) -> Result<Option<Vec<Leaf>>, Error> {
    let lk = stellar_xdr::LedgerKey::ContractData(stellar_xdr::LedgerKeyContractData {
        contract: stellar_xdr::ScAddress::Contract(keys::contract_id(contract)?),
        key,
        durability: stellar_xdr::ContractDataDurability::Persistent,
    });
    let found = rpc.ledger_entries(&[lk])?;
    let Some(entry) = found.first() else {
        return Ok(None);
    };
    let LedgerEntryData::ContractData(cd) = &entry.data else {
        return Err(Error::Unexpected(format!("{contract} {name}")));
    };
    let mut out = Vec::new();
    walk(name, &cd.val, &mut out);
    Ok(Some(out))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Renders a storage key the way contract code names it: `Admin`, `Config`,
/// `Role(admin)`, `Balance(G...)`, or `role=pauser` for map-shaped keys.
pub fn key_path(k: &ScVal) -> String {
    match k {
        ScVal::Vec(Some(v)) if !v.is_empty() => {
            let head = key_path(&v[0]);
            if v.len() == 1 {
                head
            } else {
                let args: Vec<String> = v[1..].iter().map(key_path).collect();
                format!("{head}({})", args.join(", "))
            }
        }
        ScVal::Map(Some(m)) if !m.is_empty() => m
            .iter()
            .map(|e| format!("{}={}", key_path(&e.key), key_path(&e.val)))
            .collect::<Vec<_>>()
            .join(","),
        // a String key is quoted so it never reads the same as a Symbol key
        ScVal::String(s) => format!("{:?}", s.to_utf8_string_lossy()),
        other => match leaf_value(other) {
            Some(LeafValue::Address(a)) => a.to_string(),
            Some(LeafValue::Bool(b)) => b.to_string(),
            Some(LeafValue::Int(s) | LeafValue::Text(s) | LeafValue::Bytes(s)) => s,
            Some(LeafValue::Void) => "()".into(),
            None => "...".into(),
        },
    }
}

fn leaf_value(v: &ScVal) -> Option<LeafValue> {
    Some(match v {
        ScVal::Address(a) => LeafValue::Address(Address::from(a)),
        ScVal::Bool(b) => LeafValue::Bool(*b),
        ScVal::Void => LeafValue::Void,
        ScVal::U32(n) => LeafValue::Int(n.to_string()),
        ScVal::I32(n) => LeafValue::Int(n.to_string()),
        ScVal::U64(n) => LeafValue::Int(n.to_string()),
        ScVal::I64(n) => LeafValue::Int(n.to_string()),
        ScVal::Timepoint(n) => LeafValue::Int(n.0.to_string()),
        ScVal::Duration(n) => LeafValue::Int(n.0.to_string()),
        ScVal::U128(n) => LeafValue::Int((((n.hi as u128) << 64) | n.lo as u128).to_string()),
        ScVal::I128(n) => LeafValue::Int((((n.hi as i128) << 64) | n.lo as i128).to_string()),
        ScVal::Symbol(s) => LeafValue::Text(s.to_utf8_string_lossy()),
        ScVal::String(s) => LeafValue::Text(s.to_utf8_string_lossy()),
        ScVal::Bytes(b) => LeafValue::Bytes(hex(b.as_slice())),
        ScVal::U256(n) => LeafValue::Text(format!(
            "u256 0x{:016x}{:016x}{:016x}{:016x}",
            n.hi_hi, n.hi_lo, n.lo_hi, n.lo_lo
        )),
        ScVal::I256(n) => LeafValue::Text(format!(
            "i256 0x{:016x}{:016x}{:016x}{:016x}",
            n.hi_hi as u64, n.hi_lo, n.lo_hi, n.lo_lo
        )),
        _ => return None,
    })
}

fn walk(path: &str, v: &ScVal, out: &mut Vec<Leaf>) {
    match v {
        ScVal::Map(Some(m)) => {
            for e in m.iter() {
                let child = format!("{path}.{}", key_path(&e.key));
                walk(&child, &e.val, out);
            }
        }
        ScVal::Vec(Some(items)) => {
            for (i, item) in items.iter().enumerate() {
                walk(&format!("{path}[{i}]"), item, out);
            }
        }
        other => {
            if let Some(value) = leaf_value(other) {
                out.push(Leaf {
                    path: path.to_string(),
                    value,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellar_xdr::{ScMap, ScMapEntry, ScSymbol, ScVec};

    fn sym(s: &str) -> ScVal {
        ScVal::Symbol(ScSymbol(s.try_into().unwrap()))
    }

    #[test]
    fn string_and_symbol_keys_render_differently() {
        let symbol = ScVal::Vec(Some(ScVec(
            vec![sym("Role"), sym("admin")].try_into().unwrap(),
        )));
        let string = ScVal::Vec(Some(ScVec(
            vec![
                sym("Role"),
                ScVal::String(stellar_xdr::ScString("admin".try_into().unwrap())),
            ]
            .try_into()
            .unwrap(),
        )));
        assert_eq!(key_path(&symbol), "Role(admin)");
        assert_eq!(key_path(&string), "Role(\"admin\")");
        let big = ScVal::U256(stellar_xdr::UInt256Parts {
            hi_hi: 0,
            hi_lo: 0,
            lo_hi: 0,
            lo_lo: 5,
        });
        assert!(
            leaf_value(&big).is_some(),
            "256-bit values are kept, not dropped"
        );
    }

    #[test]
    fn paths_through_enum_keys_maps_and_vectors() {
        let key = ScVal::Vec(Some(ScVec(
            vec![sym("Role"), sym("pause")].try_into().unwrap(),
        )));
        assert_eq!(key_path(&key), "Role(pause)");

        let val = ScVal::Map(Some(ScMap(
            vec![
                ScMapEntry {
                    key: sym("paused"),
                    val: ScVal::Bool(true),
                },
                ScMapEntry {
                    key: sym("fees"),
                    val: ScVal::Vec(Some(ScVec(
                        vec![ScVal::U32(30), ScVal::U32(5)].try_into().unwrap(),
                    ))),
                },
            ]
            .try_into()
            .unwrap(),
        )));
        let mut out = Vec::new();
        walk("Config", &val, &mut out);
        let got: Vec<(&str, &LeafValue)> =
            out.iter().map(|l| (l.path.as_str(), &l.value)).collect();
        assert_eq!(
            got,
            [
                ("Config.paused", &LeafValue::Bool(true)),
                ("Config.fees[0]", &LeafValue::Int("30".into())),
                ("Config.fees[1]", &LeafValue::Int("5".into())),
            ]
        );
    }

    #[test]
    fn map_shaped_keys_name_their_role() {
        // the USDC asset admin on mainnet stores roles under keys like {role: pauser}
        let key = ScVal::Map(Some(ScMap(
            vec![ScMapEntry {
                key: sym("role"),
                val: sym("pauser"),
            }]
            .try_into()
            .unwrap(),
        )));
        assert_eq!(key_path(&key), "role=pauser");
        let nested = ScVal::Vec(Some(ScVec(vec![sym("Grant"), key].try_into().unwrap())));
        assert_eq!(key_path(&nested), "Grant(role=pauser)");
    }

    #[test]
    fn i128_and_u128_keep_their_full_value() {
        use stellar_xdr::{Int128Parts, UInt128Parts};
        let big = ScVal::U128(UInt128Parts { hi: 1, lo: 0 });
        assert_eq!(
            leaf_value(&big),
            Some(LeafValue::Int("18446744073709551616".into()))
        );
        let neg = ScVal::I128(Int128Parts {
            hi: -1,
            lo: u64::MAX,
        });
        assert_eq!(leaf_value(&neg), Some(LeafValue::Int("-1".into())));
    }
}
