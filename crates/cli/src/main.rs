mod compare;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use lever_graph::manifest::{check, Manifest, Verdict};
use lever_graph::report::ContractReport;
use lever_graph::watch::{self, Alert, Snapshot};
use lever_graph::{CodeSource, DirCode, Resolver, RpcCode};
use lever_rpc::{FixtureTransport, Horizon, HttpTransport, Rpc, Transport};
use serde_json::Value;

#[derive(Parser)]
#[command(name = "lever", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Args, Clone)]
struct Net {
    /// mainnet or testnet
    #[arg(long, default_value = "mainnet")]
    network: String,
    #[arg(long)]
    rpc: Option<String>,
    #[arg(long)]
    horizon: Option<String>,
    /// Replay recorded responses from fixtures/ instead of calling the network.
    #[arg(long)]
    offline: bool,
    /// Folder of recorded responses used with --offline.
    #[arg(long, default_value = "fixtures/rpc")]
    fixtures: PathBuf,
    /// Save every response read live into this folder, for later --offline runs.
    #[arg(long, conflicts_with = "offline")]
    record: Option<PathBuf>,
    /// Folder of .wasm files matched by hash; used first, then the ledger.
    #[arg(long, default_values = ["fixtures/wasm/cache", "fixtures/wasm/own"])]
    wasm_dir: Vec<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// Map who can change, pause or drain one contract.
    Scan {
        contract: String,
        #[command(flatten)]
        net: Net,
        /// Print the full JSON report.
        #[arg(long)]
        json: bool,
        /// Skip asking the network who must authorize each admin function.
        #[arg(long)]
        no_simulate: bool,
    },
    /// Release check: what a new build could do that the contract's running code cannot. Exits 1
    /// if it adds a power that --allow does not accept.
    Compare(compare::CompareArgs),
    /// Check a powers manifest against the chain, and look for its declaration on the Lever
    /// registry by an address that holds a role. Exits 1 if any claim differs, 3 if no claim
    /// could be checked.
    Check {
        manifest: PathBuf,
        #[command(flatten)]
        net: Net,
        #[arg(long)]
        json: bool,
        /// Lever registry contract holding manifest declarations.
        #[arg(long, default_value = lever_graph::declarations::TESTNET_REGISTRY)]
        registry: String,
        /// Network the registry lives on.
        #[arg(long, default_value = "testnet")]
        registry_network: String,
    },
    /// Show what an account has been doing: when it last sent a transaction, how often,
    /// and which calls with privileged-looking names it made, read from Horizon history.
    Activity {
        account: String,
        #[command(flatten)]
        net: Net,
        #[arg(long)]
        json: bool,
    },
    /// What a contract holds and what it is worth: every token it references, plus every token
    /// the price oracle covers, priced by that oracle (read by simulation).
    Holdings {
        contract: String,
        #[command(flatten)]
        net: Net,
        /// SEP-40 oracle to price with; the default is the one the mapped Blend pools use.
        #[arg(long, default_value = lever_graph::value::DEFAULT_ORACLE)]
        oracle: String,
        #[arg(long)]
        json: bool,
    },
    /// Check Lever against reality: every code replacement the RPC still keeps (about 7 days),
    /// whose authorization its transaction carried, and whether that is who Lever names.
    Upgrades {
        /// First ledger to read; default is just inside the RPC's retention window.
        #[arg(long)]
        from_ledger: Option<u32>,
        #[command(flatten)]
        net: Net,
        /// Write the JSON result here as well as printing a summary.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// A wide pass over a contract directory: whether each contract can replace its code and
    /// whose signature that takes. Reads a clone of StellarExpert's public directory.
    Census {
        /// Folder holding accounts/C*.json, such as a clone of stellar-expert/public-directory.
        #[arg(long)]
        directory: PathBuf,
        #[arg(long, default_value = "census.json")]
        out: PathBuf,
        #[arg(long, default_value_t = 6)]
        workers: usize,
        #[arg(long, default_value = MAINNET_RPC)]
        rpc: String,
        #[arg(long, default_value = MAINNET_HORIZON)]
        horizon: String,
    },
    /// Run the watcher once: read events and contracts, update the state file, write alerts.
    Watch {
        /// protocols.json, or a file with one contract ID per line
        #[arg(long, default_value = "protocols.json")]
        contracts: PathBuf,
        #[arg(long, default_value = "watch-state.json")]
        state: PathBuf,
        /// Folder for alerts.json and alerts.atom
        #[arg(long, default_value = "watch-out")]
        out: PathBuf,
        #[command(flatten)]
        net: Net,
    },
    /// Download the mainnet Wasm listed in SOURCES.tsv by hash, refusing any whose SHA-256 differs.
    FetchWasm {
        #[arg(long, default_value = "fixtures/wasm/SOURCES.tsv")]
        sources: PathBuf,
        #[arg(long, default_value = "fixtures/wasm/cache")]
        out: PathBuf,
        #[arg(long, default_value = MAINNET_RPC)]
        rpc: String,
    },
    /// Write a report for every contract in protocols.json under a new versioned folder.
    Publish {
        #[arg(long, default_value = "protocols.json")]
        protocols: PathBuf,
        #[arg(long, default_value = "public")]
        out: PathBuf,
        /// Manifests to check and publish (each file's own network is used).
        #[arg(long, default_values = ["manifests/examples/blend.json", "manifests/examples/soroswap.json", "manifests/examples/defindex.json", "manifests/examples/aquarius.json", "manifests/demo-protocol.json"])]
        manifests: Vec<PathBuf>,
        /// Watcher output folder whose alerts.json and runs.json are published alongside.
        #[arg(long, default_value = "watch-out")]
        watch_out: PathBuf,
        #[command(flatten)]
        net: Net,
    },
}

const MAINNET_RPC: &str = "https://rpc.lightsail.network";
const MAINNET_HORIZON: &str = "https://horizon.stellar.org";
const TESTNET_RPC: &str = "https://soroban-testnet.stellar.org";
const TESTNET_HORIZON: &str = "https://horizon-testnet.stellar.org";

type Res<T> = Result<T, Box<dyn std::error::Error>>;

struct Conn {
    network: String,
    rpc: Rpc<Box<dyn Transport>>,
    horizon: Horizon<Box<dyn Transport>>,
    /// Never recorded: contract code belongs to its authors and must not land in fixtures.
    code_rpc: Rpc<Box<dyn Transport>>,
}

fn connect(n: &Net) -> Res<Conn> {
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
struct Code<'a> {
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

fn code<'a>(c: &'a Conn, n: &Net) -> Code<'a> {
    Code {
        dirs: n
            .wasm_dir
            .iter()
            .filter_map(|d| DirCode::open(d).ok())
            .collect(),
        live: (!n.offline).then_some(RpcCode(&c.code_rpc)),
    }
}

fn report(c: &Conn, n: &Net, contract: &str, simulate: bool) -> Res<ContractReport> {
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

fn held(h: &Value) -> String {
    match h["kind"].as_str() {
        Some("keys") => format!("{} of {} keys", h["needed"], h["of"]),
        Some("locked") => "locked: no keys can sign".into(),
        Some("contract") => {
            let inner: Vec<String> = h["inner"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|i| {
                    format!(
                        "{} {} ({})",
                        i["path"].as_str().unwrap_or("?"),
                        i["address"].as_str().unwrap_or("?"),
                        held(&i["held_by"])
                    )
                })
                .collect();
            let fns = h["functions"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let mut s = format!(
                "contract ({})",
                h["contract_kind"].as_str().unwrap_or("?").replace('_', " ")
            );
            if h["can_replace_own_code"] == false {
                s.push_str(", cannot replace its code");
            } else if h["can_replace_own_code"] == true {
                s.push_str(", CAN replace its code");
            }
            if !fns.is_empty() {
                s.push_str(&format!("; can call: {fns}"));
            }
            if !inner.is_empty() {
                s.push_str(&format!("; held by {}", inner.join("; ")));
            }
            s
        }
        Some("unresolved") => format!("unresolved: {}", h["reason"].as_str().unwrap_or("")),
        Some(k) => k.replace('_', " "),
        None => "?".into(),
    }
}

fn print_report(r: &Value) {
    println!(
        "{} ({})",
        r["contract"].as_str().unwrap_or("?"),
        r["network"].as_str().unwrap_or("?")
    );
    if let Some(p) = r["protocol"].as_str() {
        println!("Protocol: {p}");
    }
    let code = &r["code"];
    match code["kind"].as_str() {
        Some("wasm") if code["can_replace_own_code"] == true => println!(
            "Code: CAN be replaced ({})",
            code["replace_via"]
                .as_array()
                .map(|a| a
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", "))
                .unwrap_or_default()
        ),
        Some("wasm") => println!("Code: cannot be replaced by this contract"),
        Some("external_ref") => println!(
            "Code: set by {} (shared executable)",
            code["owner"].as_str().unwrap_or("?")
        ),
        Some("stellar_asset") => println!("Code: Stellar Asset Contract (fixed)"),
        _ => {}
    }
    let roles = r["roles"].as_array().cloned().unwrap_or_default();
    if roles.is_empty() {
        println!("Roles: none stored");
    } else {
        println!("Roles:");
        for x in &roles {
            println!(
                "  {:<28} {}  {}",
                x["path"].as_str().unwrap_or("?"),
                x["address"].as_str().unwrap_or("?"),
                held(&x["held_by"])
            );
        }
    }
    let fns = r["admin_functions"].as_array().cloned().unwrap_or_default();
    if !fns.is_empty() {
        println!("Admin functions:");
        for f in &fns {
            println!(
                "  {:<40} {}",
                f["signature"].as_str().unwrap_or("?"),
                f["meaning"].as_str().unwrap_or("")
            );
            println!("  {:<40} who: {}", "", f["who"].as_str().unwrap_or("?"));
        }
    }
    for a in r["asset_powers"].as_array().cloned().unwrap_or_default() {
        if let Some(reason) = a["unresolved"].as_str() {
            println!(
                "Asset at {}: not read ({reason})",
                a["path"].as_str().unwrap_or("?")
            );
            continue;
        }
        let bal = a["balance"]["amount"]
            .as_str()
            .map(|s| format!(", holds {s} stroops"))
            .unwrap_or_default();
        println!(
            "Asset {}: issuer can freeze this balance: {}; can claw it back: {}{}",
            a["asset"].as_str().unwrap_or("?"),
            a["can_freeze_balance"],
            a["can_claw_back_balance"],
            bal
        );
    }
    let f = &r["network_freeze"];
    let touching = f["touching_this"].as_array().map_or(0, Vec::len);
    if f["read"] == false {
        println!(
            "CAP-77: not read ({})",
            f["error"].as_str().unwrap_or("unknown error")
        );
    } else {
        println!(
            "CAP-77: {} keys frozen on the network, {} touch this contract or its roles",
            f["frozen_keys_on_network"], touching
        );
    }
    for d in r["delays"].as_array().cloned().unwrap_or_default() {
        println!("Delay: {}", d["text"].as_str().unwrap_or(""));
    }
    for d in r["notes"].as_array().cloned().unwrap_or_default() {
        println!("Note: {}", d["text"].as_str().unwrap_or(""));
    }
    for l in r["limits"].as_array().cloned().unwrap_or_default() {
        println!("Limit: {}", l.as_str().unwrap_or(""));
    }
}

fn contract_ids(path: &Path) -> Res<Vec<String>> {
    let text = std::fs::read_to_string(path)?;
    if let Ok(v) = serde_json::from_str::<Value>(&text) {
        let ids = v["protocols"]
            .as_array()
            .ok_or("protocols.json has no protocols list")?
            .iter()
            .flat_map(|p| p["contracts"].as_array().cloned().unwrap_or_default())
            .filter_map(|c| c["id"].as_str().map(str::to_string))
            .collect();
        return Ok(ids);
    }
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with('C'))
        .map(str::to_string)
        .collect())
}

/// RFC 3339 UTC time for the system clock, without pulling in a date crate.
/// Every account address holding a role, including roles inside contracts that hold one.
fn account_roles(roles: &[lever_graph::report::Role], prefix: &str) -> Vec<(String, String, bool)> {
    use lever_graph::report::HeldBy;
    let mut out = Vec::new();
    for r in roles {
        let path = format!("{prefix}{}", r.path);
        if r.address.starts_with('G') {
            out.push((path.clone(), r.address.clone(), r.pending));
        }
        if let HeldBy::Contract { inner, .. } = &r.held_by {
            out.extend(account_roles(inner, &format!("{path} > ")));
        }
    }
    out
}

fn print_activity(a: &lever_graph::activity::KeyActivity) {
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

fn now_rfc3339() -> String {
    utc(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64)
}

/// A Unix time as RFC 3339 UTC.
fn utc(secs: i64) -> String {
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // civil-from-days, Howard Hinnant's algorithm
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// `sha256sum`-format lines for every file under `dir`, sorted by path, so the
/// hash of this one file stands for the whole published version.
fn sha256_sums(dir: &Path) -> Res<String> {
    use sha2::{Digest, Sha256};
    fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let p = e?.path();
            if p.is_dir() {
                walk(&p, base, out)?;
            } else if p.file_name().is_some_and(|n| n != "SHA256SUMS") {
                let rel = p
                    .strip_prefix(base)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((rel, p));
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(dir, dir, &mut files)?;
    files.sort();
    let mut text = String::new();
    for (rel, p) in files {
        let h: String = Sha256::digest(std::fs::read(&p)?)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        text.push_str(&format!("{h}  {rel}\n"));
    }
    Ok(text)
}

/// 1 if any claim differs, 3 if there were claims and none could be checked, else 0.
fn check_exit_code(results: &[lever_graph::manifest::ClaimResult]) -> u8 {
    if results.iter().any(|x| x.verdict == Verdict::Differs) {
        1
    } else if !results.is_empty() && results.iter().all(|x| x.verdict == Verdict::CannotCheck) {
        3
    } else {
        0
    }
}

/// A JSON list kept between runs: a missing file is an empty list, a damaged one is an error,
/// never a silent restart.
fn load_list(path: &Path) -> Res<Vec<Value>> {
    match std::fs::read_to_string(path) {
        Ok(t) => serde_json::from_str(&t).map_err(|e| {
            format!(
                "{} cannot be read ({e}); fix or move it, then run again",
                path.display()
            )
            .into()
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

fn write_atomically(path: &Path, text: &str) -> Res<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Runs a manifest check and the registry lookup; returns the verdicts and the
/// JSON that `check --json` prints and `publish` stores.
fn check_manifest(
    manifest: &Path,
    net: &Net,
    registry: &str,
    registry_network: &str,
) -> Res<(lever_graph::manifest::CheckResult, Value)> {
    let m: Manifest = serde_json::from_str(&std::fs::read_to_string(manifest)?)?;
    let c = connect(net)?;
    let mut reports = HashMap::new();
    for k in &m.contracts {
        match report(&c, net, &k.id, true) {
            Ok(r) => {
                reports.insert(k.id.clone(), serde_json::to_value(&r)?);
            }
            Err(e) => eprintln!("could not read {}: {e}", k.id),
        }
    }
    let result = check(&m, &reports);

    // declarations on the registry, looked up only for role holders
    use sha2::{Digest, Sha256};
    let file_hash: String = Sha256::digest(std::fs::read(manifest)?)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let reg_net = Net {
        network: registry_network.to_string(),
        rpc: None,
        horizon: None,
        ..net.clone()
    };
    let reg = connect(&reg_net)?;
    let mut declarations = serde_json::Map::new();
    // a lookup that failed is kept apart, so it never reads as "nobody declared"
    let mut unread = serde_json::Map::new();
    for k in &m.contracts {
        let Some(r) = reports.get(&k.id) else {
            unread.insert(k.id.clone(), "the contract itself could not be read".into());
            continue;
        };
        let roles: Vec<(String, lever_graph::Address)> = r["roles"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|x| x["pending"] != true)
            .filter_map(|x| {
                let a = x["address"].as_str()?;
                let addr = if a.starts_with('C') {
                    lever_graph::Address::Contract(a.into())
                } else {
                    lever_graph::Address::Account(a.into())
                };
                Some((x["path"].as_str()?.to_string(), addr))
            })
            .collect();
        let found = if roles.is_empty() {
            Ok(Vec::new())
        } else {
            lever_graph::declarations::read(
                &reg.rpc,
                registry,
                &lever_graph::Address::Contract(k.id.clone()),
                &roles,
                &file_hash,
            )
        };
        match found {
            Ok(d) => {
                declarations.insert(k.id.clone(), serde_json::to_value(d)?);
            }
            Err(e) => {
                eprintln!("could not read declarations for {}: {e}", k.id);
                unread.insert(k.id.clone(), e.to_string().into());
            }
        }
    }

    let manifest_json: Value = serde_json::from_str(&std::fs::read_to_string(manifest)?)?;
    let json = serde_json::json!({
        "manifest": manifest_json,
        "check": result,
        "manifest_sha256": file_hash,
        "registry": { "contract": registry, "network": registry_network },
        "declarations": declarations,
        "declarations_unread": unread,
    });
    Ok((result, json))
}

fn run(cli: Cli) -> Res<ExitCode> {
    match cli.command {
        Command::Scan {
            contract,
            net,
            json,
            no_simulate,
        } => {
            let c = connect(&net)?;
            let r = report(&c, &net, &contract, !no_simulate)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&r)?);
            } else {
                print_report(&serde_json::to_value(&r)?);
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Compare(args) => compare::run(&args),
        Command::Activity { account, net, json } => {
            let c = connect(&net)?;
            let a = lever_graph::activity::read(&c.horizon, &account)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&a)?);
            } else {
                print_activity(&a);
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Holdings {
            contract,
            net,
            oracle,
            json,
        } => {
            let c = connect(&net)?;
            let o = lever_graph::value::oracle(&c.rpc, &oracle)?;
            let r = report(&c, &net, &contract, false)?;
            let h = lever_graph::value::holdings(&c.rpc, &o, &r)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "oracle": o, "holdings": h })
                    )?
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
        Command::Census {
            directory,
            out,
            workers,
            rpc,
            horizon,
        } => {
            use lever_graph::census::{self, Listed};
            let mut list = Vec::new();
            for e in std::fs::read_dir(directory.join("accounts"))? {
                let p = e?.path();
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                if !name.starts_with('C') || !name.ends_with(".json") {
                    continue;
                }
                let v: Value = serde_json::from_str(&std::fs::read_to_string(&p)?)?;
                let Some(addr) = v["address"].as_str() else {
                    continue;
                };
                if lever_rpc::keys::contract_id(addr).is_err() {
                    continue;
                }
                list.push(Listed {
                    contract: addr.to_string(),
                    name: v["name"].as_str().unwrap_or_default().to_string(),
                    domain: v["domain"].as_str().unwrap_or_default().to_string(),
                });
            }
            list.sort_by(|a, b| a.contract.cmp(&b.contract));
            let rpc = Rpc::new(rpc, HttpTransport::new());
            let horizon = Horizon::new(horizon, HttpTransport::new());
            let code = RpcCode(&rpc);
            let started = std::time::Instant::now();
            let entries = census::run(&rpc, &horizon, &code, &list, workers)?;
            let replaceable = entries
                .iter()
                .filter(|e| e.replaceable == Some(true))
                .count();
            let one_key = entries.iter().filter(|e| e.one_key).count();
            let projects = |f: &dyn Fn(&census::CensusEntry) -> bool| {
                entries
                    .iter()
                    .filter(|e| f(e))
                    .map(|e| e.domain.as_str())
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
            };
            println!(
                "{} contracts from {} projects in {:.0} s: {replaceable} can replace their code ({} projects), {one_key} by one key at once ({} projects), {} not read",
                entries.len(),
                projects(&|_| true),
                started.elapsed().as_secs_f64(),
                projects(&|e| e.replaceable == Some(true)),
                projects(&|e| e.one_key),
                entries.iter().filter(|e| e.error.is_some() && e.replaceable.is_none()).count()
            );
            let doc = serde_json::json!({
                "generated": now_rfc3339(),
                "source": "https://github.com/stellar-expert/public-directory (contract entries)",
                "limits": [
                    "Only functions that replace the contract's own code are simulated; other powers are in the full reports of mapped contracts.",
                    "One key at once means one signature is enough (the account's only key, or any one of several) for a call that, simulated on mainnet, replaced the code there and then (the network's own executable_update event); an upgrade that only starts a wait is not counted.",
                    "A wait is what the normal upgrade call shows in simulation. Some contracts have an emergency mode that skips it, which this pass does not test.",
                    "A contract whose code is set by another contract (Protocol 28) is listed without following that owner."
                ],
                "contracts": entries,
            });
            std::fs::write(&out, serde_json::to_string_pretty(&doc)?)?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Upgrades {
            from_ledger,
            net,
            out,
        } => {
            use lever_graph::upgrades::{self, Verdict};
            let c = connect(&net)?;
            let (oldest, _) = c.rpc.ledger_range()?;
            let start = from_ledger.unwrap_or(oldest + 120).max(oldest + 1);
            let (events, latest) = upgrades::events(&c.rpc, start)?;
            let code = code(&c, &net);
            let resolver = Resolver {
                rpc: &c.rpc,
                horizon: &c.horizon,
                code: &code,
                max_depth: 3,
                simulate_calls: true,
                only_code_functions: true,
            };
            type Named = Result<(Vec<String>, Vec<String>), String>;
            let mut named_cache: HashMap<String, Named> = HashMap::new();
            let mut list = Vec::new();
            for e in &events {
                let named = named_cache
                    .entry(e.contract.clone())
                    .or_insert_with(|| match resolver.report(&c.network, &e.contract) {
                        Ok(r) => {
                            let mut n: Vec<String> = Vec::new();
                            for f in &r.admin_functions {
                                if f.category != lever_graph::Category::ReplaceCode
                                    || lever_graph::callers::is_cancel(&f.name)
                                {
                                    continue;
                                }
                                if let Some(s) = f.simulation.as_ref().filter(|s| s.succeeded) {
                                    for a in &s.needs_auth_from {
                                        let a = a.split(' ').next().unwrap_or(a).to_string();
                                        if !n.contains(&a) {
                                            n.push(a);
                                        }
                                    }
                                }
                            }
                            if n.is_empty() {
                                Err("no simulated upgrade function named a signer".into())
                            } else {
                                // who stands behind a named contract: the roles Lever followed inside it
                                fn inner(
                                    roles: &[lever_graph::report::Role],
                                    out: &mut Vec<String>,
                                ) {
                                    for r in roles {
                                        if let lever_graph::report::HeldBy::Contract {
                                            inner: i,
                                            ..
                                        } = &r.held_by
                                        {
                                            for x in i {
                                                out.push(x.address.clone());
                                            }
                                            inner(i, out);
                                        }
                                    }
                                }
                                let mut behind = Vec::new();
                                let held: Vec<&lever_graph::report::Role> =
                                    r.roles.iter().filter(|x| n.contains(&x.address)).collect();
                                for x in held {
                                    inner(std::slice::from_ref(x), &mut behind);
                                }
                                Ok((n, behind))
                            }
                        }
                        Err(err) => Err(format!("not mapped: {err}")),
                    })
                    .clone();
                list.push(upgrades::upgrade(&c.horizon, e, named));
            }
            let count = |v: Verdict| list.iter().filter(|u| u.verdict == v).count();
            println!(
                "{} upgrades from ledger {start} to {latest}, in {} contracts",
                list.len(),
                list.iter()
                    .map(|u| u.contract.as_str())
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
            );
            println!(
                "  authorized by an address Lever names: {}\n  the contract authorized itself, as Lever names it: {}\n  made through the contract Lever names (a vote or a role holder inside it): {}\n  Lever named someone else: {}\n  Lever could not name a signer: {}",
                count(Verdict::NamedAuthorized),
                count(Verdict::SelfAuthorized),
                count(Verdict::ThroughNamed),
                count(Verdict::NotNamed),
                count(Verdict::NotChecked)
            );
            let doc = serde_json::json!({
                "generated": now_rfc3339(),
                "network": c.network,
                "from_ledger": start,
                "to_ledger": latest,
                "limits": [
                    "Lever names the signer from today's state; an admin changed since the upgrade shows as a mismatch.",
                    "Authorizers are the transaction's own auth entries and source account; signatures behind a multisig contract are not expanded.",
                    "Only upgrades the RPC still keeps are read (about 7 days)."
                ],
                "upgrades": list,
            });
            if let Some(p) = out {
                std::fs::write(p, serde_json::to_string_pretty(&doc)?)?;
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Check {
            manifest,
            net,
            json,
            registry,
            registry_network,
        } => {
            let (result, out) = check_manifest(&manifest, &net, &registry, &registry_network)?;
            let declarations = out["declarations"].as_object().cloned().unwrap_or_default();
            if json {
                println!("{}", serde_json::to_string_pretty(&out)?);
            } else {
                println!("{} (manifest by: {})", result.protocol, result.author);
                for x in &result.results {
                    let mark = match x.verdict {
                        Verdict::Matches => "matches     ",
                        Verdict::Differs => "DIFFERS     ",
                        Verdict::CannotCheck => "cannot check",
                    };
                    println!(
                        "  {mark}  {}: {}\n                observed: {}",
                        x.contract, x.claim, x.observed
                    );
                }
                if !result.unclaimed.is_empty() {
                    println!("Seen on chain but not in the manifest:");
                    for u in &result.unclaimed {
                        println!("  {u}");
                    }
                }
                println!("Declarations on the Lever registry ({registry_network} {registry}) by role holders:");
                let mut any = false;
                for (id, ds) in &declarations {
                    for d in ds.as_array().cloned().unwrap_or_default() {
                        any = true;
                        println!(
                            "  {id}: declared by {} ({}) at ledger {}; {}",
                            d["signer"].as_str().unwrap_or("?"),
                            d["role"].as_str().unwrap_or("?"),
                            d["declared_ledger"],
                            if d["matches_file"] == true {
                                "hash matches this file".to_string()
                            } else {
                                format!(
                                    "hash {} does NOT match this file",
                                    d["manifest_hash"].as_str().unwrap_or("?")
                                )
                            }
                        );
                    }
                }
                let unread = out["declarations_unread"]
                    .as_object()
                    .cloned()
                    .unwrap_or_default();
                for (id, e) in &unread {
                    println!("  {id}: could not check ({})", e.as_str().unwrap_or("?"));
                }
                let contracts = out["manifest"]["contracts"].as_array().map_or(0, Vec::len);
                if !any && unread.is_empty() {
                    println!("  none: no address holding a role has declared a manifest for these contracts");
                } else if !any && unread.len() >= contracts {
                    println!("  no contract's declarations could be checked");
                } else if !any {
                    println!("  none found among the contracts that could be checked");
                }
            }
            Ok(ExitCode::from(check_exit_code(&result.results)))
        }
        Command::Watch {
            contracts,
            state,
            out,
            net,
        } => {
            let c = connect(&net)?;
            let ids = contract_ids(&contracts)?;
            let previous: Snapshot = match std::fs::read_to_string(&state) {
                Ok(t) => serde_json::from_str(&t)?,
                Err(_) => Snapshot::default(),
            };
            // read both histories before anything is written, so a damaged file stops the run
            let history_path = out.join("alerts.json");
            let runs_path = out.join("runs.json");
            let mut history: Vec<Alert> =
                serde_json::from_value(Value::Array(load_list(&history_path)?))?;
            let mut runs = load_list(&runs_path)?;
            let run = watch::run(&c.rpc, &ids, &previous)?;
            let (alerts, next) = (&run.alerts, &run.snapshot);
            std::fs::create_dir_all(&out)?;
            // keep a bounded history so the feed never grows without limit
            let seen = now_rfc3339();
            history.extend(alerts.iter().cloned().map(|mut a| {
                a.seen = Some(seen.clone());
                a
            }));
            history.sort_by_key(|a| std::cmp::Reverse(a.ledger));
            history.truncate(500);
            write_atomically(&history_path, &serde_json::to_string_pretty(&history)?)?;
            let feed = watch::atom("Lever alerts", "urn:lever:alerts", &now_rfc3339(), &history);
            write_atomically(&out.join("alerts.atom"), &feed)?;
            write_atomically(&state, &serde_json::to_string_pretty(next)?)?;
            runs.insert(0, run_entry(&now_rfc3339(), &ids, &previous, &run));
            runs.truncate(200);
            write_atomically(&runs_path, &serde_json::to_string_pretty(&runs)?)?;
            println!(
                "{} contracts read at ledger {}; {} new alerts",
                next.contracts.len(),
                next.last_ledger,
                alerts.len()
            );
            for a in alerts {
                println!("  {} {:?}: {}", a.contract, a.kind, a.detail);
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::FetchWasm { sources, out, rpc } => {
            use sha2::{Digest, Sha256};
            let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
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
                if std::fs::read(&path).is_ok_and(|b| hex(&Sha256::digest(&b)) == *hash) {
                    kept += 1;
                    continue;
                }
                let code = live.wasm(hash)?;
                let got = hex(&Sha256::digest(&code));
                if got != *hash {
                    return Err(
                        format!("{label}: SHA-256 {got} does not match {hash}; not saved").into(),
                    );
                }
                std::fs::write(&path, &code)?;
                fetched += 1;
            }
            println!("{fetched} fetched, {kept} already present, all checked by SHA-256");
            Ok(ExitCode::SUCCESS)
        }
        Command::Publish {
            protocols,
            out,
            manifests,
            watch_out,
            net,
        } => {
            let c = connect(&net)?;
            let doc: Value = serde_json::from_str(&std::fs::read_to_string(&protocols)?)?;
            let stamp = now_rfc3339().replace([':', '-'], "");
            let version_dir = out.join("data").join(&stamp);
            std::fs::create_dir_all(version_dir.join("reports"))?;
            let mut index = Vec::new();
            let mut second_tries = 4;
            let mut holders: std::collections::BTreeMap<String, Vec<Value>> = Default::default();
            // read once; a failure leaves values.json saying why instead of a missing file
            let oracle = lever_graph::value::oracle(&c.rpc, lever_graph::value::DEFAULT_ORACLE);
            let mut holdings = Vec::new();
            for p in doc["protocols"].as_array().ok_or("no protocols list")? {
                for k in p["contracts"].as_array().cloned().unwrap_or_default() {
                    let id = k["id"].as_str().ok_or("contract without id")?;
                    let mut read = report(&c, &net, id, true);
                    // a busy RPC can outlast the short retries; give a few contracts a second try
                    if read.is_err() && !net.offline && second_tries > 0 {
                        second_tries -= 1;
                        std::thread::sleep(std::time::Duration::from_secs(30));
                        read = report(&c, &net, id, true);
                    }
                    match read {
                        Ok(r) => {
                            if let Ok(o) = &oracle {
                                match lever_graph::value::holdings(&c.rpc, o, &r) {
                                    Ok(h) => holdings.push(serde_json::to_value(h)?),
                                    Err(e) => holdings.push(serde_json::json!({ "contract": id, "error": e.to_string() })),
                                }
                            }
                            for (path, address, pending) in account_roles(&r.roles, "") {
                                holders.entry(address).or_default().push(serde_json::json!({ "contract": id, "path": path, "pending": pending }));
                            }
                            std::fs::write(
                                version_dir.join("reports").join(format!("{id}.json")),
                                serde_json::to_string_pretty(&r)?,
                            )?;
                            index.push(serde_json::json!({ "protocol": p["name"], "name": k["name"], "id": id, "ok": true }));
                        }
                        Err(e) => {
                            // the site shows the gap instead of silently dropping the contract
                            index.push(serde_json::json!({ "protocol": p["name"], "name": k["name"], "id": id, "ok": false, "error": e.to_string() }));
                        }
                    }
                }
            }
            std::fs::create_dir_all(version_dir.join("checks"))?;
            let mut checks = Vec::new();
            for m in &manifests {
                let stem = m
                    .file_stem()
                    .and_then(|x| x.to_str())
                    .unwrap_or("manifest")
                    .to_string();
                let mnet: String = serde_json::from_str::<Value>(&std::fs::read_to_string(m)?)?
                    ["network"]
                    .as_str()
                    .unwrap_or("mainnet")
                    .to_string();
                let check_net = Net {
                    network: mnet,
                    rpc: None,
                    horizon: None,
                    ..net.clone()
                };
                match check_manifest(
                    m,
                    &check_net,
                    lever_graph::declarations::TESTNET_REGISTRY,
                    "testnet",
                ) {
                    Ok((_, json)) => {
                        std::fs::write(
                            version_dir.join("checks").join(format!("{stem}.json")),
                            serde_json::to_string_pretty(&json)?,
                        )?;
                        checks.push(serde_json::json!({ "name": stem, "ok": true }));
                    }
                    Err(e) => checks.push(
                        serde_json::json!({ "name": stem, "ok": false, "error": e.to_string() }),
                    ),
                }
            }
            let mapped: std::collections::BTreeSet<String> = index
                .iter()
                .filter_map(|c| c["id"].as_str().map(str::to_string))
                .collect();
            let mut keys = Vec::new();
            for (account, roles) in holders {
                let entry = match lever_graph::activity::read(&c.horizon, &account) {
                    Ok(mut a) => {
                        a.focus(&mapped);
                        serde_json::json!({ "account": account, "roles": roles, "activity": a })
                    }
                    Err(e) => {
                        serde_json::json!({ "account": account, "roles": roles, "error": e.to_string() })
                    }
                };
                keys.push(entry);
            }
            std::fs::write(
                version_dir.join("keys.json"),
                serde_json::to_string_pretty(&serde_json::json!({ "accounts": keys }))?,
            )?;
            let values = match &oracle {
                Ok(o) => serde_json::json!({ "oracle": o, "contracts": holdings }),
                Err(e) => {
                    serde_json::json!({ "oracle": null, "error": e.to_string(), "contracts": [] })
                }
            };
            std::fs::write(
                version_dir.join("values.json"),
                serde_json::to_string_pretty(&values)?,
            )?;
            let mut watch_files = Vec::new();
            for f in ["alerts.json", "runs.json"] {
                if let Ok(text) = std::fs::read_to_string(watch_out.join(f)) {
                    serde_json::from_str::<Value>(&text)?; // refuse to publish a broken file
                    std::fs::write(version_dir.join(f), text)?;
                    watch_files.push(f);
                }
            }
            // the wide directory pass, when a census job made one
            if let Ok(text) = std::fs::read_to_string(watch_out.join("census.json")) {
                let v: Value = serde_json::from_str(&text)?;
                if !v["contracts"].is_array() {
                    return Err("census.json has no contracts list; refusing to publish it".into());
                }
                std::fs::write(version_dir.join("census.json"), text)?;
                watch_files.push("census.json");
            }
            // the check of Lever's answers against real upgrades, when the track job made one
            if let Ok(text) = std::fs::read_to_string(watch_out.join("upgrade-check.json")) {
                let v: Value = serde_json::from_str(&text)?;
                if !v["upgrades"].is_array() {
                    return Err(
                        "upgrade-check.json has no upgrades list; refusing to publish it".into(),
                    );
                }
                std::fs::write(version_dir.join("upgrade-check.json"), text)?;
                watch_files.push("upgrade-check.json");
            }
            // the feed goes in the version, covered by SHA256SUMS, and at a fixed path for feed readers
            let mut feed = None;
            if let Ok(text) = std::fs::read_to_string(watch_out.join("alerts.atom")) {
                if !text.starts_with("<?xml") || !text.contains("<feed") {
                    return Err("alerts.atom is not an Atom feed; refusing to publish it".into());
                }
                std::fs::write(version_dir.join("alerts.atom"), &text)?;
                watch_files.push("alerts.atom");
                feed = Some(text);
            }
            std::fs::write(
                version_dir.join("index.json"),
                serde_json::to_string_pretty(
                    &serde_json::json!({ "generated": now_rfc3339(), "network": net.network, "contracts": index, "checks": checks, "watch_files": watch_files }),
                )?,
            )?;
            let sums = sha256_sums(&version_dir)?;
            std::fs::write(version_dir.join("SHA256SUMS"), &sums)?;
            if let Some(text) = &feed {
                write_atomically(&out.join("alerts.atom"), text)?;
            }
            // written last, so a reader never sees a version that is still being written
            write_atomically(
                &out.join("data").join("latest.json"),
                &serde_json::to_string_pretty(
                    &serde_json::json!({ "version": stamp, "path": format!("data/{stamp}/index.json") }),
                )?,
            )?;
            let failed = index.iter().filter(|c| c["ok"] == false).count();
            println!(
                "wrote {} reports to {} ({failed} could not be read; listed in index.json with the reason)",
                index.len() - failed,
                version_dir.display()
            );
            Ok(ExitCode::SUCCESS)
        }
    }
}

/// One line of the watcher's run log. `compared` counts contracts diffed against an
/// earlier snapshot: on a first run it is 0, and only upgrade events were checked.
/// `changes` counts code, role and switch changes; contracts that could not be
/// read are counted apart, as `unreadable`.
fn run_entry(time: &str, ids: &[String], previous: &Snapshot, run: &watch::Run) -> Value {
    let unreadable: Vec<&str> = run
        .alerts
        .iter()
        .filter(|a| a.kind == watch::AlertKind::Unreadable)
        .map(|a| a.contract.as_str())
        .collect();
    let read = ids.iter().filter(|c| !unreadable.contains(&c.as_str()));
    let compared = read
        .clone()
        .filter(|c| previous.contracts.contains_key(*c))
        .count();
    serde_json::json!({
        "time": time,
        "ledger": run.snapshot.last_ledger,
        "contracts": ids.len(),
        "read": read.count(),
        "compared": compared,
        "first_run": previous.last_ledger == 0,
        "changes": run.alerts.len() - unreadable.len(),
        "unreadable": unreadable.len(),
        "new_alerts": run.alerts.len(),
        "events_from": run.events_from,
        "events_missed_from": run.events_missed_from,
    })
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn run_log_says_when_nothing_was_compared() {
        let ids: Vec<String> = ["CA", "CB"].map(String::from).to_vec();
        let mut snap = Snapshot {
            last_ledger: 100,
            ..Default::default()
        };
        for id in &ids {
            snap.contracts.insert(id.clone(), Default::default());
        }
        let run = |alerts: Vec<Alert>, missed: Option<u32>| watch::Run {
            alerts,
            snapshot: snap.clone(),
            events_from: 90,
            events_missed_from: missed,
        };
        let first = run_entry("t", &ids, &Snapshot::default(), &run(vec![], None));
        assert_eq!(first["first_run"], true);
        assert_eq!(first["compared"], 0);
        assert_eq!(first["read"], 2);
        assert_eq!(first["changes"], 0);

        let unreadable = Alert {
            contract: "CB".into(),
            kind: watch::AlertKind::Unreadable,
            detail: String::new(),
            ledger: 101,
            tx: None,
            seen: None,
        };
        let second = run_entry("t", &ids, &snap, &run(vec![unreadable], Some(50)));
        assert_eq!(second["first_run"], false);
        assert_eq!(second["compared"], 1);
        assert_eq!(second["read"], 1);
        assert_eq!(
            second["changes"], 0,
            "an unreadable contract is not a change"
        );
        assert_eq!(second["unreadable"], 1);
        assert_eq!(second["events_missed_from"], 50);
    }

    #[test]
    fn check_exits_3_when_nothing_could_be_checked() {
        use lever_graph::manifest::ClaimResult;
        let r = |verdict| ClaimResult {
            contract: "c".into(),
            claim: "x".into(),
            observed: "y".into(),
            verdict,
        };
        assert_eq!(
            check_exit_code(&[r(Verdict::CannotCheck), r(Verdict::CannotCheck)]),
            3
        );
        assert_eq!(
            check_exit_code(&[r(Verdict::CannotCheck), r(Verdict::Matches)]),
            0
        );
        assert_eq!(
            check_exit_code(&[r(Verdict::Differs), r(Verdict::CannotCheck)]),
            1
        );
        assert_eq!(check_exit_code(&[]), 0);
    }

    #[test]
    fn a_damaged_run_log_is_an_error_not_a_fresh_start() {
        let dir = std::env::temp_dir().join(format!("lever-load-list-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let missing = load_list(&dir.join("none.json")).unwrap();
        assert!(missing.is_empty());
        std::fs::write(dir.join("runs.json"), "[{\"time\": \"2026-12-22T").unwrap();
        assert!(load_list(&dir.join("runs.json")).is_err());
        std::fs::write(dir.join("ok.json"), "[{\"a\": 1}]").unwrap();
        assert_eq!(load_list(&dir.join("ok.json")).unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn rfc3339_shape() {
        let t = now_rfc3339();
        assert_eq!(t.len(), 20, "{t}");
        assert!(t.starts_with("20") && t.ends_with('Z'));
    }
}
