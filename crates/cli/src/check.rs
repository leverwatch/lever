//! `lever check`: a powers manifest against the chain, and its declaration on the registry.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use lever_graph::manifest::{check, CheckResult, ClaimResult, Manifest, Verdict};
use serde_json::Value;

use crate::files::sha256;
use crate::net::{connect, report, Net};
use crate::Res;

#[derive(Args)]
pub struct CheckArgs {
    manifest: PathBuf,
    #[command(flatten)]
    net: Net,
    #[arg(long)]
    json: bool,
    /// Lever registry contract holding manifest declarations.
    #[arg(long, default_value = lever_graph::declarations::TESTNET_REGISTRY)]
    registry: String,
    /// Network the registry lives on.
    #[arg(long, default_value = "testnet")]
    registry_network: String,
}

pub fn run(
    CheckArgs {
        manifest,
        net,
        json,
        registry,
        registry_network,
    }: CheckArgs,
) -> Res<ExitCode> {
    let (result, out) = check_manifest(&manifest, &net, &registry, &registry_network)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&out)?);
    } else {
        print_check(&result, &out, &registry, &registry_network);
    }
    Ok(ExitCode::from(check_exit_code(&result.results)))
}

fn print_check(result: &CheckResult, out: &Value, registry: &str, registry_network: &str) {
    let declarations = out["declarations"].as_object().cloned().unwrap_or_default();
    println!("{} (manifest by: {})", result.protocol, result.author);
    for x in &result.results {
        let mark = match x.verdict {
            Verdict::Matches => "matches     ",
            Verdict::Differs => "DIFFERS     ",
            Verdict::CannotCheck => "cannot check",
        };
        println!(
            "  {mark}  {}: {}\n                observed: {}",
            x.contract, x.claim, x.observed
        );
    }
    if !result.unclaimed.is_empty() {
        println!("Seen on chain but not in the manifest:");
        for u in &result.unclaimed {
            println!("  {u}");
        }
    }
    println!("Declarations on the Lever registry ({registry_network} {registry}) by role holders:");
    let mut any = false;
    for (id, ds) in &declarations {
        for d in ds.as_array().cloned().unwrap_or_default() {
            any = true;
            println!(
                "  {id}: declared by {} ({}) at ledger {}; {}",
                d["signer"].as_str().unwrap_or("?"),
                d["role"].as_str().unwrap_or("?"),
                d["declared_ledger"],
                if d["matches_file"] == true {
                    "hash matches this file".to_string()
                } else {
                    format!(
                        "hash {} does NOT match this file",
                        d["manifest_hash"].as_str().unwrap_or("?")
                    )
                }
            );
        }
    }
    let unread = out["declarations_unread"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    for (id, e) in &unread {
        println!("  {id}: could not check ({})", e.as_str().unwrap_or("?"));
    }
    let contracts = out["manifest"]["contracts"].as_array().map_or(0, Vec::len);
    if !any && unread.is_empty() {
        println!("  none: no address holding a role has declared a manifest for these contracts");
    } else if !any && unread.len() >= contracts {
        println!("  no contract's declarations could be checked");
    } else if !any {
        println!("  none found among the contracts that could be checked");
    }
}

/// 1 if any claim differs, 3 if there were claims and none could be checked, else 0.
fn check_exit_code(results: &[ClaimResult]) -> u8 {
    if results.iter().any(|x| x.verdict == Verdict::Differs) {
        1
    } else if !results.is_empty() && results.iter().all(|x| x.verdict == Verdict::CannotCheck) {
        3
    } else {
        0
    }
}

/// Runs a manifest check and the registry lookup; returns the verdicts and the
/// JSON that `check --json` prints and `publish` stores.
pub fn check_manifest(
    manifest: &Path,
    net: &Net,
    registry: &str,
    registry_network: &str,
) -> Res<(CheckResult, Value)> {
    let m: Manifest = serde_json::from_str(&std::fs::read_to_string(manifest)?)?;
    let c = connect(net)?;
    let mut reports = HashMap::new();
    for k in &m.contracts {
        match report(&c, net, &k.id, true) {
            Ok(r) => {
                reports.insert(k.id.clone(), serde_json::to_value(&r)?);
            }
            Err(e) => eprintln!("could not read {}: {e}", k.id),
        }
    }
    let result = check(&m, &reports);

    // declarations on the registry, looked up only for role holders
    let file_hash = sha256(&std::fs::read(manifest)?);
    let reg_net = Net {
        network: registry_network.to_string(),
        rpc: None,
        horizon: None,
        ..net.clone()
    };
    let reg = connect(&reg_net)?;
    let mut declarations = serde_json::Map::new();
    // a lookup that failed is kept apart, so it never reads as "nobody declared"
    let mut unread = serde_json::Map::new();
    for k in &m.contracts {
        let Some(r) = reports.get(&k.id) else {
            unread.insert(k.id.clone(), "the contract itself could not be read".into());
            continue;
        };
        let roles: Vec<(String, lever_graph::Address)> = r["roles"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|x| x["pending"] != true)
            .filter_map(|x| {
                let a = x["address"].as_str()?;
                let addr = if a.starts_with('C') {
                    lever_graph::Address::Contract(a.into())
                } else {
                    lever_graph::Address::Account(a.into())
                };
                Some((x["path"].as_str()?.to_string(), addr))
            })
            .collect();
        let found = if roles.is_empty() {
            Ok(Vec::new())
        } else {
            lever_graph::declarations::read(
                &reg.rpc,
                registry,
                &lever_graph::Address::Contract(k.id.clone()),
                &roles,
                &file_hash,
            )
        };
        match found {
            Ok(d) => {
                declarations.insert(k.id.clone(), serde_json::to_value(d)?);
            }
            Err(e) => {
                eprintln!("could not read declarations for {}: {e}", k.id);
                unread.insert(k.id.clone(), e.to_string().into());
            }
        }
    }

    let manifest_json: Value = serde_json::from_str(&std::fs::read_to_string(manifest)?)?;
    let json = serde_json::json!({
        "manifest": manifest_json,
        "check": result,
        "manifest_sha256": file_hash,
        "registry": { "contract": registry, "network": registry_network },
        "declarations": declarations,
        "declarations_unread": unread,
    });
    Ok((result, json))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_exits_3_when_nothing_could_be_checked() {
        let r = |verdict| ClaimResult {
            contract: "c".into(),
            claim: "x".into(),
            observed: "y".into(),
            verdict,
        };
        assert_eq!(
            check_exit_code(&[r(Verdict::CannotCheck), r(Verdict::CannotCheck)]),
            3
        );
        assert_eq!(
            check_exit_code(&[r(Verdict::CannotCheck), r(Verdict::Matches)]),
            0
        );
        assert_eq!(
            check_exit_code(&[r(Verdict::Differs), r(Verdict::CannotCheck)]),
            1
        );
        assert_eq!(check_exit_code(&[]), 0);
    }
}
