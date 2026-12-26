//! Whole reports. The first test runs everywhere with stand-in code; the golden
//! test needs the mainnet Wasm cache (see fixtures/wasm/SOURCES.tsv).

use std::collections::HashMap;

use lever_graph::{CodeSource, DirCode, Error, Resolver};
use lever_rpc::{FixtureTransport, Horizon, Rpc};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");

struct OneWasm(HashMap<&'static str, Vec<u8>>);

impl CodeSource for OneWasm {
    fn wasm(&self, hash: &str) -> Result<Vec<u8>, Error> {
        self.0
            .get(hash)
            .cloned()
            .ok_or_else(|| Error::Unexpected(hash.into()))
    }
}

fn report_json<C: CodeSource>(code: &C, contract: &str) -> serde_json::Value {
    let t = FixtureTransport::replay(format!("{ROOT}/rpc"));
    let rpc = Rpc::new("https://rpc.lightsail.network", &t);
    let horizon = Horizon::new("https://horizon.stellar.org", &t);
    let r = Resolver {
        rpc: &rpc,
        horizon: &horizon,
        code,
        max_depth: 3,
        simulate_calls: true,
        only_code_functions: false,
    };
    serde_json::to_value(r.report("mainnet", contract).unwrap()).unwrap()
}

#[test]
fn report_shape_with_stand_in_code() {
    let upgradeable =
        wat::parse_str(r#"(module (import "l" "6" (func (param i64) (result i64))))"#).unwrap();
    let code = OneWasm(HashMap::from([(
        "72138d720c2d89831906a5f6e88dcf832abda02125fa32e9f0ebf1714041901f",
        upgradeable,
    )]));
    let r = report_json(
        &code,
        "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4",
    );
    assert_eq!(r["schema"], 1);
    assert_eq!(r["code"]["can_replace_own_code"], true);
    assert_eq!(r["code"]["replace_via"][0], "update_current_contract_wasm");
    assert_eq!(r["roles"][0]["path"], "Config.admin");
    assert_eq!(r["roles"][0]["held_by"]["kind"], "keys");
    assert_eq!(r["roles"][0]["held_by"]["needed"], 1);
    assert_eq!(r["switches"][0]["path"], "Config.paused");
    assert_eq!(r["dependencies"].as_array().unwrap().len(), 3);
    // stand-in code has no spec, so no candidate admin functions
    assert!(r["admin_functions"].as_array().unwrap().is_empty());
}

#[test]
#[ignore = "needs fixtures/wasm/cache: cargo run -p lever-wasm --example record_wasm"]
fn reports_match_reviewed_golden_files() {
    let code = DirCode::open(format!("{ROOT}/wasm/cache")).unwrap();
    for (label, id) in [
        (
            "soroswap-aggregator-v3",
            "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4",
        ),
        (
            "aquarius-router",
            "CBQDHNBFBZYE4MKPWBSJOPIYLW4SFSXAXUTSXJN76GNKYVYPCKWC6QUK",
        ),
        (
            "blend-pool-fixed",
            "CAJJZSGMMM3PD7N33TAPHGBUGTB43OC73HVIK2L2G6BNGGGYOSSYBXBD",
        ),
        (
            "defindex-factory",
            "CDKFHFJIET3A73A2YN4KV7NSV32S6YGQMUFH3DNJXLBWL4SKEGVRNFKI",
        ),
        (
            "blend-backstop-v2.1",
            "CCS4AZ5ORM6VLLPJTJUFRNXWBMHOO3L5WHHRPL2ZMILE35ZDMQFHOQMJ",
        ),
        (
            "blend-pool-fixed-v2.1",
            "CBAKAZUEJBAFA2DCGBRS2WKJT3FNIMJBHTFL76AY7XMAVEINQNNIQWAO",
        ),
        (
            "blend-emitter",
            "CCOQM6S7ICIUWA225O5PSJWUBEMXGFSSW2PQFO6FP4DQEKMS5DASRGRR",
        ),
        (
            "blend-pool-factory-v2.1",
            "CACUXRNBUFV7BFPKUDLVJFQI6H7EHHNSJPOFJSCWJCYUUYMORM6C63AL",
        ),
    ] {
        let want: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(format!("{ROOT}/reports/{label}.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(report_json(&code, id), want, "{label}");
    }
}

/// The fixtures minus every recorded read of the CAP-77 settings, so that read fails.
fn fixtures_without_freeze_settings() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("lever-nofreeze-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for e in std::fs::read_dir(format!("{ROOT}/rpc")).unwrap() {
        let p = e.unwrap().path();
        let text = std::fs::read_to_string(&p).unwrap();
        if !text.contains("AAAACAAAABE=") {
            std::fs::write(dir.join(p.file_name().unwrap()), text).unwrap();
        }
    }
    dir
}

#[test]
fn an_unread_freeze_setting_is_not_reported_as_no_freeze() {
    let dir = fixtures_without_freeze_settings();
    let t = FixtureTransport::replay(&dir);
    let rpc = Rpc::new("https://rpc.lightsail.network", &t);
    let horizon = Horizon::new("https://horizon.stellar.org", &t);
    let code = OneWasm(HashMap::from([(
        "72138d720c2d89831906a5f6e88dcf832abda02125fa32e9f0ebf1714041901f",
        wat::parse_str("(module)").unwrap(),
    )]));
    let r = Resolver {
        rpc: &rpc,
        horizon: &horizon,
        code: &code,
        max_depth: 3,
        simulate_calls: false,
        only_code_functions: false,
    };
    let rep = serde_json::to_value(
        r.report(
            "mainnet",
            "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4",
        )
        .unwrap(),
    )
    .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(
        rep["network_freeze"]["read"], false,
        "{}",
        rep["network_freeze"]
    );
    assert!(rep["network_freeze"]["error"].is_string());
}
