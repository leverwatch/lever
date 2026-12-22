//! Replays mainnet responses recorded from 20 to 22 Dec 2026 (see examples/record_fixtures.rs).

use lever_rpc::{keys, FixtureTransport, Horizon, Rpc};
use stellar_xdr::{
    ConfigSettingEntry, ConfigSettingId, ContractExecutable, LedgerEntryData, LedgerKey, Limits,
    PublicKey, ReadXdr, ScAddress, ScVal,
};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/rpc");
const RPC: &str = "https://rpc.lightsail.network";
const HORIZON: &str = "https://horizon.stellar.org";

fn account_strkey(pk: &PublicKey) -> String {
    let PublicKey::PublicKeyTypeEd25519(k) = pk;
    stellar_strkey::ed25519::PublicKey(k.0)
        .to_string()
        .as_str()
        .to_string()
}

#[test]
fn reads_cap77_frozen_keys_and_bypass_list() {
    let t = FixtureTransport::replay(DIR);
    let entries = Rpc::new(RPC, &t)
        .ledger_entries(&[
            keys::config_setting(ConfigSettingId::FrozenLedgerKeys),
            keys::config_setting(ConfigSettingId::FreezeBypassTxs),
        ])
        .unwrap();
    assert_eq!(entries.len(), 2);

    let frozen = entries
        .iter()
        .find_map(|e| match &e.data {
            LedgerEntryData::ConfigSetting(ConfigSettingEntry::FrozenLedgerKeys(f)) => {
                Some((f, e.last_modified_ledger))
            }
            _ => None,
        })
        .expect("frozen keys entry");
    assert_eq!(frozen.1, 65_273_932);
    let accounts: Vec<String> = frozen
        .0
        .keys
        .iter()
        .map(
            |k| match LedgerKey::from_xdr(k.0.as_slice(), Limits::none()).unwrap() {
                LedgerKey::Account(a) => account_strkey(&a.account_id.0),
                other => panic!("unexpected frozen key {other:?}"),
            },
        )
        .collect();
    assert_eq!(
        accounts,
        [
            "GATDQL767ZM2JQTBEG4BQ5WKOQNGAGWZDUN4GYT2UINPEU3RT2UAMVZH",
            "GBO7VUL2TOKPWFAWKATIW7K3QYA7WQ63VDY5CAE6AFUUX6BHZBOC2WXC",
            "GCJOPSQNJDUYMWVJ3U7LYWWHM4N7NPWNF3RTOHB76PA67NH6DLWODES4",
            "GDXYRI6IONQA5YTGRLQ6O3FGJ2BWXPJTTQPUXFPSEXSRKBZLFKMZSOLP",
        ]
    );

    let bypass = entries.iter().find_map(|e| match &e.data {
        LedgerEntryData::ConfigSetting(ConfigSettingEntry::FreezeBypassTxs(b)) => Some(b),
        _ => None,
    });
    assert!(bypass.expect("bypass entry").tx_hashes.is_empty());
}

#[test]
fn reads_contract_instance_admin() {
    let t = FixtureTransport::replay(DIR);
    let id = keys::contract_id("CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4").unwrap();
    let entries = Rpc::new(RPC, &t)
        .ledger_entries(&[keys::contract_instance(&id)])
        .unwrap();
    let LedgerEntryData::ContractData(cd) = &entries[0].data else {
        panic!("not contract data")
    };
    let ScVal::ContractInstance(inst) = &cd.val else {
        panic!("not an instance")
    };

    let ContractExecutable::Wasm(hash) = &inst.executable else {
        panic!("not wasm")
    };
    let hex: String = hash.0.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(
        hex,
        "72138d720c2d89831906a5f6e88dcf832abda02125fa32e9f0ebf1714041901f"
    );

    // the admin is a field of the Config map stored under the key [Config]
    let storage = inst.storage.as_ref().expect("instance storage");
    let config = storage
        .iter()
        .find(|e| match &e.key {
            ScVal::Vec(Some(v)) => {
                matches!(v.first(), Some(ScVal::Symbol(s)) if s.to_utf8_string_lossy() == "Config")
            }
            _ => false,
        })
        .expect("Config key");
    let ScVal::Map(Some(fields)) = &config.val else {
        panic!("Config is not a map")
    };
    let admin = fields
        .iter()
        .find(|f| matches!(&f.key, ScVal::Symbol(s) if s.to_utf8_string_lossy() == "admin"))
        .expect("admin field");
    let ScVal::Address(ScAddress::Account(acc)) = &admin.val else {
        panic!("admin is not an account")
    };
    assert_eq!(
        account_strkey(&acc.0),
        "GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER"
    );
}

#[test]
fn reads_signers_and_thresholds() {
    let t = FixtureTransport::replay(DIR);
    let h = Horizon::new(HORIZON, &t);

    let single = h
        .account("GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER")
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            single.thresholds.low,
            single.thresholds.med,
            single.thresholds.high
        ),
        (0, 0, 0)
    );
    assert_eq!(single.signers.len(), 1);
    assert_eq!(single.signers[0].weight, 1);

    let locked = h
        .account("GAX2VVWVHU5YQY5J3NJBXKHI3FFKZN54BE6GRJCWSIKSBZTQWJJNJMPC")
        .unwrap()
        .unwrap();
    assert_eq!(locked.signers.len(), 1);
    assert_eq!(locked.signers[0].weight, 0);

    let multisig = h
        .account("GAV5FBMKD2ZF4X2MGWDNQYUP7KFL7MRM6HZBY7HKQLB4BRHSCCX5J6VS")
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            multisig.thresholds.low,
            multisig.thresholds.med,
            multisig.thresholds.high
        ),
        (2, 2, 2)
    );
    assert_eq!(multisig.signers.iter().filter(|s| s.weight == 1).count(), 3);
}

#[test]
fn rejects_malformed_account_ids_before_any_request() {
    let t = FixtureTransport::replay(DIR);
    let err = Horizon::new(HORIZON, &t)
        .account("not-an-account")
        .unwrap_err();
    assert!(matches!(err, lever_rpc::Error::Address(_)), "{err}");
}
