//! Manifest declarations on the Lever registry (leverwatch/lever-contracts).
//!
//! The registry stores, per (contract, signer), the hash of a manifest the
//! signer vouches for. It cannot tell whether the signer has any power over
//! the contract, so Lever only asks about signers that hold a role in the
//! contract's power map. A declaration from anyone else is never looked up.

use serde::Serialize;

use lever_rpc::{keys, Rpc, Transport};
use stellar_xdr::{
    ContractDataDurability, LedgerEntryData, LedgerKey, LedgerKeyContractData, ScAddress, ScSymbol,
    ScVal, ScVec,
};

use crate::{Address, Error};

/// The registry Lever deployed on testnet on 20 Dec 2026 (lever-contracts deployments/testnet.json).
pub const TESTNET_REGISTRY: &str = "CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Declaration {
    pub signer: String,
    /// The role the signer holds in the contract, e.g. `Config.admin`.
    pub role: String,
    pub manifest_hash: String,
    pub uri: String,
    pub declared_ledger: u32,
    /// Whether the hash equals the manifest file being checked.
    pub matches_file: bool,
}

fn key(registry: &str, contract: &Address, signer: &Address) -> Result<LedgerKey, Error> {
    let k = ScVal::Vec(Some(ScVec(
        vec![
            ScVal::Symbol(ScSymbol("Manifest".try_into().expect("short"))),
            ScVal::Address(crate::assets::sc_address(contract)?),
            ScVal::Address(crate::assets::sc_address(signer)?),
        ]
        .try_into()
        .expect("three items"),
    )));
    Ok(LedgerKey::ContractData(LedgerKeyContractData {
        contract: ScAddress::Contract(keys::contract_id(registry)?),
        key: k,
        durability: ContractDataDurability::Persistent,
    }))
}

fn field<'a>(m: &'a stellar_xdr::ScMap, name: &str) -> Option<&'a ScVal> {
    m.iter()
        .find(|e| matches!(&e.key, ScVal::Symbol(s) if s.to_utf8_string_lossy() == name))
        .map(|e| &e.val)
}

/// Declarations for `contract` by each role holder in `roles` (path, address),
/// read in one request from the registry on `registry_rpc`'s network.
pub fn read<T: Transport>(
    registry_rpc: &Rpc<T>,
    registry: &str,
    contract: &Address,
    roles: &[(String, Address)],
    file_sha256: &str,
) -> Result<Vec<Declaration>, Error> {
    let mut keys = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for (_, a) in roles {
        // one address can hold several roles; ask about it once
        if seen.insert(a.to_string()) {
            keys.push(key(registry, contract, a)?);
        }
    }
    let mut out = Vec::new();
    for entry in registry_rpc.ledger_entries(&keys)? {
        let (LedgerKey::ContractData(k), LedgerEntryData::ContractData(d)) =
            (&entry.key, &entry.data)
        else {
            continue;
        };
        let ScVal::Vec(Some(parts)) = &k.key else {
            continue;
        };
        let Some(ScVal::Address(signer)) = parts.get(2) else {
            continue;
        };
        let signer = Address::from(signer);
        let ScVal::Map(Some(m)) = &d.val else {
            continue;
        };
        let hash = match field(m, "manifest_hash") {
            Some(ScVal::Bytes(b)) => b.iter().map(|x| format!("{x:02x}")).collect::<String>(),
            _ => continue,
        };
        let uri = match field(m, "uri") {
            Some(ScVal::String(s)) => s.to_utf8_string_lossy(),
            _ => String::new(),
        };
        let declared_ledger = match field(m, "declared_ledger") {
            Some(ScVal::U32(n)) => *n,
            _ => 0,
        };
        let role = roles
            .iter()
            .filter(|(_, a)| *a == signer)
            .map(|(p, _)| p.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        out.push(Declaration {
            matches_file: hash == file_sha256,
            signer: signer.to_string(),
            role,
            manifest_hash: hash,
            uri,
            declared_ledger,
        });
    }
    Ok(out)
}
