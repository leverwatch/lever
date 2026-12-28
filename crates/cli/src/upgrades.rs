//! `lever upgrades`: Lever's answers against the upgrades that really happened.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Args;
use lever_graph::report::{HeldBy, Role};
use lever_graph::upgrades::{self, Verdict};
use lever_graph::{CodeSource, Resolver};
use lever_rpc::Transport;

use crate::clock::now_rfc3339;
use crate::net::{code, connect, Net};
use crate::Res;

#[derive(Args)]
pub struct UpgradesArgs {
    /// First ledger to read; default is just inside the RPC's retention window.
    #[arg(long)]
    from_ledger: Option<u32>,
    #[command(flatten)]
    net: Net,
    /// Write the JSON result here as well as printing a summary.
    #[arg(long)]
    out: Option<PathBuf>,
}

/// The addresses Lever names as able to replace a contract's code, and those behind them, or why none.
type Named = Result<(Vec<String>, Vec<String>), String>;

pub fn run(
    UpgradesArgs {
        from_ledger,
        net,
        out,
    }: UpgradesArgs,
) -> Res<ExitCode> {
    let c = connect(&net)?;
    let (oldest, _) = c.rpc.ledger_range()?;
    let start = from_ledger.unwrap_or(oldest + 120).max(oldest + 1);
    let (events, latest) = upgrades::events(&c.rpc, start)?;
    let code = code(&c, &net);
    let resolver = Resolver {
        rpc: &c.rpc,
        horizon: &c.horizon,
        code: &code,
        max_depth: 3,
        simulate_calls: true,
        only_code_functions: true,
    };
    let mut named_cache: HashMap<String, Named> = HashMap::new();
    let mut list = Vec::new();
    for e in &events {
        let signers = named_cache
            .entry(e.contract.clone())
            .or_insert_with(|| named(&resolver, &c.network, &e.contract))
            .clone();
        list.push(upgrades::upgrade(&c.horizon, e, signers));
    }
    let count = |v: Verdict| list.iter().filter(|u| u.verdict == v).count();
    println!(
        "{} upgrades from ledger {start} to {latest}, in {} contracts",
        list.len(),
        list.iter()
            .map(|u| u.contract.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    );
    println!(
                "  authorized by an address Lever names: {}\n  the contract authorized itself, as Lever names it: {}\n  made through the contract Lever names (a vote or a role holder inside it): {}\n  Lever named someone else: {}\n  Lever could not name a signer: {}",
                count(Verdict::NamedAuthorized),
                count(Verdict::SelfAuthorized),
                count(Verdict::ThroughNamed),
                count(Verdict::NotNamed),
                count(Verdict::NotChecked)
            );
    let doc = serde_json::json!({
        "generated": now_rfc3339(),
        "network": c.network,
        "from_ledger": start,
        "to_ledger": latest,
        "limits": [
            "Lever names the signer from today's state; an admin changed since the upgrade shows as a mismatch.",
            "Authorizers are the transaction's own auth entries and source account; signatures behind a multisig contract are not expanded.",
            "Only upgrades the RPC still keeps are read (about 7 days)."
        ],
        "upgrades": list,
    });
    if let Some(p) = out {
        std::fs::write(p, serde_json::to_string_pretty(&doc)?)?;
    }
    Ok(ExitCode::SUCCESS)
}

fn named<T: Transport, C: CodeSource>(
    resolver: &Resolver<T, C>,
    network: &str,
    contract: &str,
) -> Named {
    match resolver.report(network, contract) {
        Ok(r) => {
            let mut n: Vec<String> = Vec::new();
            for f in &r.admin_functions {
                if f.category != lever_graph::Category::ReplaceCode
                    || lever_graph::callers::is_cancel(&f.name)
                {
                    continue;
                }
                if let Some(s) = f.simulation.as_ref().filter(|s| s.succeeded) {
                    for a in &s.needs_auth_from {
                        let a = a.split(' ').next().unwrap_or(a).to_string();
                        if !n.contains(&a) {
                            n.push(a);
                        }
                    }
                }
            }
            if n.is_empty() {
                Err("no simulated upgrade function named a signer".into())
            } else {
                let mut behind = Vec::new();
                let held: Vec<&Role> = r.roles.iter().filter(|x| n.contains(&x.address)).collect();
                for x in held {
                    inner(std::slice::from_ref(x), &mut behind);
                }
                Ok((n, behind))
            }
        }
        Err(err) => Err(format!("not mapped: {err}")),
    }
}

/// Who stands behind a named contract: the roles Lever followed inside it.
fn inner(roles: &[Role], out: &mut Vec<String>) {
    for r in roles {
        if let HeldBy::Contract { inner: i, .. } = &r.held_by {
            for x in i {
                out.push(x.address.clone());
            }
            inner(i, out);
        }
    }
}
