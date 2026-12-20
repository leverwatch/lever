//! The watcher against Lever's own testnet contract, upgraded v1 -> v2 on 20 Dec 2026
//! (tx 8ce881112b7af42fd3c5d448022ad74a68237746f8d4aa09f656fa8a51ae9e2b). Response recorded that day.

use lever_graph::watch::{code_events, AlertKind};
use lever_rpc::{FixtureTransport, Rpc};

#[test]
fn finds_the_testnet_upgrade_event() {
    let t = FixtureTransport::replay(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/rpc"));
    let rpc = Rpc::new("https://soroban-testnet.stellar.org", &t);
    let (alerts, _) = code_events(
        &rpc,
        &["CCQWCWPQGLMNYENWCM7OC2XPVY4QOCAPBB46M44O6K57HIDOVFT4X6AW".to_string()],
        6_352_200,
    )
    .unwrap();
    assert_eq!(alerts.len(), 1);
    let a = &alerts[0];
    assert_eq!(a.kind, AlertKind::CodeReplaced);
    assert_eq!(
        a.tx.as_deref(),
        Some("8ce881112b7af42fd3c5d448022ad74a68237746f8d4aa09f656fa8a51ae9e2b")
    );
    // v1 and v2 hashes of fixtures/wasm/upg
    assert!(
        a.detail
            .contains("wasm feebfa5fb1712da1c74371d812833a55d84fce8d269777bee761564d73cc15fc"),
        "{}",
        a.detail
    );
    assert!(
        a.detail
            .contains("wasm 0ce50fbe82ccc21c4e2d7e3f0d61709d8ae01e4719c0417b36bd4f3b46c7a9a4"),
        "{}",
        a.detail
    );
}
