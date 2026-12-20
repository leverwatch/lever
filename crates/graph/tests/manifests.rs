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
            .any(|u| u.contains("Config.admin (1 of 1 keys)")),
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
    // eight role addresses, each able to act
    assert_eq!(
        r.unclaimed.iter().filter(|u| u.contains(": role ")).count(),
        8
    );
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
    assert!(r.results[1].observed.contains("Config.admin (1 of 1 keys)"));
}
