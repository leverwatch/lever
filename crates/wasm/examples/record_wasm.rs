//! Fetches the mainnet Wasm the golden tests read into fixtures/wasm/cache (gitignored).
//!
//! The binaries belong to their authors, so the repo only stores SOURCES.tsv
//! (contract ID and Wasm SHA-256). This fetches each one by hash and refuses
//! any download whose SHA-256 does not match.
//!
//!   cargo run -p lever-wasm --example record_wasm            fetch what is missing
//!   cargo run -p lever-wasm --example record_wasm -- refresh  re-resolve contracts, rewrite SOURCES.tsv

use std::fmt::Write as _;
use std::path::Path;

use lever_rpc::{keys, HttpTransport, Rpc};
use sha2::{Digest, Sha256};
use stellar_xdr::{ContractExecutable, Hash, LedgerEntryData, ScVal};

const RPC: &str = "https://rpc.lightsail.network";
const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/wasm");
const CONTRACTS: &[(&str, &str)] = &[
    (
        "soroswap-aggregator-v3",
        "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4",
    ),
    (
        "soroswap-router",
        "CAG5LRYQ5JVEUI5TEID72EYOVX44TTUJT5BQR2J6J77FH65PCCFAJDDH",
    ),
    (
        "soroswap-factory",
        "CA4HEQTL2WPEUYKYKCDOHCDNIV4QHNJ7EL4J4NQ6VADP7SYHVRYZ7AW2",
    ),
    (
        "blend-backstop-v2.1",
        "CCS4AZ5ORM6VLLPJTJUFRNXWBMHOO3L5WHHRPL2ZMILE35ZDMQFHOQMJ",
    ),
    (
        "blend-emitter",
        "CCOQM6S7ICIUWA225O5PSJWUBEMXGFSSW2PQFO6FP4DQEKMS5DASRGRR",
    ),
    (
        "blend-pool-factory-v2.1",
        "CACUXRNBUFV7BFPKUDLVJFQI6H7EHHNSJPOFJSCWJCYUUYMORM6C63AL",
    ),
    (
        "blend-comet-v1.1",
        "CASYAKK3SHDN6S2E6IUOBVRXT3KKPVQCVQO4GNBDTVE6XZQQMW4UMIHE",
    ),
    (
        "blend-pool-fixed",
        "CAJJZSGMMM3PD7N33TAPHGBUGTB43OC73HVIK2L2G6BNGGGYOSSYBXBD",
    ),
    (
        "aquarius-router",
        "CBQDHNBFBZYE4MKPWBSJOPIYLW4SFSXAXUTSXJN76GNKYVYPCKWC6QUK",
    ),
    (
        "defindex-factory",
        "CDKFHFJIET3A73A2YN4KV7NSV32S6YGQMUFH3DNJXLBWL4SKEGVRNFKI",
    ),
    (
        "defindex-strategy-blend-usdc-fixed",
        "CDB2WMKQQNVZMEBY7Q7GZ5C7E7IAFSNMZ7GGVD6WKTCEWK7XOIAVZSAP",
    ),
    (
        "usdc-sac-admin",
        "CCPLJV7AKKFIE4LXFVUWZXDI2HNLEC7U3CQHAMVDLYHQFGMGVTCR4D5W",
    ),
    (
        "eurc-sac-admin",
        "CDCGJQS74ZKTL6TSP6JCXLEKOFO7RSA76QQCJD7PIIRZ2RLKPRZRHLRP",
    ),
    (
        "blend-pool-fixed-v2.1-admin",
        "CDGQFAOSQXRZEEVAXL4CIWNJZJINYOHYRGFRUCWSNIMW2LBOVLUC3CPK",
    ),
];

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn fetch_code(rpc: &Rpc<HttpTransport>, hash_hex: &str) -> Res<Vec<u8>> {
    let mut h = [0u8; 32];
    for (i, b) in h.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hash_hex[i * 2..i * 2 + 2], 16)?;
    }
    let found = rpc.ledger_entries(&[keys::contract_code(&Hash(h))])?;
    let LedgerEntryData::ContractCode(c) = &found
        .first()
        .ok_or("code entry not found (archived?)")?
        .data
    else {
        return Err("not contract code".into());
    };
    let got = hex(&Sha256::digest(c.code.as_slice()));
    if got != hash_hex {
        return Err(format!("sha256 mismatch: expected {hash_hex}, got {got}").into());
    }
    Ok(c.code.to_vec())
}

fn refresh(rpc: &Rpc<HttpTransport>) -> Res<()> {
    let mut tsv = String::from("label\tcontract\twasm_sha256\tinstance_last_modified_ledger\n");
    for (label, id) in CONTRACTS {
        let inst = rpc.ledger_entries(&[keys::contract_instance(&keys::contract_id(id)?)])?;
        let entry = inst.first().ok_or("instance not found")?;
        let LedgerEntryData::ContractData(cd) = &entry.data else {
            return Err("not contract data".into());
        };
        let ScVal::ContractInstance(i) = &cd.val else {
            return Err("not an instance".into());
        };
        let ContractExecutable::Wasm(hash) = &i.executable else {
            println!("{label}: not a wasm executable, skipped");
            continue;
        };
        writeln!(
            tsv,
            "{label}\t{id}\t{}\t{}",
            hex(&hash.0),
            entry.last_modified_ledger
        )?;
    }
    std::fs::write(format!("{DIR}/SOURCES.tsv"), tsv)?;
    println!("SOURCES.tsv rewritten at ledger {}", rpc.latest_ledger()?);
    Ok(())
}

fn main() -> Res<()> {
    let rpc = Rpc::new(RPC, HttpTransport::new());
    if std::env::args().nth(1).as_deref() == Some("refresh") {
        refresh(&rpc)?;
    }
    let cache = Path::new(DIR).join("cache");
    std::fs::create_dir_all(&cache)?;
    let sources = std::fs::read_to_string(format!("{DIR}/SOURCES.tsv"))?;
    for line in sources.lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        let (label, hash) = (cols[0], cols[2]);
        let path = cache.join(format!("{label}.wasm"));
        if path.exists() && hex(&Sha256::digest(std::fs::read(&path)?)) == hash {
            continue;
        }
        let code = fetch_code(&rpc, hash)?;
        std::fs::write(&path, &code)?;
        println!("{label}: {} bytes", code.len());
    }
    Ok(())
}
