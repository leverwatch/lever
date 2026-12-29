//! `lever census`: a wide pass over a contract directory.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use lever_graph::census::{self, Listed};
use lever_graph::RpcCode;
use lever_rpc::{Horizon, HttpTransport, Rpc};
use serde_json::Value;

use crate::clock::now_rfc3339;
use crate::net::{MAINNET_HORIZON, MAINNET_RPC};
use crate::Res;

#[derive(Args)]
pub struct CensusArgs {
    /// Folder holding accounts/C*.json, such as a clone of stellar-expert/public-directory.
    #[arg(long)]
    directory: PathBuf,
    #[arg(long, default_value = "census.json")]
    out: PathBuf,
    #[arg(long, default_value_t = 6)]
    workers: usize,
    #[arg(long, default_value = MAINNET_RPC)]
    rpc: String,
    #[arg(long, default_value = MAINNET_HORIZON)]
    horizon: String,
}

pub fn run(
    CensusArgs {
        directory,
        out,
        workers,
        rpc,
        horizon,
    }: CensusArgs,
) -> Res<ExitCode> {
    let list = listed(&directory)?;
    let rpc = Rpc::new(rpc, HttpTransport::new());
    let horizon = Horizon::new(horizon, HttpTransport::new());
    let code = RpcCode(&rpc);
    let started = std::time::Instant::now();
    let entries = census::run(&rpc, &horizon, &code, &list, workers)?;
    let replaceable = entries
        .iter()
        .filter(|e| e.replaceable == Some(true))
        .count();
    let one_key = entries.iter().filter(|e| e.one_key).count();
    let projects = |f: &dyn Fn(&census::CensusEntry) -> bool| {
        entries
            .iter()
            .filter(|e| f(e))
            .map(|e| e.domain.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    };
    println!(
                "{} contracts from {} projects in {:.0} s: {replaceable} can replace their code ({} projects), {one_key} by one key at once ({} projects), {} not read",
                entries.len(),
                projects(&|_| true),
                started.elapsed().as_secs_f64(),
                projects(&|e| e.replaceable == Some(true)),
                projects(&|e| e.one_key),
                entries.iter().filter(|e| e.error.is_some() && e.replaceable.is_none()).count()
            );
    let doc = serde_json::json!({
        "generated": now_rfc3339(),
        "source": "https://github.com/stellar-expert/public-directory (contract entries)",
        "limits": [
            "Only functions that replace the contract's own code are simulated; other powers are in the full reports of mapped contracts.",
            "One key at once means one signature is enough (the account's only key, or any one of several) for a call that, simulated on mainnet, replaced the code there and then (the network's own executable_update event); an upgrade that only starts a wait is not counted.",
            "A wait is what the normal upgrade call shows in simulation. wait_skip then tries, in one simulated transaction, every switch and delay setting that could remove it.",
            "Refused means every attempt was refused, not that no other way exists. A wait kept by a separate timelock contract is described there and not tested here.",
            "A contract whose code is set by another contract (Protocol 28) is listed without following that owner."
        ],
        "contracts": entries,
    });
    std::fs::write(&out, serde_json::to_string_pretty(&doc)?)?;
    Ok(ExitCode::SUCCESS)
}

/// The contracts in a clone of the directory, by address: files named `C*.json` with a valid one.
fn listed(directory: &Path) -> Res<Vec<Listed>> {
    let mut list = Vec::new();
    for e in std::fs::read_dir(directory.join("accounts"))? {
        let p = e?.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if !name.starts_with('C') || !name.ends_with(".json") {
            continue;
        }
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&p)?)?;
        let Some(addr) = v["address"].as_str() else {
            continue;
        };
        if lever_rpc::keys::contract_id(addr).is_err() {
            continue;
        }
        list.push(Listed {
            contract: addr.to_string(),
            name: v["name"].as_str().unwrap_or_default().to_string(),
            domain: v["domain"].as_str().unwrap_or_default().to_string(),
        });
    }
    list.sort_by(|a, b| a.contract.cmp(&b.contract));
    Ok(list)
}
