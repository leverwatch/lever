//! Prints a report from recorded fixtures and the local Wasm cache.
//! cargo run -p lever-graph --example report_offline -- <contract-id>
use lever_graph::{DirCode, Resolver};
use lever_rpc::{FixtureTransport, Horizon, Rpc};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");
    let t = FixtureTransport::replay(format!("{root}/rpc"));
    let rpc = Rpc::new("https://rpc.lightsail.network", &t);
    let horizon = Horizon::new("https://horizon.stellar.org", &t);
    let code = DirCode::open(format!("{root}/wasm/cache"))?;
    let r = Resolver {
        rpc: &rpc,
        horizon: &horizon,
        code: &code,
        max_depth: 3,
        simulate_calls: true,
        only_code_functions: false,
    };
    let id = std::env::args()
        .nth(1)
        .ok_or("usage: report_offline <contract-id>")?;
    println!(
        "{}",
        serde_json::to_string_pretty(&r.report("mainnet", &id)?)?
    );
    Ok(())
}
