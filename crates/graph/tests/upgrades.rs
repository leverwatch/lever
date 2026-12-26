//! Authorizers of two real mainnet upgrade transactions (envelopes read from Horizon on
//! 26 Dec 2026): a smart wallet replacing its own code with a Protocol 30 `address_v2`
//! credential, and a governance vote whose contract then made the upgrade.

use lever_graph::upgrades::authorizers;

fn envelope(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/../../fixtures/horizon/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
    .trim()
    .to_string()
}

#[test]
fn a_smart_wallet_authorizes_its_own_upgrade() {
    let (auth, called) = authorizers(
        &envelope("upgrade-smart-wallet-envelope.b64"),
        "GBFHQ64M7YMTEF3RTWLK2KV4G2XVZCR5ZFXG2ET3ICKP7IMREX6AK6GM",
    )
    .unwrap();
    let wallet = "CCIJJXRLOA4PTFR4M5MIHAXZQIJKM2LW2356IYCW5KYAZJSLDWPFIZL5";
    assert_eq!(auth, vec![wallet.to_string()]);
    assert_eq!(called, vec![wallet.to_string()]);
}

#[test]
fn a_vote_calls_the_governance_contract() {
    let (_, called) =
        authorizers(&envelope("upgrade-governance-vote-envelope.b64"), "GSOURCE").unwrap();
    assert!(
        called.contains(&"CC4UQND4XSP5MBHYOKGGJZQRONSTSJ3OF2EPEGA5QMCDCCZFLAE43BWJ".to_string())
    );
}
