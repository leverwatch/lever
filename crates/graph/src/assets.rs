//! Powers over a contract's funds that sit outside the contract: the asset issuer
//! and the asset contract's admin.
//!
//! For a Stellar Asset Contract (soroban-env-host 30.0.1,
//! builtin_contracts/stellar_asset_contract): a contract's balance is the
//! persistent entry `Balance(holder)` holding {amount, authorized, clawback}.
//! The SAC admin (the issuer unless changed with set_admin) can deauthorize any
//! holder, which freezes the balance, but only if the issuer account has
//! AUTH_REVOCABLE. It can claw back a contract's balance only if that
//! balance's own clawback flag is set (copied from the issuer when the
//! balance was created).

use serde::Serialize;

use lever_rpc::{keys, Rpc, Transport};
use stellar_xdr::{
    ContractDataDurability, LedgerEntryData, LedgerKey, LedgerKeyContractData, ScAddress, ScMap,
    ScSymbol, ScVal, ScVec,
};

use crate::{fetch_instance, Address, Error, Executable, Instance, LeafValue};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Balance {
    pub amount: String,
    pub authorized: bool,
    pub clawback: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetInfo {
    /// Storage path in the holder where the token address was found.
    pub path: String,
    pub token: String,
    /// `CODE:ISSUER`, or `native` for XLM.
    pub asset: String,
    pub issuer: Option<String>,
    /// Who can call the SAC's admin functions (set_authorized, clawback, mint).
    pub sac_admin: Option<String>,
    pub balance: Option<Balance>,
}

pub fn issuer_strkey(bytes: &str) -> Option<String> {
    if bytes.len() != 64 {
        return None;
    }
    let mut k = [0u8; 32];
    for (i, b) in k.iter_mut().enumerate() {
        *b = u8::from_str_radix(&bytes[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(
        stellar_strkey::ed25519::PublicKey(k)
            .to_string()
            .as_str()
            .to_string(),
    )
}

fn sym(s: &str) -> ScVal {
    ScVal::Symbol(ScSymbol(s.try_into().expect("short symbol")))
}

pub(crate) fn sc_address(a: &Address) -> Result<ScAddress, Error> {
    match a {
        Address::Contract(c) => Ok(ScAddress::Contract(keys::contract_id(c)?)),
        Address::Account(g) => {
            let pk = stellar_strkey::ed25519::PublicKey::from_string(g)
                .map_err(|_| lever_rpc::Error::Address(g.clone()))?;
            Ok(ScAddress::Account(stellar_xdr::AccountId(
                stellar_xdr::PublicKey::PublicKeyTypeEd25519(stellar_xdr::Uint256(pk.0)),
            )))
        }
        Address::Other(o) => Err(Error::Unexpected(format!("cannot hold a balance: {o}"))),
    }
}

pub fn balance_key(token: &str, holder: &Address) -> Result<LedgerKey, Error> {
    let key = ScVal::Vec(Some(ScVec(
        vec![sym("Balance"), ScVal::Address(sc_address(holder)?)]
            .try_into()
            .expect("two items"),
    )));
    Ok(LedgerKey::ContractData(LedgerKeyContractData {
        contract: ScAddress::Contract(keys::contract_id(token)?),
        key,
        durability: ContractDataDurability::Persistent,
    }))
}

fn map_field<'a>(m: &'a ScMap, name: &str) -> Option<&'a ScVal> {
    m.iter()
        .find(|e| matches!(&e.key, ScVal::Symbol(s) if s.to_utf8_string_lossy() == name))
        .map(|e| &e.val)
}

pub fn read_balance<T: Transport>(
    rpc: &Rpc<T>,
    token: &str,
    holder: &Address,
) -> Result<Option<Balance>, Error> {
    let found = rpc.ledger_entries(&[balance_key(token, holder)?])?;
    let Some(entry) = found.first() else {
        return Ok(None);
    };
    let LedgerEntryData::ContractData(cd) = &entry.data else {
        return Err(Error::Unexpected(format!("balance entry of {token}")));
    };
    let ScVal::Map(Some(m)) = &cd.val else {
        return Err(Error::Unexpected(format!("balance value of {token}")));
    };
    let amount = match map_field(m, "amount") {
        Some(ScVal::I128(n)) => (((n.hi as i128) << 64) | n.lo as i128).to_string(),
        _ => return Err(Error::Unexpected(format!("balance amount of {token}"))),
    };
    let flag = |n| matches!(map_field(m, n), Some(ScVal::Bool(true)));
    Ok(Some(Balance {
        amount,
        authorized: flag("authorized"),
        clawback: flag("clawback"),
    }))
}

/// If `token` is a Stellar Asset Contract, what asset it wraps, who administers
/// it, and the holder's balance entry. `Ok(None)` for any other contract.
pub fn sac_info<T: Transport>(
    rpc: &Rpc<T>,
    path: &str,
    token: &str,
    holder: &Address,
) -> Result<Option<AssetInfo>, Error> {
    let inst: Instance = fetch_instance(rpc, token)?;
    if inst.executable != Executable::StellarAsset {
        return Ok(None);
    }
    let issuer = match inst.get("AssetInfo[1].issuer") {
        Some(LeafValue::Bytes(b)) => issuer_strkey(b),
        _ => None,
    };
    let asset = match (inst.get("AssetInfo[1].asset_code"), &issuer) {
        // AlphaNum4 codes shorter than 4 characters are padded with NUL bytes
        (Some(LeafValue::Text(code)), Some(i)) => format!("{}:{i}", code.trim_end_matches('\0')),
        _ => "native".to_string(),
    };
    let sac_admin = match inst.get("Admin") {
        Some(LeafValue::Address(a)) => Some(a.to_string()),
        _ => None,
    };
    Ok(Some(AssetInfo {
        path: path.to_string(),
        token: token.to_string(),
        asset,
        issuer,
        sac_admin,
        balance: read_balance(rpc, token, holder)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issuer_bytes_to_strkey() {
        // USDC issuer as stored in the USDC SAC's AssetInfo on mainnet
        assert_eq!(
            issuer_strkey("3b9911380efe988ba0a8900eb1cfe44f366f7dbe946bed077240f7f624df15c5")
                .as_deref(),
            Some("GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN")
        );
        assert_eq!(issuer_strkey("abc"), None);
    }
}
