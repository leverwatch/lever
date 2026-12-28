//! `lever publish`: a report for every mapped contract, as one new versioned folder.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use lever_graph::report::Role;
use lever_graph::value::Oracle;
use serde_json::Value;

use crate::check::check_manifest;
use crate::clock::now_rfc3339;
use crate::files::{sha256_sums, write_atomically};
use crate::net::{connect, report, Conn, Net};
use crate::Res;

#[derive(Args)]
pub struct PublishArgs {
    #[arg(long, default_value = "protocols.json")]
    protocols: PathBuf,
    #[arg(long, default_value = "public")]
    out: PathBuf,
    /// Manifests to check and publish (each file's own network is used).
    #[arg(long, default_values = ["manifests/examples/blend.json", "manifests/examples/soroswap.json", "manifests/examples/defindex.json", "manifests/examples/aquarius.json", "manifests/demo-protocol.json"])]
    manifests: Vec<PathBuf>,
    /// Watcher output folder whose alerts.json and runs.json are published alongside.
    #[arg(long, default_value = "watch-out")]
    watch_out: PathBuf,
    #[command(flatten)]
    net: Net,
}

pub fn run(a: PublishArgs) -> Res<ExitCode> {
    let c = connect(&a.net)?;
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&a.protocols)?)?;
    let stamp = now_rfc3339().replace([':', '-'], "");
    let version_dir = a.out.join("data").join(&stamp);
    std::fs::create_dir_all(version_dir.join("reports"))?;
    let r = write_reports(&c, &a.net, &doc, &version_dir)?;
    let checks = write_checks(&a.manifests, &a.net, &version_dir)?;
    write_keys(&c, &r, &version_dir)?;
    write_values(&r, &version_dir)?;
    let (watch_files, feed) = copy_watch_files(&a.watch_out, &version_dir)?;
    std::fs::write(
        version_dir.join("index.json"),
        serde_json::to_string_pretty(
            &serde_json::json!({ "generated": now_rfc3339(), "network": a.net.network, "contracts": r.index, "checks": checks, "watch_files": watch_files }),
        )?,
    )?;
    let sums = sha256_sums(&version_dir)?;
    std::fs::write(version_dir.join("SHA256SUMS"), &sums)?;
    if let Some(text) = &feed {
        write_atomically(&a.out.join("alerts.atom"), text)?;
    }
    // written last, so a reader never sees a version that is still being written
    write_atomically(
        &a.out.join("data").join("latest.json"),
        &serde_json::to_string_pretty(
            &serde_json::json!({ "version": stamp, "path": format!("data/{stamp}/index.json") }),
        )?,
    )?;
    let failed = r.index.iter().filter(|c| c["ok"] == false).count();
    println!(
        "wrote {} reports to {} ({failed} could not be read; listed in index.json with the reason)",
        r.index.len() - failed,
        version_dir.display()
    );
    Ok(ExitCode::SUCCESS)
}

/// What the contract reports leave for the files written after them.
struct Reports {
    index: Vec<Value>,
    /// Every account that holds a role, and where.
    holders: BTreeMap<String, Vec<Value>>,
    oracle: Result<Oracle, lever_graph::Error>,
    holdings: Vec<Value>,
}

/// `reports/<contract>.json` for each contract, or the reason it could not be read.
fn write_reports(c: &Conn, net: &Net, doc: &Value, dir: &Path) -> Res<Reports> {
    let mut index = Vec::new();
    let mut second_tries = 4;
    let mut holders: BTreeMap<String, Vec<Value>> = Default::default();
    // read once; a failure leaves values.json saying why instead of a missing file
    let oracle = lever_graph::value::oracle(&c.rpc, lever_graph::value::DEFAULT_ORACLE);
    let mut holdings = Vec::new();
    for p in doc["protocols"].as_array().ok_or("no protocols list")? {
        for k in p["contracts"].as_array().cloned().unwrap_or_default() {
            let id = k["id"].as_str().ok_or("contract without id")?;
            let mut read = report(c, net, id, true);
            // a busy RPC can outlast the short retries; give a few contracts a second try
            if read.is_err() && !net.offline && second_tries > 0 {
                second_tries -= 1;
                std::thread::sleep(std::time::Duration::from_secs(30));
                read = report(c, net, id, true);
            }
            match read {
                Ok(r) => {
                    if let Ok(o) = &oracle {
                        match lever_graph::value::holdings(&c.rpc, o, &r) {
                            Ok(h) => holdings.push(serde_json::to_value(h)?),
                            Err(e) => holdings.push(
                                serde_json::json!({ "contract": id, "error": e.to_string() }),
                            ),
                        }
                    }
                    for (path, address, pending) in account_roles(&r.roles, "") {
                        holders.entry(address).or_default().push(
                            serde_json::json!({ "contract": id, "path": path, "pending": pending }),
                        );
                    }
                    std::fs::write(
                        dir.join("reports").join(format!("{id}.json")),
                        serde_json::to_string_pretty(&r)?,
                    )?;
                    index.push(serde_json::json!({ "protocol": p["name"], "name": k["name"], "id": id, "ok": true }));
                }
                Err(e) => {
                    // the site shows the gap instead of silently dropping the contract
                    index.push(serde_json::json!({ "protocol": p["name"], "name": k["name"], "id": id, "ok": false, "error": e.to_string() }));
                }
            }
        }
    }
    Ok(Reports {
        index,
        holders,
        oracle,
        holdings,
    })
}

/// `checks/<manifest>.json`: each manifest against the chain.
fn write_checks(manifests: &[PathBuf], net: &Net, dir: &Path) -> Res<Vec<Value>> {
    std::fs::create_dir_all(dir.join("checks"))?;
    let mut checks = Vec::new();
    for m in manifests {
        let stem = m
            .file_stem()
            .and_then(|x| x.to_str())
            .unwrap_or("manifest")
            .to_string();
        let mnet: String = serde_json::from_str::<Value>(&std::fs::read_to_string(m)?)?["network"]
            .as_str()
            .unwrap_or("mainnet")
            .to_string();
        let check_net = Net {
            network: mnet,
            rpc: None,
            horizon: None,
            ..net.clone()
        };
        match check_manifest(
            m,
            &check_net,
            lever_graph::declarations::TESTNET_REGISTRY,
            "testnet",
        ) {
            Ok((_, json)) => {
                std::fs::write(
                    dir.join("checks").join(format!("{stem}.json")),
                    serde_json::to_string_pretty(&json)?,
                )?;
                checks.push(serde_json::json!({ "name": stem, "ok": true }));
            }
            Err(e) => checks
                .push(serde_json::json!({ "name": stem, "ok": false, "error": e.to_string() })),
        }
    }
    Ok(checks)
}

/// `keys.json`: what every account that holds a role has been doing.
fn write_keys(c: &Conn, r: &Reports, dir: &Path) -> Res<()> {
    let mapped: BTreeSet<String> = r
        .index
        .iter()
        .filter_map(|c| c["id"].as_str().map(str::to_string))
        .collect();
    let mut keys = Vec::new();
    for (account, roles) in &r.holders {
        let entry = match lever_graph::activity::read(&c.horizon, account) {
            Ok(mut a) => {
                a.focus(&mapped);
                serde_json::json!({ "account": account, "roles": roles, "activity": a })
            }
            Err(e) => {
                serde_json::json!({ "account": account, "roles": roles, "error": e.to_string() })
            }
        };
        keys.push(entry);
    }
    std::fs::write(
        dir.join("keys.json"),
        serde_json::to_string_pretty(&serde_json::json!({ "accounts": keys }))?,
    )?;
    Ok(())
}

/// `values.json`: what the mapped contracts hold, or why the oracle could not be read.
fn write_values(r: &Reports, dir: &Path) -> Res<()> {
    let values = match &r.oracle {
        Ok(o) => serde_json::json!({ "oracle": o, "contracts": r.holdings }),
        Err(e) => {
            serde_json::json!({ "oracle": null, "error": e.to_string(), "contracts": [] })
        }
    };
    std::fs::write(
        dir.join("values.json"),
        serde_json::to_string_pretty(&values)?,
    )?;
    Ok(())
}

/// The watcher's own files, copied only when they are whole. Returns their names, and the feed.
fn copy_watch_files(watch_out: &Path, dir: &Path) -> Res<(Vec<&'static str>, Option<String>)> {
    let mut watch_files = Vec::new();
    for f in ["alerts.json", "runs.json"] {
        if let Ok(text) = std::fs::read_to_string(watch_out.join(f)) {
            serde_json::from_str::<Value>(&text)?; // refuse to publish a broken file
            std::fs::write(dir.join(f), text)?;
            watch_files.push(f);
        }
    }
    // the wide directory pass, when a census job made one
    if let Ok(text) = std::fs::read_to_string(watch_out.join("census.json")) {
        let v: Value = serde_json::from_str(&text)?;
        if !v["contracts"].is_array() {
            return Err("census.json has no contracts list; refusing to publish it".into());
        }
        std::fs::write(dir.join("census.json"), text)?;
        watch_files.push("census.json");
    }
    // the check of Lever's answers against real upgrades, when the track job made one
    if let Ok(text) = std::fs::read_to_string(watch_out.join("upgrade-check.json")) {
        let v: Value = serde_json::from_str(&text)?;
        if !v["upgrades"].is_array() {
            return Err("upgrade-check.json has no upgrades list; refusing to publish it".into());
        }
        std::fs::write(dir.join("upgrade-check.json"), text)?;
        watch_files.push("upgrade-check.json");
    }
    // the feed goes in the version, covered by SHA256SUMS, and at a fixed path for feed readers
    let mut feed = None;
    if let Ok(text) = std::fs::read_to_string(watch_out.join("alerts.atom")) {
        if !text.starts_with("<?xml") || !text.contains("<feed") {
            return Err("alerts.atom is not an Atom feed; refusing to publish it".into());
        }
        std::fs::write(dir.join("alerts.atom"), &text)?;
        watch_files.push("alerts.atom");
        feed = Some(text);
    }
    Ok((watch_files, feed))
}

/// Every account address holding a role, including roles inside contracts that hold one.
fn account_roles(roles: &[Role], prefix: &str) -> Vec<(String, String, bool)> {
    use lever_graph::report::HeldBy;
    let mut out = Vec::new();
    for r in roles {
        let path = format!("{prefix}{}", r.path);
        if r.address.starts_with('G') {
            out.push((path.clone(), r.address.clone(), r.pending));
        }
        if let HeldBy::Contract { inner, .. } = &r.held_by {
            out.extend(account_roles(inner, &format!("{path} > ")));
        }
    }
    out
}
