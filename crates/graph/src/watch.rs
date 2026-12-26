//! Watching contracts for changes to who controls them.
//!
//! Two independent signals:
//! - `executable_update` system events, which the host emits whenever a
//!   contract replaces its code (verified on testnet: tx 8ce88111... on
//!   20 Dec 2026). RPC keeps events for about 7 days.
//! - a snapshot diff of each contract's code, role addresses and switches,
//!   which also catches changes made while nothing was watching.
//!
//! A run that cannot read a contract keeps that contract's last snapshot and
//! says so, so one failed read never erases what was known.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use lever_rpc::{Rpc, Transport};
use stellar_xdr::{Limits, ReadXdr, ScVal};

use crate::report::{is_role, last_segment, SWITCH_WORDS};
use crate::{fetch_instance, Address, Error, Executable, Instance, LeafValue};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractState {
    pub executable: String,
    pub roles: BTreeMap<String, String>,
    pub switches: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Snapshot {
    /// Last ledger whose events have been read.
    pub last_ledger: u32,
    pub contracts: BTreeMap<String, ContractState>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    CodeReplaced,
    RoleChanged,
    SwitchChanged,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alert {
    pub contract: String,
    pub kind: AlertKind,
    pub detail: String,
    /// Ledger the change was seen at (event ledger, or the ledger of the read).
    pub ledger: u32,
    /// Transaction hash for event-based alerts.
    pub tx: Option<String>,
    /// When the watcher first recorded it; older histories have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<String>,
}

pub fn executable_label(e: &Executable) -> String {
    match e {
        Executable::Wasm { hash } => format!("wasm {hash}"),
        Executable::StellarAsset => "stellar asset contract".into(),
        Executable::ExternalRef { owner, tag } => format!("external ref {owner}/{tag}"),
    }
}

pub fn state_of(i: &Instance) -> ContractState {
    let mut s = ContractState {
        executable: executable_label(&i.executable),
        ..Default::default()
    };
    for l in &i.leaves {
        match &l.value {
            LeafValue::Address(a) if is_role(&l.path) => {
                s.roles.insert(l.path.clone(), a.to_string());
            }
            LeafValue::Bool(b)
                if SWITCH_WORDS
                    .iter()
                    .any(|w| last_segment(&l.path).contains(w)) =>
            {
                s.switches.insert(l.path.clone(), b.to_string());
            }
            LeafValue::Int(n)
                if SWITCH_WORDS
                    .iter()
                    .any(|w| last_segment(&l.path).contains(w)) =>
            {
                s.switches.insert(l.path.clone(), n.clone());
            }
            _ => {}
        }
    }
    s
}

fn diff_maps(
    contract: &str,
    ledger: u32,
    kind: AlertKind,
    what: &str,
    old: &BTreeMap<String, String>,
    new: &BTreeMap<String, String>,
) -> Vec<Alert> {
    let mut out = Vec::new();
    let keys: std::collections::BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    for k in keys {
        let (a, b) = (old.get(k), new.get(k));
        if a != b {
            let detail = match (a, b) {
                (Some(a), Some(b)) => format!("{what} {k} changed from {a} to {b}"),
                (None, Some(b)) => format!("{what} {k} added: {b}"),
                (Some(a), None) => format!("{what} {k} removed (was {a})"),
                (None, None) => continue,
            };
            out.push(Alert {
                contract: contract.into(),
                kind: kind.clone(),
                detail,
                ledger,
                tx: None,
                seen: None,
            });
        }
    }
    out
}

pub fn diff(contract: &str, ledger: u32, old: &ContractState, new: &ContractState) -> Vec<Alert> {
    let mut out = Vec::new();
    if old.executable != new.executable {
        out.push(Alert {
            contract: contract.into(),
            kind: AlertKind::CodeReplaced,
            detail: format!("code changed from {} to {}", old.executable, new.executable),
            ledger,
            tx: None,
            seen: None,
        });
    }
    out.extend(diff_maps(
        contract,
        ledger,
        AlertKind::RoleChanged,
        "role",
        &old.roles,
        &new.roles,
    ));
    out.extend(diff_maps(
        contract,
        ledger,
        AlertKind::SwitchChanged,
        "switch",
        &old.switches,
        &new.switches,
    ));
    out
}

pub(crate) fn decode_executable(b64: &str) -> String {
    // topics hold ContractExecutable as an ScVal: vec [Wasm, bytes] or [StellarAsset]
    match ScVal::from_xdr_base64(b64, Limits::none()) {
        Ok(ScVal::Vec(Some(v))) => {
            let parts: Vec<String> = v
                .iter()
                .map(|x| match x {
                    ScVal::Symbol(s) => s.to_utf8_string_lossy().to_ascii_lowercase(),
                    ScVal::Bytes(b) => b.iter().map(|y| format!("{y:02x}")).collect(),
                    other => format!("{other:?}"),
                })
                .collect();
            parts.join(" ")
        }
        Ok(other) => format!("{other:?}"),
        Err(_) => "undecodable".into(),
    }
}

/// The ledger a getEvents cursor points at: the TOID before the dash, shifted by 32.
pub fn cursor_ledger(cursor: &str) -> Option<u32> {
    let toid: u64 = cursor.split('-').next()?.parse().ok()?;
    u32::try_from(toid >> 32).ok()
}

/// Code replacements reported as system events since `start_ledger`.
pub fn code_events<T: Transport>(
    rpc: &Rpc<T>,
    contracts: &[String],
    start_ledger: u32,
) -> Result<(Vec<Alert>, u32), Error> {
    let mut alerts = Vec::new();
    let mut latest = start_ledger;
    for chunk in contracts.chunks(25) {
        let mut cursor: Option<String> = None;
        loop {
            let page = rpc.system_events(chunk, Some(start_ledger), cursor.as_deref(), 100)?;
            latest = latest.max(page.latest_ledger);
            for e in &page.events {
                let is_update = e.topics.first().is_some_and(|t| {
                    matches!(ScVal::from_xdr_base64(t, Limits::none()), Ok(ScVal::Symbol(s)) if s.to_utf8_string_lossy() == "executable_update")
                });
                if !is_update || e.topics.len() < 3 {
                    continue;
                }
                alerts.push(Alert {
                    contract: e.contract.clone(),
                    kind: AlertKind::CodeReplaced,
                    detail: format!(
                        "executable_update event: {} replaced by {}",
                        decode_executable(&e.topics[1]),
                        decode_executable(&e.topics[2])
                    ),
                    ledger: e.ledger,
                    tx: Some(e.tx_hash.clone()),
                    seen: None,
                });
            }
            // getEvents scans a limited window per call (10,000 ledgers on public
            // RPCs), so a short page is not the end: page on until the cursor
            // reaches the latest ledger
            let reached = page
                .cursor
                .as_deref()
                .and_then(cursor_ledger)
                .is_none_or(|l| l >= page.latest_ledger);
            if page.events.len() < 100 && reached {
                break;
            }
            if page.cursor.is_none() || page.cursor == cursor {
                break;
            }
            cursor = page.cursor;
        }
    }
    Ok((alerts, latest))
}

/// The retention edge moves every ledger and RPC nodes disagree by a ledger or two, so a
/// start exactly at the oldest ledger is often refused. Stay this far inside it.
pub const RETENTION_MARGIN: u32 = 120;

/// First ledger to read events from, and the first one skipped, if the ledgers wanted have
/// already left (or nearly left) the RPC's retention window.
pub fn event_window(wanted: u32, oldest: u32) -> (u32, Option<u32>) {
    if wanted >= oldest.saturating_add(RETENTION_MARGIN) {
        (wanted, None)
    } else {
        (oldest.saturating_add(RETENTION_MARGIN), Some(wanted))
    }
}

/// One upgrade can show up twice: as an `executable_update` event and as a changed
/// executable in the snapshot. Keep the event alert, which carries the transaction.
pub fn drop_seen_upgrades(diffs: Vec<Alert>, events: &[Alert]) -> Vec<Alert> {
    diffs
        .into_iter()
        .filter(|d| {
            d.kind != AlertKind::CodeReplaced
                || !events
                    .iter()
                    .any(|e| e.kind == AlertKind::CodeReplaced && e.contract == d.contract)
        })
        .collect()
}

pub struct Run {
    pub alerts: Vec<Alert>,
    pub snapshot: Snapshot,
    /// First ledger whose upgrade events were read.
    pub events_from: u32,
    /// Set when the ledgers wanted had already left the RPC's retention window:
    /// events from this ledger up to `events_from` were never read.
    pub events_missed_from: Option<u32>,
}

/// One watch run: events since the snapshot, then a fresh read of every contract.
pub fn run<T: Transport>(
    rpc: &Rpc<T>,
    contracts: &[String],
    previous: &Snapshot,
) -> Result<Run, Error> {
    let (oldest, latest) = rpc.ledger_range()?;
    // first run: start a day back so the window is never empty (17280 ledgers at 5 s)
    let wanted = if previous.last_ledger == 0 {
        latest.saturating_sub(17_280)
    } else {
        previous.last_ledger + 1
    };
    let (start, events_missed_from) = event_window(wanted, oldest);
    let (mut alerts, seen) = code_events(rpc, contracts, start)?;
    let events = alerts.clone();
    let mut next = Snapshot {
        last_ledger: seen.max(latest),
        contracts: previous.contracts.clone(),
    };
    for c in contracts {
        match fetch_instance(rpc, c) {
            Ok(i) => {
                let now = state_of(&i);
                if let Some(old) = previous.contracts.get(c) {
                    alerts.extend(drop_seen_upgrades(diff(c, latest, old, &now), &events));
                }
                next.contracts.insert(c.clone(), now);
            }
            Err(e) => alerts.push(Alert {
                contract: c.clone(),
                kind: AlertKind::Unreadable,
                detail: format!("could not read the contract; kept its last snapshot ({e})"),
                ledger: latest,
                tx: None,
                seen: None,
            }),
        }
    }
    Ok(Run {
        alerts,
        snapshot: next,
        events_from: start,
        events_missed_from,
    })
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// An Atom feed of alerts, newest first. `updated` is an RFC 3339 time supplied by the caller.
pub fn atom(title: &str, feed_id: &str, updated: &str, alerts: &[Alert]) -> String {
    use sha2::{Digest, Sha256};
    let mut sorted: Vec<&Alert> = alerts.iter().collect();
    sorted.sort_by_key(|a| std::cmp::Reverse(a.ledger));
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<feed xmlns=\"http://www.w3.org/2005/Atom\">\n<title>{}</title>\n<id>{}</id>\n<updated>{}</updated>\n<author><name>Lever</name></author>\n",
        xml_escape(title),
        xml_escape(feed_id),
        xml_escape(updated)
    );
    for a in sorted {
        // the detail's hash, so two alerts on one contract at one ledger keep separate ids
        let digest: String = Sha256::digest(format!("{:?}|{}", a.kind, a.detail).as_bytes())
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect();
        let id = format!("{feed_id}:{}:{}:{digest}", a.contract, a.ledger);
        out.push_str(&format!(
            "<entry>\n<title>{}</title>\n<id>{}</id>\n<updated>{}</updated>\n<summary>{}</summary>\n</entry>\n",
            xml_escape(&format!("{}: {}", Address::Contract(a.contract.clone()), a.detail)),
            xml_escape(&id),
            xml_escape(a.seen.as_deref().unwrap_or(updated)),
            xml_escape(&match &a.tx {
                Some(t) => format!("ledger {}, transaction {t}", a.ledger),
                None => format!("seen at ledger {}", a.ledger),
            })
        ));
    }
    out.push_str("</feed>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_upgrade_is_one_alert() {
        let alert = |contract: &str, kind: AlertKind, tx: Option<&str>| Alert {
            contract: contract.into(),
            kind,
            detail: String::new(),
            ledger: 1,
            tx: tx.map(String::from),
            seen: None,
        };
        let events = vec![alert("CA", AlertKind::CodeReplaced, Some("t"))];
        let diffs = vec![
            alert("CA", AlertKind::CodeReplaced, None),
            alert("CA", AlertKind::RoleChanged, None),
            alert("CB", AlertKind::CodeReplaced, None),
        ];
        let kept = drop_seen_upgrades(diffs, &events);
        assert_eq!(kept.len(), 2);
        assert!(kept
            .iter()
            .all(|a| !(a.contract == "CA" && a.kind == AlertKind::CodeReplaced)));
    }

    #[test]
    fn event_scans_start_inside_the_retention_edge() {
        // well inside retention: read from where the last run stopped
        assert_eq!(event_window(66_100_000, 66_000_000), (66_100_000, None));
        // gone or at the very edge: start a margin inside it and record what was skipped
        assert_eq!(
            event_window(66_000_000, 66_016_548),
            (66_016_668, Some(66_000_000))
        );
        assert_eq!(
            event_window(66_016_548, 66_016_548),
            (66_016_668, Some(66_016_548))
        );
    }

    #[test]
    fn cursor_points_at_its_ledger() {
        // seen on mainnet: a scan from 66114695 stopped 9,999 ledgers later
        assert_eq!(
            cursor_ledger("0284003402482974719-4294967295"),
            Some(66_124_694)
        );
        assert_eq!(cursor_ledger("junk"), None);
    }

    fn state(exe: &str, roles: &[(&str, &str)], switches: &[(&str, &str)]) -> ContractState {
        ContractState {
            executable: exe.into(),
            roles: roles
                .iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect(),
            switches: switches
                .iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect(),
        }
    }

    #[test]
    fn no_change_no_alert() {
        let s = state(
            "wasm aa",
            &[("Config.admin", "GA")],
            &[("Config.paused", "false")],
        );
        assert!(diff("C", 5, &s, &s.clone()).is_empty());
    }

    #[test]
    fn code_role_and_switch_changes_each_alert() {
        let old = state(
            "wasm aa",
            &[("Config.admin", "GA")],
            &[("Config.paused", "false")],
        );
        let new = state(
            "wasm bb",
            &[("Config.admin", "GB"), ("Config.pend_admin", "GC")],
            &[("Config.paused", "true")],
        );
        let kinds: Vec<AlertKind> = diff("C", 5, &old, &new)
            .into_iter()
            .map(|a| a.kind)
            .collect();
        assert_eq!(
            kinds,
            [
                AlertKind::CodeReplaced,
                AlertKind::RoleChanged,
                AlertKind::RoleChanged,
                AlertKind::SwitchChanged
            ]
        );
    }

    #[test]
    fn atom_escapes_and_orders_newest_first() {
        let a = |l, d: &str| Alert {
            contract: "C1".into(),
            kind: AlertKind::SwitchChanged,
            detail: d.into(),
            ledger: l,
            tx: None,
            seen: None,
        };
        let feed = atom(
            "Lever <test>",
            "urn:lever",
            "2026-12-20T00:00:00Z",
            &[a(1, "old"), a(9, "new & shiny")],
        );
        assert!(feed.contains("Lever &lt;test&gt;"));
        assert!(feed.find("new &amp; shiny").unwrap() < feed.find("old").unwrap());
    }

    #[test]
    fn feed_entries_keep_their_own_id_and_first_seen_date() {
        let a = |d: &str, seen: Option<&str>| Alert {
            contract: "C1".into(),
            kind: AlertKind::RoleChanged,
            detail: d.into(),
            ledger: 5,
            tx: None,
            seen: seen.map(String::from),
        };
        // same contract, ledger and detail length: the ids must still differ
        let feed = atom(
            "t",
            "urn:lever",
            "2026-12-26T00:00:00Z",
            &[
                a("EmergencyAdmin", Some("2026-12-24T01:00:00Z")),
                a("SystemFeeAdmin", None),
            ],
        );
        let ids: Vec<&str> = feed
            .lines()
            .filter(|l| l.starts_with("<id>urn:lever:"))
            .collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
        assert!(feed.contains("<updated>2026-12-24T01:00:00Z</updated>"));
        assert!(feed.contains("<author><name>Lever</name></author>"));
    }
}
