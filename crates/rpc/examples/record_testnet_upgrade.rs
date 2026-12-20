//! Records the getEvents response for Lever's own testnet contract, which was
//! upgraded from v1 to v2 on 20 Dec 2026 (tx 8ce88111...). Events stay in the
//! RPC's window for about 7 days, so this had to be recorded that week.
//! cargo run -p lever-rpc --example record_testnet_upgrade
use lever_rpc::{FixtureTransport, HttpTransport, Rpc};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/rpc");
    let t = FixtureTransport::record(dir, HttpTransport::new());
    let rpc = Rpc::new("https://soroban-testnet.stellar.org", &t);
    let page = rpc.system_events(
        &["CCQWCWPQGLMNYENWCM7OC2XPVY4QOCAPBB46M44O6K57HIDOVFT4X6AW".to_string()],
        Some(6_352_200),
        None,
        100,
    )?;
    println!(
        "{} events, latest ledger {}",
        page.events.len(),
        page.latest_ledger
    );
    Ok(())
}
