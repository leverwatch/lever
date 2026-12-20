//! Re-records the mainnet responses the rpc tests replay.
//! Run: cargo run -p lever-rpc --example record_fixtures
//! The recorded state is dated by the ledger in each response; tests pin those values.

use lever_rpc::{keys, FixtureTransport, Horizon, HttpTransport, Rpc};
use stellar_xdr::ConfigSettingId;

const RPC: &str = "https://rpc.lightsail.network";
const HORIZON: &str = "https://horizon.stellar.org";
const AGGREGATOR: &str = "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4";
const MORE_INSTANCES: [&str; 4] = [
    "CBQDHNBFBZYE4MKPWBSJOPIYLW4SFSXAXUTSXJN76GNKYVYPCKWC6QUK", // aquarius router
    "CAJJZSGMMM3PD7N33TAPHGBUGTB43OC73HVIK2L2G6BNGGGYOSSYBXBD", // blend pool "Fixed"
    "CDKFHFJIET3A73A2YN4KV7NSV32S6YGQMUFH3DNJXLBWL4SKEGVRNFKI", // defindex factory
    "CCS4AZ5ORM6VLLPJTJUFRNXWBMHOO3L5WHHRPL2ZMILE35ZDMQFHOQMJ", // blend backstop v2.1
];
const ACCOUNTS: [&str; 3] = [
    "GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER",
    "GAX2VVWVHU5YQY5J3NJBXKHI3FFKZN54BE6GRJCWSIKSBZTQWJJNJMPC",
    "GAV5FBMKD2ZF4X2MGWDNQYUP7KFL7MRM6HZBY7HKQLB4BRHSCCX5J6VS",
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/rpc");
    let t = FixtureTransport::record(dir, HttpTransport::new());
    let rpc = Rpc::new(RPC, &t);
    let cap77 = rpc.ledger_entries(&[
        keys::config_setting(ConfigSettingId::FrozenLedgerKeys),
        keys::config_setting(ConfigSettingId::FreezeBypassTxs),
    ])?;
    println!("cap-77 entries: {}", cap77.len());
    let inst = rpc.ledger_entries(&[keys::contract_instance(&keys::contract_id(AGGREGATOR)?)])?;
    println!("aggregator instance entries: {}", inst.len());
    for id in MORE_INSTANCES {
        let e = rpc.ledger_entries(&[keys::contract_instance(&keys::contract_id(id)?)])?;
        println!("{id}: {}", e.len());
    }
    let horizon = Horizon::new(HORIZON, &t);
    for a in ACCOUNTS {
        let acc = horizon.account(a)?;
        println!("{a}: {}", if acc.is_some() { "found" } else { "missing" });
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Ok(())
}
