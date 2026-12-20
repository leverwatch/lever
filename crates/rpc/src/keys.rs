//! Builders for the ledger keys Lever reads.

use stellar_xdr::{
    ConfigSettingId, ContractDataDurability, ContractId, Hash, LedgerKey, LedgerKeyConfigSetting,
    LedgerKeyContractCode, LedgerKeyContractData, ScAddress, ScVal,
};

use crate::Error;

pub fn contract_id(strkey: &str) -> Result<ContractId, Error> {
    let c = stellar_strkey::Contract::from_string(strkey)
        .map_err(|_| Error::Address(strkey.to_string()))?;
    Ok(ContractId(Hash(c.0)))
}

pub fn contract_strkey(id: &ContractId) -> String {
    stellar_strkey::Contract(id.0 .0)
        .to_string()
        .as_str()
        .to_string()
}

pub fn contract_instance(id: &ContractId) -> LedgerKey {
    LedgerKey::ContractData(LedgerKeyContractData {
        contract: ScAddress::Contract(id.clone()),
        key: ScVal::LedgerKeyContractInstance,
        durability: ContractDataDurability::Persistent,
    })
}

pub fn contract_code(wasm_hash: &Hash) -> LedgerKey {
    LedgerKey::ContractCode(LedgerKeyContractCode {
        hash: wasm_hash.clone(),
    })
}

pub fn config_setting(id: ConfigSettingId) -> LedgerKey {
    LedgerKey::ConfigSetting(LedgerKeyConfigSetting {
        config_setting_id: id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellar_xdr::{Limits, WriteXdr};

    #[test]
    fn contract_strkey_round_trips() {
        let s = "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4";
        assert_eq!(contract_strkey(&contract_id(s).unwrap()), s);
    }

    #[test]
    fn rejects_account_strkey_as_contract() {
        assert!(contract_id("GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER").is_err());
    }

    #[test]
    fn config_setting_key_matches_known_encoding() {
        // same bytes the CLI and a hand-built request used on 20 Dec 2026
        let k = config_setting(ConfigSettingId::FrozenLedgerKeys);
        assert_eq!(k.to_xdr_base64(Limits::none()).unwrap(), "AAAACAAAABE=");
        let k = config_setting(ConfigSettingId::FreezeBypassTxs);
        assert_eq!(k.to_xdr_base64(Limits::none()).unwrap(), "AAAACAAAABM=");
    }
}
