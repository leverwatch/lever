//! Which network a command reads, and how: live, recorded or replayed.

use std::path::PathBuf;

use clap::Args;
use lever_graph::report::ContractReport;
use lever_graph::{CodeSource, DirCode, Resolver, RpcCode};
use lever_rpc::{FixtureTransport, Horizon, HttpTransport, Rpc, Transport};

use crate::Res;

pub const MAINNET_RPC: &str = "https://rpc.lightsail.network";
pub const MAINNET_HORIZON: &str = "https://horizon.stellar.org";
pub const TESTNET_RPC: &str = "https://soroban-testnet.stellar.org";
pub const TESTNET_HORIZON: &str = "https://horizon-testnet.stellar.org";

#[derive(Args, Clone)]
pub struct Net {
    /// mainnet or testnet
    #[arg(long, default_value = "mainnet")]
    pub network: String,
    #[arg(long)]
    pub rpc: Option<String>,
    #[arg(long)]
    pub horizon: Option<String>,
    /// Replay recorded responses from fixtures/ instead of calling the network.
    #[arg(long)]
    pub offline: bool,
    /// Folder of recorded responses used with --offline.
    #[arg(long, default_value = "fixtures/rpc")]
    pub fixtures: PathBuf,
    /// Save every response read live into this folder, for later --offline runs.
    #[arg(long, conflicts_with = "offline")]
    pub record: Option<PathBuf>,
    /// Folder of .wasm files matched by hash; used first, then the ledger.
    #[arg(long, default_values = ["fixtures/wasm/cache", "fixtures/wasm/own"])]
    pub wasm_dir: Vec<PathBuf>,
}

pub struct Conn {
    pub network: String,
    pub rpc: Rpc<Box<dyn Transport>>,
    pub horizon: Horizon<Box<dyn Transport>>,
    /// Never recorded: contract code belongs to its authors and must not land in fixtures.
    code_rpc: Rpc<Box<dyn Transport>>,
}

pub fn connect(n: &Net) -> Res<Conn> {
    let (rpc_url, hz_url) = match n.network.as_str() {
        "mainnet" => (MAINNET_RPC, MAINNET_HORIZON),
        "testnet" => (TESTNET_RPC, TESTNET_HORIZON),
        other => return Err(format!("unknown network {other}; use mainnet or testnet").into()),
    };
    let make = || -> Box<dyn Transport> {
        if n.offline {
            Box::new(FixtureTransport::replay(&n.fixtures))
        } else if let Some(dir) = &n.record {
            Box::new(FixtureTransport::record(dir, HttpTransport::new()))
        } else {
            Box::new(HttpTransport::new())
        }
    };
    let rpc_url = n.rpc.clone().unwrap_or(rpc_url.into());
    Ok(Conn {
        network: n.network.clone(),
        rpc: Rpc::new(rpc_url.clone(), make()),
        horizon: Horizon::new(n.horizon.clone().unwrap_or(hz_url.into()), make()),
        code_rpc: Rpc::new(
            rpc_url,
            Box::new(HttpTransport::new()) as Box<dyn Transport>,
        ),
    })
}

/// Local Wasm first (offline runs need it), then the ledger when online.
pub struct Code<'a> {
    dirs: Vec<DirCode>,
    live: Option<RpcCode<'a, Box<dyn Transport>>>,
}

impl CodeSource for Code<'_> {
    fn wasm(&self, hash: &str) -> Result<Vec<u8>, lever_graph::Error> {
        for d in &self.dirs {
            if let Ok(w) = d.wasm(hash) {
                return Ok(w);
            }
        }
        match &self.live {
            Some(l) => l.wasm(hash),
            None => Err(lever_graph::Error::Unexpected(format!(
                "Wasm {hash} is not in the local folder; offline runs need `cargo run -p lever-wasm --example record_wasm` first"
            ))),
        }
    }
}

pub fn code<'a>(c: &'a Conn, n: &Net) -> Code<'a> {
    Code {
        dirs: n
            .wasm_dir
            .iter()
            .filter_map(|d| DirCode::open(d).ok())
            .collect(),
        live: (!n.offline).then_some(RpcCode(&c.code_rpc)),
    }
}

pub fn report(c: &Conn, n: &Net, contract: &str, simulate: bool) -> Res<ContractReport> {
    let code = code(c, n);
    let r = Resolver {
        rpc: &c.rpc,
        horizon: &c.horizon,
        code: &code,
        max_depth: 3,
        simulate_calls: simulate,
        only_code_functions: false,
    };
    Ok(r.report(&c.network, contract)?)
}
