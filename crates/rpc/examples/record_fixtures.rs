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
const ACCOUNTS: [&str; 10] = [
    "GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER", // soroswap aggregator admin
    "GAX2VVWVHU5YQY5J3NJBXKHI3FFKZN54BE6GRJCWSIKSBZTQWJJNJMPC", // blend Fixed pool admin
    "GAV5FBMKD2ZF4X2MGWDNQYUP7KFL7MRM6HZBY7HKQLB4BRHSCCX5J6VS", // aquarius Admin
    "GA6MVTGQDCJPP27IAMG6PSDTWOJYTD3NUTLR2W54ADBCBY7OID5YUDSI", // aquarius EmPauseAdmins[0]
    "GCGZ6E5RBUKLNB4VZ5RC65C4QMBSBJ3COVRRJCWAMCXJC36LB7YYWEKM", // aquarius EmergencyAdmin
    "GBVQPX2LQ55HLRMLIWBEYVVQL3SZ5RFPRKYLRSLZU4XRIWAXW2KQIMMD", // aquarius OperationsAdmin
    "GCXYKA3BM574WC6TWESEDUGUJTNQ5SVCFMHWLQ634H5FTE7FYPV3JH3X", // aquarius Operator
    "GA6MA665XVKHTQUZVSMUKUPGT7OREJNCLAZ5ZEH5CXPKYTWFJKZ3YSEK", // aquarius PauseAdmin
    "GB57YDVGLL2BAVOXHPXYCZR77J4MLPLMGJKFMTUKMHFI2AEGS4SGGW7N", // aquarius SystemFeeAdmin
    "GAJZKZVWJ237N23KAGBRIFNVE7KOUF27OTIKQPXF3TIJEGYM776WL35P", // defindex factory Admin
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
