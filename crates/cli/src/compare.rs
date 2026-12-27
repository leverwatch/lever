//! `lever compare`: a new build, or an upgrade already scheduled, against the running code.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Args;
use lever_graph::callers::is_cancel;
use lever_graph::pending::{pending_upgrade, PendingUpgrade};
use lever_graph::{fetch_instance, Category, CodeSource, Executable, Resolver};
use lever_wasm::compare::{compare, Change};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::{code, connect, utc, Conn, Net, Res};

#[derive(Args)]
pub struct CompareArgs {
    /// The live contract.
    contract: String,
    /// The new build, a .wasm file.
    #[arg(required_unless_present = "scheduled", conflicts_with = "scheduled")]
    wasm: Option<PathBuf>,
    /// Compare the upgrade the contract has already scheduled, when it stores the new code's hash.
    #[arg(long)]
    scheduled: bool,
    /// Accept one finding by the ID printed with it, such as `upgrade` or `replace-code`.
    #[arg(long, value_name = "ID")]
    allow: Vec<String>,
    #[command(flatten)]
    net: Net,
    #[arg(long)]
    json: bool,
    /// Skip asking the network who must sign to replace the running code.
    #[arg(long)]
    no_simulate: bool,
}

const LIMITS: &[&str] = &[
    "It reads what each function can reach, not when: a signature check moved behind a condition, or asked of a different address, does not show.",
    "Admin actions are recognised by name and signature, so one under an unusual name is listed as an ordinary new function.",
];

pub fn run(a: &CompareArgs) -> Res<ExitCode> {
    let c = connect(&a.net)?;
    let source = code(&c, &a.net);
    let instance = fetch_instance(&c.rpc, &a.contract)?;
    let running = match &instance.executable {
        Executable::Wasm { hash } => hash.clone(),
        Executable::StellarAsset => {
            return Err("this is a Stellar Asset Contract: its code is part of the network".into())
        }
        Executable::ExternalRef { owner, .. } => {
            return Err(format!(
                "this contract runs shared code set by {owner}; compare the contract that owns it"
            )
            .into())
        }
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let pending = pending_upgrade(&instance, now);
    let (new_hash, new_code) = match &a.wasm {
        Some(path) => {
            let bytes =
                std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            (sha256(&bytes), bytes)
        }
        None => {
            let Some(p) = &pending else {
                if a.json {
                    println!("{}", json!({"contract": a.contract, "scheduled": null}));
                } else {
                    println!("{}: no scheduled upgrade found", a.contract);
                }
                return Ok(ExitCode::SUCCESS);
            };
            let hash = p.code.clone().ok_or(
                "an upgrade is scheduled, but the contract does not store the new code's hash",
            )?;
            let bytes = source.wasm(&hash)?;
            (hash, bytes)
        }
    };
    let changes = compare(&source.wasm(&running)?, &new_code)?;
    let accepted = |x: &Change| a.allow.contains(&x.id);
    let (powers, other): (Vec<&Change>, Vec<&Change>) =
        changes.iter().partition(|x| x.kind.adds_power());
    let blocking = powers.iter().filter(|x| !accepted(x)).count();
    let signers = if a.no_simulate {
        None
    } else {
        Some(who_can_replace(&c, a).map_err(|e| e.to_string()))
    };

    if a.json {
        let with_accepted = |x: &&Change| {
            let mut v = json!(x);
            v["accepted"] = json!(accepted(x));
            v
        };
        let out = json!({
            "schema": 1,
            "network": c.network,
            "contract": a.contract,
            "running_code": running,
            "new_code": new_hash,
            "scheduled": pending,
            "new_powers": powers.iter().map(with_accepted).collect::<Vec<_>>(),
            "other_changes": other,
            "adds_unaccepted_power": blocking > 0,
            "who_can_replace_the_running_code": match &signers {
                Some(Ok(s)) => json!(s),
                _ => Value::Null,
            },
            "limits": LIMITS,
        });
        println!("{}", serde_json::to_string_pretty(&out)?);
    } else {
        println!("{} ({})", a.contract, c.network);
        println!("Running code: {running}");
        println!("New code:     {new_hash}");
        print_pending(pending.as_ref(), a.scheduled, &new_hash, now);
        if running == new_hash {
            println!("The new build is the code already running.");
        }
        if powers.is_empty() {
            println!("New powers: none found");
        } else {
            println!("New powers:");
            for x in &powers {
                let mark = if accepted(x) { "accepted" } else { "NEW POWER" };
                println!("  {mark:<9}  {}  [{}]", x.text, x.id);
            }
        }
        if !other.is_empty() {
            println!("Other changes:");
            for x in &other {
                println!("  {:<18}  {}", kind(x), x.text);
            }
        }
        match &signers {
            Some(Ok(s)) if s.is_empty() => {
                println!("Who can replace the running code: no upgrade function found by name")
            }
            Some(Ok(s)) => {
                println!("Who can replace the running code:");
                for w in s {
                    let wait = w["wait_seconds"]
                        .as_u64()
                        .map(|n| format!("; starts a wait of {:.1} days", n as f64 / 86_400.0))
                        .unwrap_or_default();
                    println!(
                        "  {}: {}{wait}",
                        w["function"].as_str().unwrap_or("?"),
                        w["who"].as_str().unwrap_or("?")
                    );
                }
            }
            Some(Err(e)) => println!("Who can replace the running code: not read ({e})"),
            None => {}
        }
        for l in LIMITS {
            println!("Limit: {l}");
        }
        if blocking > 0 {
            println!(
                "Result: {blocking} new power{} to look at. Accept one with --allow and the ID in brackets.",
                if blocking == 1 { "" } else { "s" }
            );
        } else {
            println!("Result: no new power that has not been accepted.");
        }
    }
    Ok(if blocking > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

fn print_pending(p: Option<&PendingUpgrade>, scheduled: bool, new_hash: &str, now: u64) {
    let Some(p) = p else { return };
    let when = utc(p.ready_at as i64);
    let state = if p.ready_at > now {
        format!("can be put in place from {when}")
    } else {
        format!("could be put in place since {when}")
    };
    if scheduled || p.code.as_deref() == Some(new_hash) {
        println!("This code is already scheduled: it {state}.");
    } else if let Some(waiting) = &p.code {
        println!("Note: different code is already scheduled ({waiting}); it {state}.");
    } else {
        println!("Note: an upgrade is already scheduled; it {state}.");
    }
}

fn kind(c: &Change) -> String {
    json!(c.kind).as_str().unwrap_or_default().replace('_', " ")
}

fn who_can_replace(c: &Conn, a: &CompareArgs) -> Res<Vec<Value>> {
    let source = code(c, &a.net);
    let r = Resolver {
        rpc: &c.rpc,
        horizon: &c.horizon,
        code: &source,
        max_depth: 3,
        simulate_calls: true,
        only_code_functions: true,
    }
    .report(&c.network, &a.contract)?;
    Ok(r.admin_functions
        .iter()
        .filter(|f| f.category == Category::ReplaceCode && !is_cancel(&f.name))
        .map(|f| {
            json!({
                "function": f.signature,
                "who": f.who,
                "wait_seconds": f.simulation.as_ref().and_then(|s| s.wait.as_ref()).map(|w| w.seconds),
            })
        })
        .collect())
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
