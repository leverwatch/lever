//! `lever watch`: one run of the watcher.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use lever_graph::watch::{self, Alert, Snapshot};
use serde_json::Value;

use crate::clock::now_rfc3339;
use crate::files::{load_list, write_atomically};
use crate::net::{connect, Net};
use crate::Res;

#[derive(Args)]
pub struct WatchArgs {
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
}

pub fn run(
    WatchArgs {
        contracts,
        state,
        out,
        net,
    }: WatchArgs,
) -> Res<ExitCode> {
    let c = connect(&net)?;
    let ids = contract_ids(&contracts)?;
    let previous: Snapshot = match std::fs::read_to_string(&state) {
        Ok(t) => serde_json::from_str(&t)?,
        Err(_) => Snapshot::default(),
    };
    // read both histories before anything is written, so a damaged file stops the run
    let history_path = out.join("alerts.json");
    let runs_path = out.join("runs.json");
    let mut history: Vec<Alert> = serde_json::from_value(Value::Array(load_list(&history_path)?))?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
