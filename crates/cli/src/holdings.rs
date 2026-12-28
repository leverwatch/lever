//! `lever holdings`: what a contract holds, and what it is worth.

use std::process::ExitCode;

use clap::Args;

use crate::net::{connect, report, Net};
use crate::Res;

#[derive(Args)]
pub struct HoldingsArgs {
    contract: String,
    #[command(flatten)]
    net: Net,
    /// SEP-40 oracle to price with; the default is the one the mapped Blend pools use.
    #[arg(long, default_value = lever_graph::value::DEFAULT_ORACLE)]
    oracle: String,
    #[arg(long)]
    json: bool,
}

pub fn run(
    HoldingsArgs {
        contract,
        net,
        oracle,
        json,
    }: HoldingsArgs,
) -> Res<ExitCode> {
    let c = connect(&net)?;
    let o = lever_graph::value::oracle(&c.rpc, &oracle)?;
    let r = report(&c, &net, &contract, false)?;
    let h = lever_graph::value::holdings(&c.rpc, &o, &r)?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({ "oracle": o, "holdings": h }))?
        );
    } else {
        println!("{contract} priced by {} (base {})", o.contract, o.base);
        for x in &h.holdings {
            let v = x
                .value
                .map(|v| format!("{v:.2} {}", o.base))
                .unwrap_or_else(|| x.unpriced.clone().unwrap_or_default());
            println!(
                "  {:>24}  {}  ({}, found in {})",
                format!("{:.7}", x.amount.parse::<f64>().unwrap_or(0.0) / 1e7),
                x.asset,
                v,
                x.found_by
            );
        }
        println!("  total priced: {:.2} {}", h.total, o.base);
    }
    Ok(ExitCode::SUCCESS)
}
