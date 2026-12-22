//! CAP-77 quorum freeze: ledger keys tier-1 validators have frozen by network
//! vote (config setting 17) and transactions allowed through anyway (setting 19).
//! Setting IDs from stellar-xdr 30.0.0 ConfigSettingId.

use serde::Serialize;

use lever_rpc::{keys, Rpc, Transport};
use stellar_xdr::{
    ConfigSettingEntry, ConfigSettingId, LedgerEntryData, LedgerKey, Limits, ReadXdr, ScAddress,
};

use crate::{Address, Error};

#[derive(Debug, Clone, Default)]
pub struct NetworkFreeze {
    pub frozen: Vec<LedgerKey>,
    pub bypass_txs: usize,
    pub last_modified_ledger: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FreezeView {
    pub frozen_keys_on_network: usize,
    pub bypass_txs: usize,
    /// Frozen keys that belong to this contract or to an address holding a role in it.
    pub touching_this: Vec<String>,
    /// False when the settings could not be read: the counts above then mean nothing.
    pub read: bool,
    pub error: Option<String>,
}

impl FreezeView {
    pub fn unread(error: String) -> Self {
        FreezeView {
            frozen_keys_on_network: 0,
            bypass_txs: 0,
            touching_this: Vec::new(),
            read: false,
            error: Some(error),
        }
    }
}

pub fn fetch_freeze<T: Transport>(rpc: &Rpc<T>) -> Result<NetworkFreeze, Error> {
    let entries = rpc.ledger_entries(&[
        keys::config_setting(ConfigSettingId::FrozenLedgerKeys),
        keys::config_setting(ConfigSettingId::FreezeBypassTxs),
    ])?;
    let mut out = NetworkFreeze::default();
    for e in entries {
        match e.data {
            LedgerEntryData::ConfigSetting(ConfigSettingEntry::FrozenLedgerKeys(f)) => {
                out.last_modified_ledger = Some(e.last_modified_ledger);
                for k in f.keys.iter() {
                    out.frozen.push(
                        LedgerKey::from_xdr(k.0.as_slice(), Limits::none())
                            .map_err(|err| Error::Unexpected(format!("frozen key: {err}")))?,
                    );
                }
            }
            LedgerEntryData::ConfigSetting(ConfigSettingEntry::FreezeBypassTxs(b)) => {
                out.bypass_txs = b.tx_hashes.len();
            }
            _ => {}
        }
    }
    Ok(out)
}

/// The address a frozen key belongs to, if it is an account, a trustline, or contract data.
fn owner_of(k: &LedgerKey) -> Option<(Address, &'static str)> {
    let from = |a: &ScAddress| Address::from(a);
    match k {
        LedgerKey::Account(a) => Some((from(&ScAddress::Account(a.account_id.clone())), "account")),
        LedgerKey::Trustline(t) => {
            Some((from(&ScAddress::Account(t.account_id.clone())), "trustline"))
        }
        LedgerKey::ContractData(d) => {
            // a frozen token balance belongs to the holder, not the token contract
            if let stellar_xdr::ScVal::Vec(Some(v)) = &d.key {
                if let [stellar_xdr::ScVal::Symbol(s), stellar_xdr::ScVal::Address(holder)] =
                    v.as_slice()
                {
                    if s.to_utf8_string_lossy() == "Balance" {
                        return Some((from(holder), "token balance"));
                    }
                }
            }
            Some((from(&d.contract), "contract data"))
        }
        _ => None,
    }
}

impl NetworkFreeze {
    pub fn view(&self, contract: &Address, roles: &[Address]) -> FreezeView {
        let touching_this = self
            .frozen
            .iter()
            .filter_map(owner_of)
            .filter(|(owner, _)| owner == contract || roles.contains(owner))
            .map(|(owner, what)| format!("{what} of {owner}"))
            .collect();
        FreezeView {
            frozen_keys_on_network: self.frozen.len(),
            bypass_txs: self.bypass_txs,
            touching_this,
            read: true,
            error: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::balance_key;
    use stellar_xdr::{AccountId, LedgerKeyAccount, PublicKey, Uint256};

    const FROZEN: &str = "GATDQL767ZM2JQTBEG4BQ5WKOQNGAGWZDUN4GYT2UINPEU3RT2UAMVZH";
    const USDC_SAC: &str = "CCW67TSZV3SSS2HXMBQ5JFGCKJNXKZM7UQUWUZPUTHXSTZLEO7SJMI75";
    const POOL: &str = "CAJJZSGMMM3PD7N33TAPHGBUGTB43OC73HVIK2L2G6BNGGGYOSSYBXBD";

    fn account_key(g: &str) -> LedgerKey {
        let pk = stellar_strkey::ed25519::PublicKey::from_string(g).unwrap();
        LedgerKey::Account(LedgerKeyAccount {
            account_id: AccountId(PublicKey::PublicKeyTypeEd25519(Uint256(pk.0))),
        })
    }

    #[test]
    fn frozen_role_account_is_reported() {
        let f = NetworkFreeze {
            frozen: vec![account_key(FROZEN)],
            ..Default::default()
        };
        let v = f.view(
            &Address::Contract(POOL.into()),
            &[Address::Account(FROZEN.into())],
        );
        assert_eq!(v.touching_this, [format!("account of {FROZEN}")]);
        let v = f.view(&Address::Contract(POOL.into()), &[]);
        assert!(v.touching_this.is_empty());
    }

    #[test]
    fn frozen_token_balance_belongs_to_the_holder() {
        let key = balance_key(USDC_SAC, &Address::Contract(POOL.into())).unwrap();
        let f = NetworkFreeze {
            frozen: vec![key],
            ..Default::default()
        };
        let v = f.view(&Address::Contract(POOL.into()), &[]);
        assert_eq!(v.touching_this, [format!("token balance of {POOL}")]);
        // the token contract itself is not what was frozen
        assert!(f
            .view(&Address::Contract(USDC_SAC.into()), &[])
            .touching_this
            .is_empty());
    }
}
