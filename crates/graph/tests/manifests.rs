//! Example manifests checked against the reviewed golden reports in fixtures/reports.

use std::collections::HashMap;

use lever_graph::manifest::{check, CheckResult, Manifest, Verdict};
use serde_json::Value;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn reports() -> HashMap<String, Value> {
    let mut m = HashMap::new();
    for e in std::fs::read_dir(format!("{ROOT}/fixtures/reports")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "json") {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
            m.insert(v["contract"].as_str().unwrap().to_string(), v);
        }
    }
    m
}

fn run(name: &str) -> CheckResult {
    let text = std::fs::read_to_string(format!("{ROOT}/manifests/examples/{name}.json")).unwrap();
    let m: Manifest = serde_json::from_str(&text).unwrap();
    check(&m, &reports())
}

fn verdicts(r: &CheckResult) -> Vec<Verdict> {
    r.results.iter().map(|x| x.verdict.clone()).collect()
}

#[test]
fn blend_docs_claims_hold() {
    let r = run("blend");
    assert!(
        r.results.iter().all(|x| x.verdict != Verdict::Differs),
        "{:#?}",
        r.results
    );
    // the two stated delays cannot be read from storage
    assert_eq!(
        verdicts(&r)
            .iter()
            .filter(|v| **v == Verdict::CannotCheck)
            .count(),
        2
    );
    // the pool's status switch is a power the drafted manifest does not mention
    assert!(
        r.unclaimed
            .iter()
            .any(|u| u.contains("Fixed") && u.contains("pause-like")),
        "{:?}",
        r.unclaimed
    );
}

#[test]
fn soroswap_docs_leave_the_upgrade_key_unclaimed() {
    let r = run("soroswap");
    assert_eq!(verdicts(&r), [Verdict::Matches]);
    assert!(r
        .unclaimed
        .iter()
        .any(|u| u.ends_with("code can be replaced")));
    assert!(
        r.unclaimed
            .iter()
            .any(|u| u.contains("Config.admin (1 of 1 key)")),
        "{:?}",
        r.unclaimed
    );
}

#[test]
fn defindex_factory_admin_claim_matches_with_nothing_left_over() {
    let r = run("defindex");
    assert_eq!(verdicts(&r), [Verdict::Matches]);
    assert!(r.unclaimed.is_empty(), "{:?}", r.unclaimed);
}

#[test]
fn aquarius_has_no_claims_so_every_power_is_unclaimed() {
    let r = run("aquarius");
    assert!(r.results.is_empty());
    assert!(r
        .unclaimed
        .iter()
        .any(|u| u.ends_with("code can be replaced")));
    // eight role addresses; FutureEmergencyAdmin is pending, so seven can act
    assert_eq!(
        r.unclaimed.iter().filter(|u| u.contains(": role ")).count(),
        7
    );
    assert!(r
        .unclaimed
        .iter()
        .all(|u| !u.contains("FutureEmergencyAdmin")));
}

#[test]
fn false_claims_are_caught() {
    // a made-up manifest, not attributed to anyone, to show the checker failing claims
    let m: Manifest = serde_json::from_value(serde_json::json!({
        "manifest": 1,
        "protocol": "test",
        "author": "test fixture",
        "network": "mainnet",
        "contracts": [{
            "id": "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4",
            "name": "aggregator",
            "claims": [
                { "kind": "replaceable_code", "value": false, "source": null },
                { "kind": "min_keys", "value": 2, "source": null },
                { "kind": "role", "path": "Config.admin", "address": null, "keys_needed": 2, "of": 3, "source": null },
                { "kind": "no_active_roles", "source": null }
            ]
        }, {
            "id": "CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD2KM",
            "name": "not reported",
            "claims": []
        }]
    }))
    .unwrap();
    let r = check(&m, &reports());
    assert_eq!(
        verdicts(&r),
        [
            Verdict::Differs,
            Verdict::Differs,
            Verdict::Differs,
            Verdict::Differs,
            Verdict::CannotCheck
        ]
    );
    assert!(r.results[1].observed.contains("Config.admin (1 of 1 key)"));
}

fn manifest(id: &str, claims: Value) -> Manifest {
    serde_json::from_value(serde_json::json!({
        "manifest": 1, "protocol": "t", "author": "test", "network": "mainnet",
        "contracts": [{ "id": id, "name": "c", "claims": claims }]
    }))
    .unwrap()
}

const V21: &str = "CBAKAZUEJBAFA2DCGBRS2WKJT3FNIMJBHTFL76AY7XMAVEINQNNIQWAO";

#[test]
fn min_keys_counts_the_keys_behind_an_owner_contract() {
    // the v2.1 pool's admin is an ownable contract whose owner needs 4 of 7 keys
    let too_strong = manifest(V21, serde_json::json!([{ "kind": "min_keys", "value": 5 }]));
    let r = check(&too_strong, &reports());
    assert_eq!(verdicts(&r), vec![Verdict::Differs], "{:#?}", r.results);
    assert!(
        r.results[0].observed.contains("owner needs 4 keys"),
        "{}",
        r.results[0].observed
    );

    let right = manifest(V21, serde_json::json!([{ "kind": "min_keys", "value": 4 }]));
    assert_eq!(verdicts(&check(&right, &reports())), vec![Verdict::Matches]);
}

#[test]
fn min_keys_cannot_judge_an_unresolved_holder_and_pending_roles_hold_no_power() {
    let id = "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4";
    let report = serde_json::json!({
        "contract": id,
        "code": { "kind": "wasm", "can_replace_own_code": false },
        "admin_functions": [],
        "roles": [
            { "path": "Admin", "address": "GA", "pending": false,
              "held_by": { "kind": "unresolved", "reason": "rpc down" } },
            { "path": "FutureAdmin", "address": "GB", "pending": true,
              "held_by": { "kind": "keys", "needed": 1, "of": 1 } }
        ]
    });
    let reports = HashMap::from([(id.to_string(), report)]);
    let m = manifest(id, serde_json::json!([{ "kind": "min_keys", "value": 2 }]));
    let r = check(&m, &reports);
    assert_eq!(verdicts(&r), vec![Verdict::CannotCheck], "{:#?}", r.results);
    assert!(
        r.unclaimed.iter().all(|u| !u.contains("FutureAdmin")),
        "{:?}",
        r.unclaimed
    );
}
