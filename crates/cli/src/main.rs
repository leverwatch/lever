//! The `lever` command. Each subcommand has its own file.

mod activity;
mod census;
mod check;
mod clock;
mod compare;
mod fetch_wasm;
mod files;
mod holdings;
mod net;
mod publish;
mod scan;
mod upgrades;
mod watch;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "lever", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Map who can change, pause or drain one contract.
    Scan(scan::ScanArgs),
    /// Release check: what a new build could do that the contract's running code cannot. Exits 1
    /// if it adds a power that --allow does not accept.
    Compare(compare::CompareArgs),
    /// Check a powers manifest against the chain, and look for its declaration on the Lever
    /// registry by an address that holds a role. Exits 1 if any claim differs, 3 if no claim
    /// could be checked.
    Check(check::CheckArgs),
    /// Show what an account has been doing: when it last sent a transaction, how often,
    /// and which calls with privileged-looking names it made, read from Horizon history.
    Activity(activity::ActivityArgs),
    /// What a contract holds and what it is worth: every token it references, plus every token
    /// the price oracle covers, priced by that oracle (read by simulation).
    Holdings(holdings::HoldingsArgs),
    /// Check Lever against reality: every code replacement the RPC still keeps (about 7 days),
    /// whose authorization its transaction carried, and whether that is who Lever names.
    Upgrades(upgrades::UpgradesArgs),
    /// A wide pass over a contract directory: whether each contract can replace its code and
    /// whose signature that takes. Reads a clone of StellarExpert's public directory.
    Census(census::CensusArgs),
    /// Run the watcher once: read events and contracts, update the state file, write alerts.
    Watch(watch::WatchArgs),
    /// Download the mainnet Wasm listed in SOURCES.tsv by hash, refusing any whose SHA-256 differs.
    FetchWasm(fetch_wasm::FetchWasmArgs),
    /// Write a report for every contract in protocols.json under a new versioned folder.
    Publish(publish::PublishArgs),
}

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn run(cli: Cli) -> Res<ExitCode> {
    match cli.command {
        Command::Scan(a) => scan::run(a),
        Command::Compare(a) => compare::run(&a),
        Command::Check(a) => check::run(a),
        Command::Activity(a) => activity::run(a),
        Command::Holdings(a) => holdings::run(a),
        Command::Upgrades(a) => upgrades::run(a),
        Command::Census(a) => census::run(a),
        Command::Watch(a) => watch::run(a),
        Command::FetchWasm(a) => fetch_wasm::run(a),
        Command::Publish(a) => publish::run(a),
    }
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
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
