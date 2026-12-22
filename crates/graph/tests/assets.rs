//! Asset-contract reads against recorded mainnet responses (20 to 22 Dec 2026).

use lever_graph::{assets, Address};
use lever_rpc::{FixtureTransport, Rpc};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/rpc");

#[test]
fn aquarius_router_aqua_balance_entry() {
    let t = FixtureTransport::replay(DIR);
    let rpc = Rpc::new("https://rpc.lightsail.network", &t);
    let holder =
        Address::Contract("CBQDHNBFBZYE4MKPWBSJOPIYLW4SFSXAXUTSXJN76GNKYVYPCKWC6QUK".into());
    let info = assets::sac_info(
        &rpc,
        "RewardToken",
        "CAUIKL3IYGMERDRUN6YSCLWVAKIFG5Q4YJHUKM4S4NJZQIA3BAS6OJPK",
        &holder,
    )
    .unwrap()
    .expect("AQUA is a Stellar Asset Contract");
    assert_eq!(
        info.asset,
        "AQUA:GBNZILSTVQZ4R7IKQDGHYGY2QXL5QOFJYQMXPKWRRM5PAV7Y4M67AQUA"
    );
    let b = info.balance.expect("router holds AQUA");
    assert!(b.authorized);
    assert!(!b.clawback);
}

#[test]
fn usdc_sac_admin_is_a_contract_not_the_issuer() {
    let t = FixtureTransport::replay(DIR);
    let rpc = Rpc::new("https://rpc.lightsail.network", &t);
    let holder =
        Address::Contract("CCS4AZ5ORM6VLLPJTJUFRNXWBMHOO3L5WHHRPL2ZMILE35ZDMQFHOQMJ".into());
    let info = assets::sac_info(
        &rpc,
        "USDCTkn",
        "CCW67TSZV3SSS2HXMBQ5JFGCKJNXKZM7UQUWUZPUTHXSTZLEO7SJMI75",
        &holder,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        info.issuer.as_deref(),
        Some("GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN")
    );
    assert_eq!(
        info.sac_admin.as_deref(),
        Some("CCPLJV7AKKFIE4LXFVUWZXDI2HNLEC7U3CQHAMVDLYHQFGMGVTCR4D5W")
    );
}

#[test]
fn non_asset_contracts_are_not_assets() {
    let t = FixtureTransport::replay(DIR);
    let rpc = Rpc::new("https://rpc.lightsail.network", &t);
    let holder =
        Address::Contract("CCS4AZ5ORM6VLLPJTJUFRNXWBMHOO3L5WHHRPL2ZMILE35ZDMQFHOQMJ".into());
    // the backstop's Emitter is an ordinary contract
    let r = assets::sac_info(
        &rpc,
        "Emitter",
        "CCOQM6S7ICIUWA225O5PSJWUBEMXGFSSW2PQFO6FP4DQEKMS5DASRGRR",
        &holder,
    )
    .unwrap();
    assert!(r.is_none());
}
