//! `lever scan`: who can change, pause or drain one contract.

use std::process::ExitCode;

use clap::Args;
use serde_json::Value;

use crate::net::{connect, report, Net};
use crate::Res;

#[derive(Args)]
pub struct ScanArgs {
    contract: String,
    #[command(flatten)]
    net: Net,
    /// Print the full JSON report.
    #[arg(long)]
    json: bool,
    /// Skip asking the network who must authorize each admin function.
    #[arg(long)]
    no_simulate: bool,
}

pub fn run(
    ScanArgs {
        contract,
        net,
        json,
        no_simulate,
    }: ScanArgs,
) -> Res<ExitCode> {
    let c = connect(&net)?;
    let r = report(&c, &net, &contract, !no_simulate)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&r)?);
    } else {
        print_report(&serde_json::to_value(&r)?);
    }
    Ok(ExitCode::SUCCESS)
}

fn held(h: &Value) -> String {
    match h["kind"].as_str() {
        Some("keys") => format!("{} of {} keys", h["needed"], h["of"]),
        Some("locked") => "locked: no keys can sign".into(),
        Some("contract") => {
            let inner: Vec<String> = h["inner"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|i| {
                    format!(
                        "{} {} ({})",
                        i["path"].as_str().unwrap_or("?"),
                        i["address"].as_str().unwrap_or("?"),
                        held(&i["held_by"])
                    )
                })
                .collect();
            let fns = h["functions"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let mut s = format!(
                "contract ({})",
                h["contract_kind"].as_str().unwrap_or("?").replace('_', " ")
            );
            if h["can_replace_own_code"] == false {
                s.push_str(", cannot replace its code");
            } else if h["can_replace_own_code"] == true {
                s.push_str(", CAN replace its code");
            }
            if !fns.is_empty() {
                s.push_str(&format!("; can call: {fns}"));
            }
            if !inner.is_empty() {
                s.push_str(&format!("; held by {}", inner.join("; ")));
            }
            s
        }
        Some("unresolved") => format!("unresolved: {}", h["reason"].as_str().unwrap_or("")),
        Some(k) => k.replace('_', " "),
        None => "?".into(),
    }
}

fn print_report(r: &Value) {
    println!(
        "{} ({})",
        r["contract"].as_str().unwrap_or("?"),
        r["network"].as_str().unwrap_or("?")
    );
    if let Some(p) = r["protocol"].as_str() {
        println!("Protocol: {p}");
    }
    let code = &r["code"];
    match code["kind"].as_str() {
        Some("wasm") if code["can_replace_own_code"] == true => println!(
            "Code: CAN be replaced ({})",
            code["replace_via"]
                .as_array()
                .map(|a| a
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", "))
                .unwrap_or_default()
        ),
        Some("wasm") => println!("Code: cannot be replaced by this contract"),
        Some("external_ref") => println!(
            "Code: set by {} (shared executable)",
            code["owner"].as_str().unwrap_or("?")
        ),
        Some("stellar_asset") => println!("Code: Stellar Asset Contract (fixed)"),
        _ => {}
    }
    let roles = r["roles"].as_array().cloned().unwrap_or_default();
    if roles.is_empty() {
        println!("Roles: none stored");
    } else {
        println!("Roles:");
        for x in &roles {
            println!(
                "  {:<28} {}  {}",
                x["path"].as_str().unwrap_or("?"),
                x["address"].as_str().unwrap_or("?"),
                held(&x["held_by"])
            );
        }
    }
    let fns = r["admin_functions"].as_array().cloned().unwrap_or_default();
    if !fns.is_empty() {
        println!("Admin functions:");
        for f in &fns {
            println!(
                "  {:<40} {}",
                f["signature"].as_str().unwrap_or("?"),
                f["meaning"].as_str().unwrap_or("")
            );
            println!("  {:<40} who: {}", "", f["who"].as_str().unwrap_or("?"));
        }
    }
    for a in r["asset_powers"].as_array().cloned().unwrap_or_default() {
        if let Some(reason) = a["unresolved"].as_str() {
            println!(
                "Asset at {}: not read ({reason})",
                a["path"].as_str().unwrap_or("?")
            );
            continue;
        }
        let bal = a["balance"]["amount"]
            .as_str()
            .map(|s| format!(", holds {s} stroops"))
            .unwrap_or_default();
        println!(
            "Asset {}: issuer can freeze this balance: {}; can claw it back: {}{}",
            a["asset"].as_str().unwrap_or("?"),
            a["can_freeze_balance"],
            a["can_claw_back_balance"],
            bal
        );
    }
    let f = &r["network_freeze"];
    let touching = f["touching_this"].as_array().map_or(0, Vec::len);
    if f["read"] == false {
        println!(
            "CAP-77: not read ({})",
            f["error"].as_str().unwrap_or("unknown error")
        );
    } else {
        println!(
            "CAP-77: {} keys frozen on the network, {} touch this contract or its roles",
            f["frozen_keys_on_network"], touching
        );
    }
    if let Some(line) = wait_skip(&r["wait_skip"]) {
        println!("{line}");
    }
    for d in r["delays"].as_array().cloned().unwrap_or_default() {
        println!("Delay: {}", d["text"].as_str().unwrap_or(""));
    }
    for d in r["notes"].as_array().cloned().unwrap_or_default() {
        println!("Note: {}", d["text"].as_str().unwrap_or(""));
    }
    for l in r["limits"].as_array().cloned().unwrap_or_default() {
        println!("Limit: {}", l.as_str().unwrap_or(""));
    }
}

/// One line on whether the wait before an upgrade can be skipped, worded from what ran.
fn wait_skip(t: &Value) -> Option<String> {
    let list = |k: &str, by: &str| -> String {
        let all = t[k].as_array().into_iter().flatten();
        all.filter_map(Value::as_str).collect::<Vec<_>>().join(by)
    };
    let ledger = &t["ledger"];
    Some(match t["outcome"].as_str()? {
        "skipped" => format!(
            "Wait: CAN be skipped. {} replaced the code in one simulated transaction (ledger {ledger}), signed by {}",
            list("steps", ", then "),
            list("needs", " and ")
        ),
        "refused" => {
            let tried = list("tried", ", ");
            let tried = if tried.is_empty() { "no switch or delay setting to try".into() } else { format!("tried {tried}") };
            format!("Wait: not skipped in simulation ({tried}; ledger {ledger}). Another way may exist")
        }
        _ => format!("Wait: skipping it was not tested ({})", t["why"].as_str().unwrap_or("unknown")),
    })
}
