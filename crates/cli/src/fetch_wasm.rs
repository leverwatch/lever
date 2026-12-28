//! `lever fetch-wasm`: contract code by hash, kept only if its SHA-256 matches.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Args;
use lever_graph::{CodeSource, RpcCode};
use lever_rpc::{HttpTransport, Rpc, Transport};

use crate::files::sha256;
use crate::net::MAINNET_RPC;
use crate::Res;

#[derive(Args)]
pub struct FetchWasmArgs {
    #[arg(long, default_value = "fixtures/wasm/SOURCES.tsv")]
    sources: PathBuf,
    #[arg(long, default_value = "fixtures/wasm/cache")]
    out: PathBuf,
    #[arg(long, default_value = MAINNET_RPC)]
    rpc: String,
}

pub fn run(FetchWasmArgs { sources, out, rpc }: FetchWasmArgs) -> Res<ExitCode> {
    let rpc = Rpc::new(rpc, Box::new(HttpTransport::new()) as Box<dyn Transport>);
    let live = RpcCode(&rpc);
    std::fs::create_dir_all(&out)?;
    let (mut fetched, mut kept) = (0, 0);
    for line in std::fs::read_to_string(&sources)?.lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        let [label, _contract, hash, ..] = cols.as_slice() else {
            continue;
        };
        // labels become file names; refuse anything that could leave the folder
        if label.is_empty()
            || !label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
            || label.contains("..")
        {
            return Err(format!("unsafe label in {}: {label:?}", sources.display()).into());
        }
        let path = out.join(format!("{label}.wasm"));
        if std::fs::read(&path).is_ok_and(|b| sha256(&b) == *hash) {
            kept += 1;
            continue;
        }
        let code = live.wasm(hash)?;
        let got = sha256(&code);
        if got != *hash {
            return Err(format!("{label}: SHA-256 {got} does not match {hash}; not saved").into());
        }
        std::fs::write(&path, &code)?;
        fetched += 1;
    }
    println!("{fetched} fetched, {kept} already present, all checked by SHA-256");
    Ok(ExitCode::SUCCESS)
}
