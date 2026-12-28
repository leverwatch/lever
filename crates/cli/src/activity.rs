//! `lever activity`: what an account has been doing.

use std::process::ExitCode;

use clap::Args;
use lever_graph::activity::KeyActivity;

use crate::net::{connect, Net};
use crate::Res;

#[derive(Args)]
pub struct ActivityArgs {
    account: String,
    #[command(flatten)]
    net: Net,
    #[arg(long)]
    json: bool,
}

pub fn run(ActivityArgs { account, net, json }: ActivityArgs) -> Res<ExitCode> {
    let c = connect(&net)?;
    let a = lever_graph::activity::read(&c.horizon, &account)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&a)?);
    } else {
        print_activity(&a);
    }
    Ok(ExitCode::SUCCESS)
}

fn print_activity(a: &KeyActivity) {
    println!(
        "{} (Horizon history from ledger {} up to {})",
        a.account, a.history_from_ledger, a.as_of
    );
    match &a.last_sent {
        Some(s) => println!("  last sent: {} ({}, tx {})", s.time, s.kind, s.tx),
        None => println!("  last sent: nothing in the history read"),
    }
    println!(
        "  last {} days: sent on {} days, {} operations, {} contract calls to {} contracts",
        a.recent_days,
        a.active_days_recent,
        a.sent_recent,
        a.contract_calls_recent,
        a.contracts_called_recent
    );
    println!(
        "  privileged-looking calls in the last {} days: {} ({} calls found inside batches)",
        a.history_days,
        a.privileged_calls.len(),
        a.batched_calls
    );
    for c in &a.privileged_calls {
        println!(
            "    {}  {}  {}{} ({})  tx {}",
            c.time,
            c.contract,
            c.function,
            c.via
                .as_ref()
                .map(|v| format!(" inside {v}"))
                .unwrap_or_default(),
            c.category.label(),
            c.tx
        );
        if let Some(h) = &c.code_hash {
            println!("      names Wasm {h}");
        }
    }
    if !a.complete {
        println!(
            "  read stopped at the page limit, back to {}",
            a.read_back_to.as_deref().unwrap_or("?")
        );
    }
    for l in &a.limits {
        println!("  limit: {l}");
    }
}
