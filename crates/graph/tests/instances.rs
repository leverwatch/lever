//! Instance storage of real mainnet contracts, replayed from fixtures recorded from 20 to 22 Dec 2026.
//! Expected addresses were read separately with `stellar contract read` (CLI 30.0.1).

use lever_graph::{fetch_instance, Address, Executable, LeafValue};
use lever_rpc::{FixtureTransport, Rpc};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/rpc");
const RPC: &str = "https://rpc.lightsail.network";

fn account(s: &str) -> LeafValue {
    LeafValue::Address(Address::Account(s.into()))
}

#[test]
fn aggregator_admin_lives_inside_config() {
    let t = FixtureTransport::replay(DIR);
    let i = fetch_instance(
        &Rpc::new(RPC, &t),
        "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4",
    )
    .unwrap();
    assert_eq!(
        i.executable,
        Executable::Wasm {
            hash: "72138d720c2d89831906a5f6e88dcf832abda02125fa32e9f0ebf1714041901f".into()
        }
    );
    assert_eq!(
        i.get("Config.admin"),
        Some(&account(
            "GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER"
        ))
    );
}

#[test]
fn aquarius_router_has_separate_role_addresses() {
    let t = FixtureTransport::replay(DIR);
    let i = fetch_instance(
        &Rpc::new(RPC, &t),
        "CBQDHNBFBZYE4MKPWBSJOPIYLW4SFSXAXUTSXJN76GNKYVYPCKWC6QUK",
    )
    .unwrap();
    assert_eq!(
        i.get("Admin"),
        Some(&account(
            "GAV5FBMKD2ZF4X2MGWDNQYUP7KFL7MRM6HZBY7HKQLB4BRHSCCX5J6VS"
        ))
    );
    assert_eq!(
        i.get("EmergencyAdmin"),
        Some(&account(
            "GCGZ6E5RBUKLNB4VZ5RC65C4QMBSBJ3COVRRJCWAMCXJC36LB7YYWEKM"
        ))
    );
    assert_eq!(
        i.get("PauseAdmin"),
        Some(&account(
            "GA6MA665XVKHTQUZVSMUKUPGT7OREJNCLAZ5ZEH5CXPKYTWFJKZ3YSEK"
        ))
    );
    assert_eq!(i.get("EmergencyMode"), Some(&LeafValue::Bool(false)));
    assert_eq!(i.get("UpgradeDeadline"), Some(&LeafValue::Int("0".into())));
}

#[test]
fn blend_pool_admin_and_oracle() {
    let t = FixtureTransport::replay(DIR);
    let i = fetch_instance(
        &Rpc::new(RPC, &t),
        "CAJJZSGMMM3PD7N33TAPHGBUGTB43OC73HVIK2L2G6BNGGGYOSSYBXBD",
    )
    .unwrap();
    assert_eq!(
        i.get("Admin"),
        Some(&account(
            "GAX2VVWVHU5YQY5J3NJBXKHI3FFKZN54BE6GRJCWSIKSBZTQWJJNJMPC"
        ))
    );
    assert_eq!(
        i.get("Config.oracle"),
        Some(&LeafValue::Address(Address::Contract(
            "CCVTVW2CVA7JLH4ROQGP3CU4T3EXVCK66AZGSM4MUQPXAI4QHCZPOATS".into()
        )))
    );
    assert_eq!(i.get("Name"), Some(&LeafValue::Text("Fixed".into())));
}

#[test]
fn defindex_factory_admin() {
    let t = FixtureTransport::replay(DIR);
    let i = fetch_instance(
        &Rpc::new(RPC, &t),
        "CDKFHFJIET3A73A2YN4KV7NSV32S6YGQMUFH3DNJXLBWL4SKEGVRNFKI",
    )
    .unwrap();
    assert_eq!(
        i.get("Admin"),
        Some(&account(
            "GAJZKZVWJ237N23KAGBRIFNVE7KOUF27OTIKQPXF3TIJEGYM776WL35P"
        ))
    );
    assert_eq!(i.get("TotalVaults"), Some(&LeafValue::Int("144".into())));
}

#[test]
fn blend_backstop_holds_only_contract_addresses() {
    let t = FixtureTransport::replay(DIR);
    let i = fetch_instance(
        &Rpc::new(RPC, &t),
        "CCS4AZ5ORM6VLLPJTJUFRNXWBMHOO3L5WHHRPL2ZMILE35ZDMQFHOQMJ",
    )
    .unwrap();
    let paths: Vec<&str> = i.addresses().map(|(p, _)| p).collect();
    assert_eq!(
        paths,
        ["BLNDTkn", "BToken", "Emitter", "PoolFact", "USDCTkn"]
    );
    assert!(i
        .addresses()
        .all(|(_, a)| matches!(a, Address::Contract(_))));
}

#[test]
fn unknown_contract_is_a_clear_error() {
    let t = FixtureTransport::replay(DIR);
    // Lever's testnet test contract is never requested from the mainnet RPC, so replay fails before any network call
    let err = fetch_instance(
        &Rpc::new(RPC, &t),
        "CCQWCWPQGLMNYENWCM7OC2XPVY4QOCAPBB46M44O6K57HIDOVFT4X6AW",
    )
    .unwrap_err();
    assert!(err.to_string().contains("no recorded response"), "{err}");
}
