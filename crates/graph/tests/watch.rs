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

/// Serves the recorded upgrade event only on the second page, after a first
/// page that is empty but whose cursor stops short of the latest ledger.
struct ShortWindow {
    event: serde_json::Value,
}

impl lever_rpc::Transport for ShortWindow {
    fn post(
        &self,
        _: &str,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value, lever_rpc::Error> {
        let cursor = body["params"]["pagination"]["cursor"].as_str();
        let toid = |ledger: u64| format!("{:019}-4294967295", ledger << 32);
        let result = match cursor {
            None => {
                serde_json::json!({ "events": [], "cursor": toid(6_362_199), "latestLedger": 6_380_000 })
            }
            Some(_) => {
                serde_json::json!({ "events": [self.event], "cursor": toid(6_380_000), "latestLedger": 6_380_000 })
            }
        };
        Ok(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "result": result }))
    }
    fn get(&self, _: &str) -> Result<Option<serde_json::Value>, lever_rpc::Error> {
        unreachable!()
    }
}

#[test]
fn keeps_paging_past_a_short_page_until_the_latest_ledger() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/rpc");
    let recorded = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .find(|t| t.contains("8ce881112b7af42fd3c5d448022ad74a68237746f8d4aa09f656fa8a51ae9e2b"))
        .unwrap();
    let v: serde_json::Value = serde_json::from_str(&recorded).unwrap();
    let event = v["response"]["result"]["events"][0].clone();
    let rpc = Rpc::new("https://soroban-testnet.stellar.org", ShortWindow { event });
    let (alerts, latest) = code_events(
        &rpc,
        &["CCQWCWPQGLMNYENWCM7OC2XPVY4QOCAPBB46M44O6K57HIDOVFT4X6AW".to_string()],
        6_352_200,
    )
    .unwrap();
    assert_eq!(alerts.len(), 1, "the event after the short page was missed");
    assert_eq!(latest, 6_380_000);
}
