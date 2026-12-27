//! The CLI end to end against recorded mainnet responses (20 to 25 Dec 2026).

use std::process::Command;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn lever(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_lever"))
        .args(args)
        .args([
            "--offline",
            "--fixtures",
            &format!("{ROOT}/fixtures/rpc"),
            "--wasm-dir",
            &format!("{ROOT}/fixtures/wasm/upg"),
        ])
        .current_dir(ROOT)
        .output()
        .unwrap()
}

#[test]
fn scan_without_the_wasm_cache_says_how_to_get_it() {
    // offline runs need the mainnet Wasm; with only our own test Wasm the error must explain
    let out = lever(&[
        "scan",
        "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4",
    ]);
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("record_wasm"), "{err}");
}

#[test]
fn unknown_network_is_rejected() {
    let out = lever(&[
        "scan",
        "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4",
        "--network",
        "futurenet",
    ]);
    assert_eq!(out.status.code(), Some(2));
}

fn lever_cached(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_lever"))
        .args(args)
        .args([
            "--offline",
            "--fixtures",
            &format!("{ROOT}/fixtures/rpc"),
            "--wasm-dir",
            &format!("{ROOT}/fixtures/wasm/cache"),
        ])
        .current_dir(ROOT)
        .output()
        .unwrap()
}

#[test]
#[ignore = "needs fixtures/wasm/cache: cargo run -p lever-wasm --example record_wasm"]
fn scan_json_and_manifest_checks() {
    let out = lever_cached(&[
        "scan",
        "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4",
        "--json",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["schema"], 1);
    assert_eq!(v["roles"][0]["held_by"]["needed"], 1);

    let ok = lever_cached(&["check", "manifests/examples/soroswap.json"]);
    assert!(ok.status.success());
    assert!(String::from_utf8_lossy(&ok.stdout).contains("code can be replaced"));

    let bad = std::env::temp_dir().join("lever-false-manifest.json");
    std::fs::write(
        &bad,
        r#"{"manifest":1,"protocol":"test","author":"test fixture","network":"mainnet","contracts":[
            {"id":"CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4","name":"aggregator",
             "claims":[{"kind":"replaceable_code","value":false,"source":null}]}]}"#,
    )
    .unwrap();
    let out = lever_cached(&["check", bad.to_str().unwrap()]);
    assert_eq!(
        out.status.code(),
        Some(1),
        "a differing claim must fail the check"
    );
}

fn lever_demo(manifest: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_lever"))
        .args(["check", manifest, "--network", "testnet", "--offline"])
        .args([
            "--fixtures",
            &format!("{ROOT}/fixtures/rpc"),
            "--wasm-dir",
            &format!("{ROOT}/fixtures/wasm/own"),
        ])
        .current_dir(ROOT)
        .output()
        .unwrap()
}

#[test]
fn demo_manifest_is_declared_by_the_contracts_admin() {
    // recorded on testnet on 22 Dec 2026: the demo protocol's admin declared this exact file
    let out = lever_demo("manifests/demo-protocol.json");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!text.contains("DIFFERS"), "{text}");
    assert!(
        text.contains("(Config.admin) at ledger 6382807; hash matches this file"),
        "{text}"
    );
}

#[test]
#[ignore = "needs fixtures/wasm/cache: cargo run -p lever-wasm --example record_wasm"]
fn scan_text_says_not_read_when_the_freeze_settings_could_not_be_read() {
    // the recorded responses minus the CAP-77 settings read, so that read fails
    let dir = std::env::temp_dir().join(format!("lever-cli-nofreeze-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for e in std::fs::read_dir(format!("{ROOT}/fixtures/rpc")).unwrap() {
        let p = e.unwrap().path();
        let text = std::fs::read_to_string(&p).unwrap();
        if !text.contains("AAAACAAAABE=") {
            std::fs::write(dir.join(p.file_name().unwrap()), text).unwrap();
        }
    }
    let out = Command::new(env!("CARGO_BIN_EXE_lever"))
        .args([
            "scan",
            "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4",
            "--offline",
            "--fixtures",
        ])
        .arg(&dir)
        .args(["--wasm-dir", &format!("{ROOT}/fixtures/wasm/cache")])
        .current_dir(ROOT)
        .output()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("CAP-77: not read"), "{text}");
    assert!(!text.contains("keys frozen on the network"), "{text}");
}

#[test]
fn a_failed_registry_lookup_is_not_reported_as_no_declaration() {
    // the superseded registry: no lookup in it was recorded, so it fails offline
    let out = Command::new(env!("CARGO_BIN_EXE_lever"))
        .args([
            "check",
            "manifests/demo-protocol.json",
            "--network",
            "testnet",
            "--offline",
        ])
        .args([
            "--registry",
            "CDTF3MBBD7VY266KRGC7642RXM6AXAFPIGXWAJN5Q52ROW53HCVM5236",
        ])
        .args([
            "--fixtures",
            &format!("{ROOT}/fixtures/rpc"),
            "--wasm-dir",
            &format!("{ROOT}/fixtures/wasm/own"),
        ])
        .current_dir(ROOT)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("could not check"), "{text}");
    assert!(!text.contains("none: no address holding a role"), "{text}");
}

#[test]
fn edited_manifest_no_longer_matches_its_declaration() {
    let original = std::fs::read_to_string(format!("{ROOT}/manifests/demo-protocol.json")).unwrap();
    let edited = std::env::temp_dir().join("lever-demo-manifest-edited.json");
    std::fs::write(
        &edited,
        original.replace(
            "Lever demo protocol (testnet)",
            "Lever demo protocol (edited)",
        ),
    )
    .unwrap();
    let out = lever_demo(edited.to_str().unwrap());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("does NOT match this file"), "{text}");
}

#[test]
fn fetch_wasm_refuses_labels_that_leave_the_folder() {
    let dir = std::env::temp_dir().join("lever-unsafe-sources");
    std::fs::create_dir_all(&dir).unwrap();
    let sources = dir.join("SOURCES.tsv");
    std::fs::write(
        &sources,
        "label\tcontract\twasm_sha256\tledger\n../escape\tC\tabc\t1\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_lever"))
        .args([
            "fetch-wasm",
            "--sources",
            sources.to_str().unwrap(),
            "--out",
            dir.join("out").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unsafe label"));
    assert!(!dir.join("escape.wasm").exists());
}

#[test]
#[ignore = "needs fixtures/wasm/cache: cargo run -p lever-wasm --example record_wasm"]
fn publish_writes_reports_checks_and_a_pointer_to_them() {
    let out = std::env::temp_dir().join("lever-publish-test");
    let _ = std::fs::remove_dir_all(&out);
    let status = Command::new(env!("CARGO_BIN_EXE_lever"))
        .args([
            "publish",
            "--offline",
            "--out",
            out.to_str().unwrap(),
            "--watch-out",
            "no-such-folder",
        ])
        .current_dir(ROOT)
        .output()
        .unwrap();
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    let pointer: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("data/latest.json")).unwrap())
            .unwrap();
    let index_path = out.join(pointer["path"].as_str().unwrap());
    let index: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&index_path).unwrap()).unwrap();
    assert_eq!(index["contracts"].as_array().unwrap().len(), 22);
    assert!(index["contracts"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["ok"] == true));
    let checks = index["checks"].as_array().unwrap();
    assert_eq!(checks.len(), 5);
    let dir = index_path.parent().unwrap();
    for c in checks {
        assert_eq!(c["ok"], true, "{c}");
        assert!(dir
            .join(format!("checks/{}.json", c["name"].as_str().unwrap()))
            .exists());
    }
    // no watcher output given, so none is claimed
    assert_eq!(index["watch_files"].as_array().unwrap().len(), 0);

    // SHA256SUMS covers every other file in the version, each hash matching the file
    use sha2::{Digest, Sha256};
    let sums = std::fs::read_to_string(dir.join("SHA256SUMS")).unwrap();
    let listed: Vec<&str> = sums.lines().collect();
    assert_eq!(
        listed.len(),
        22 + 5 + 3,
        "22 reports, 5 checks, index.json, keys.json and values.json"
    );
    // every role account is listed; with no recorded Horizon history each says why it was not read
    let keys: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("keys.json")).unwrap()).unwrap();
    let accounts = keys["accounts"].as_array().unwrap();
    assert!(accounts.iter().any(|a| a["account"]
        == "GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER"
        && a["roles"][0]["path"] == "Config.admin"));
    assert!(accounts
        .iter()
        .all(|a| a["activity"].is_object() || a["error"].is_string()));
    // values.json always exists: with no recorded oracle reads it says why nothing was priced
    let values: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("values.json")).unwrap()).unwrap();
    assert!(values["oracle"].is_object() || values["error"].is_string());
    for line in listed {
        let (hash, rel) = line.split_once("  ").unwrap();
        let actual: String = Sha256::digest(std::fs::read(dir.join(rel)).unwrap())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(hash, actual, "{rel}");
    }
}

#[test]
#[ignore = "needs fixtures/wasm/cache: cargo run -p lever-wasm --example record_wasm"]
fn publish_copies_the_alert_feed_and_refuses_a_broken_one() {
    let base = std::env::temp_dir().join("lever-feed-test");
    let _ = std::fs::remove_dir_all(&base);
    let watch = base.join("watch");
    std::fs::create_dir_all(&watch).unwrap();
    let publish = |out: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_lever"))
            .args([
                "publish",
                "--offline",
                "--out",
                out.to_str().unwrap(),
                "--watch-out",
                watch.to_str().unwrap(),
            ])
            .current_dir(ROOT)
            .output()
            .unwrap()
    };
    let feed = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<feed xmlns=\"http://www.w3.org/2005/Atom\">\n<title>Lever alerts</title>\n</feed>\n";
    std::fs::write(watch.join("alerts.atom"), feed).unwrap();
    let good = base.join("good");
    let r = publish(&good);
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let pointer: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(good.join("data/latest.json")).unwrap())
            .unwrap();
    let dir = good
        .join(pointer["path"].as_str().unwrap())
        .parent()
        .unwrap()
        .to_path_buf();
    assert_eq!(
        std::fs::read_to_string(dir.join("alerts.atom")).unwrap(),
        feed
    );
    assert_eq!(
        std::fs::read_to_string(good.join("alerts.atom")).unwrap(),
        feed
    );
    let sums = std::fs::read_to_string(dir.join("SHA256SUMS")).unwrap();
    assert!(sums.lines().any(|l| l.ends_with("  alerts.atom")));

    std::fs::write(watch.join("alerts.atom"), "not a feed").unwrap();
    let bad = base.join("bad");
    let r = publish(&bad);
    assert!(!r.status.success());
    assert!(String::from_utf8_lossy(&r.stderr).contains("not an Atom feed"));
    assert!(!bad.join("data/latest.json").exists());
}

const DEMO: &str = "CDEFOOEGJMAV5XWDHXKSLEYQJXWORA3TI7VGKGCIBQZPWNNX4PRQQE3Z";

fn compare_demo(build: &str, extra: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_lever"))
        .args(["compare", DEMO, build, "--network", "testnet", "--offline"])
        .args(extra)
        .args([
            "--fixtures",
            &format!("{ROOT}/fixtures/rpc"),
            "--wasm-dir",
            &format!("{ROOT}/fixtures/wasm/own"),
        ])
        .current_dir(ROOT)
        .output()
        .unwrap();
    let text = [out.stdout, out.stderr].concat();
    (
        out.status.code(),
        String::from_utf8_lossy(&text).into_owned(),
    )
}

#[test]
fn compare_passes_the_code_already_running() {
    let (code, text) = compare_demo("fixtures/wasm/own/lever-demo-protocol.wasm", &[]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("New powers: none found"), "{text}");
    assert!(text.contains("is the code already running"), "{text}");
}

#[test]
fn compare_stops_a_build_whose_upgrade_lost_its_signature_check() {
    // upg-v1 is a real test contract whose upgrade() asks nobody
    let build = "fixtures/wasm/upg/upg-v1.wasm";
    let (code, text) = compare_demo(build, &[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("[upgrade:unsigned]"), "{text}");
    assert!(text.contains("authorization from GCEBXLS4"), "{text}");

    // accepting "upgrade" is not accepting an upgrade anyone can call
    let (code, text) = compare_demo(build, &["--allow", "upgrade"]);
    assert_eq!(code, Some(1), "{text}");
    let (code, text) = compare_demo(build, &["--allow", "upgrade:unsigned"]);
    assert_eq!(code, Some(0), "{text}");

    let (code, text) = compare_demo(build, &["--json", "--no-simulate"]);
    assert_eq!(code, Some(1), "{text}");
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["adds_unaccepted_power"], true);
    assert_eq!(v["new_powers"][0]["kind"], "auth_removed");
    assert_eq!(v["new_powers"][0]["accepted"], false);
}

#[test]
fn compare_errors_are_not_mistaken_for_a_result() {
    let (code, text) = compare_demo("no-such-build.wasm", &[]);
    assert_eq!(code, Some(2), "{text}");
    assert!(text.contains("no-such-build.wasm"), "{text}");
    let (code, text) = compare_demo("Cargo.toml", &[]);
    assert_eq!(code, Some(2), "{text}");
}

#[test]
fn compare_scheduled_reads_the_waiting_code_from_the_contract() {
    // recorded on 27 Dec 2026; the waiting code itself is not ours to commit
    let router = "CA7RQDMMV6E53P5EDZA5GPWBZ33AMW2ZNO42XLI2RGRIAP4QXIARUOJQ";
    let out = lever(&["compare", router, "--scheduled", "--no-simulate"]);
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("279e70c6e54208ba7b0825d0f3658dda5488a1d606133d7caa2178d146b42993"),
        "{err}"
    );
}
