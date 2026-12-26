//! Records every RPC and Horizon response the golden reports read, by running
//! them live through a recording transport. Contract code comes from the local
//! cache, or live without being recorded (it is third-party code); any hash
//! fetched live is printed so it can be added to fixtures/wasm/SOURCES.tsv.
//! cargo run -p lever-graph --example record_reports

use std::cell::RefCell;

use lever_graph::{CodeSource, DirCode, Error, Resolver, RpcCode};
use lever_rpc::{FixtureTransport, Horizon, HttpTransport, Rpc};

const RPC: &str = "https://rpc.lightsail.network";
pub const CONTRACTS: &[&str] = &[
    "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4",
    "CBQDHNBFBZYE4MKPWBSJOPIYLW4SFSXAXUTSXJN76GNKYVYPCKWC6QUK",
    "CAJJZSGMMM3PD7N33TAPHGBUGTB43OC73HVIK2L2G6BNGGGYOSSYBXBD",
    "CDKFHFJIET3A73A2YN4KV7NSV32S6YGQMUFH3DNJXLBWL4SKEGVRNFKI",
    "CCS4AZ5ORM6VLLPJTJUFRNXWBMHOO3L5WHHRPL2ZMILE35ZDMQFHOQMJ",
    "CCOQM6S7ICIUWA225O5PSJWUBEMXGFSSW2PQFO6FP4DQEKMS5DASRGRR",
    "CBAKAZUEJBAFA2DCGBRS2WKJT3FNIMJBHTFL76AY7XMAVEINQNNIQWAO",
    "CACUXRNBUFV7BFPKUDLVJFQI6H7EHHNSJPOFJSCWJCYUUYMORM6C63AL",
];

struct CacheThenLive<'a> {
    dir: DirCode,
    live: RpcCode<'a, HttpTransport>,
    missing: RefCell<Vec<String>>,
}

impl CodeSource for CacheThenLive<'_> {
    fn wasm(&self, hash: &str) -> Result<Vec<u8>, Error> {
        self.dir.wasm(hash).or_else(|_| {
            self.missing.borrow_mut().push(hash.to_string());
            self.live.wasm(hash)
        })
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");
    let t = FixtureTransport::record(format!("{root}/rpc"), HttpTransport::new());
    let rpc = Rpc::new(RPC, &t);
    let horizon = Horizon::new("https://horizon.stellar.org", &t);
    let plain = Rpc::new(RPC, HttpTransport::new());
    let code = CacheThenLive {
        dir: DirCode::open(format!("{root}/wasm/cache"))?,
        live: RpcCode(&plain),
        missing: RefCell::new(vec![]),
    };
    let r = Resolver {
        rpc: &rpc,
        horizon: &horizon,
        code: &code,
        max_depth: 3,
        simulate_calls: true,
        only_code_functions: false,
    };
    for id in CONTRACTS {
        let rep = r.report("mainnet", id)?;
        println!(
            "{id}: {} roles, {} asset powers",
            rep.roles.len(),
            rep.asset_powers.len()
        );
    }
    for h in code.missing.borrow().iter() {
        println!("not in cache, fetched live: {h}");
    }
    Ok(())
}
