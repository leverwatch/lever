//! What an account that holds a role has been doing, read from Horizon history.
//!
//! A role tells you what a key can do; its history tells you how it is used:
//! whether it still signs, how often, and which privileged calls it has made.

use serde::Serialize;
use stellar_xdr::{Limits, ReadXdr, ScVal};

use lever_rpc::{Horizon, Transport};
use lever_wasm::privilege::classify;
use lever_wasm::spec::{Function, Input};
use lever_wasm::Category;

use crate::{Address, Error};

pub const RECENT_DAYS: i64 = 30;
pub const HISTORY_DAYS: i64 = 90;
const PAGE: u32 = 200;
const MAX_PAGES: usize = 10;

#[derive(Debug, Serialize)]
pub struct KeyActivity {
    pub account: String,
    /// Close time of the newest ledger Horizon had when this was read.
    pub as_of: String,
    /// Oldest ledger Horizon keeps history for; nothing before it can be seen here.
    pub history_from_ledger: u32,
    pub recent_days: i64,
    pub history_days: i64,
    /// Newest operation this account sent itself.
    pub last_sent: Option<Sent>,
    /// Operations this account sent in the last `recent_days`; one batch can make this large.
    pub sent_recent: usize,
    /// Days (UTC) in the last `recent_days` on which it sent at least one operation.
    pub active_days_recent: usize,
    /// Contract calls among them, and how many different contracts they reached.
    pub contract_calls_recent: usize,
    pub contracts_called_recent: usize,
    /// Calls in the last `history_days` whose function name looks privileged, newest first.
    pub privileged_calls: Vec<Call>,
    /// Oldest time the read reached. Older than `history_days` back unless history ran out.
    pub read_back_to: Option<String>,
    /// False when the page limit stopped the read before `history_days`.
    pub complete: bool,
    pub limits: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Sent {
    pub time: String,
    pub kind: String,
    pub tx: String,
}

#[derive(Debug, Serialize)]
pub struct Call {
    pub time: String,
    pub contract: String,
    pub function: String,
    pub category: Category,
    pub tx: String,
    /// For a code call: the first 32-byte argument, the Wasm hash it names.
    pub code_hash: Option<String>,
}

const LIMITS: &[&str] = &[
    "Counts only operations this account sent. A Soroban admin can also authorize a call inside a transaction someone else sends; Horizon does not list those under the admin.",
    "Privileged calls are picked by function name, the same way admin functions are listed: a name is a strong hint, not proof of what the call changed.",
    "Failed transactions are not counted.",
    "Horizon keeps history only from history_from_ledger on; anything older cannot be seen here.",
];

pub fn read<T: Transport>(horizon: &Horizon<T>, account: &str) -> Result<KeyActivity, Error> {
    let (as_of, from_ledger) = horizon.history_range()?;
    let now = epoch(&as_of).ok_or_else(|| Error::Unexpected(format!("time {as_of}")))?;
    let mut records = Vec::new();
    let mut cursor: Option<String> = None;
    let mut complete = false;
    for _ in 0..MAX_PAGES {
        let page = horizon.operations(account, cursor.as_deref(), PAGE)?;
        let short = page.len() < PAGE as usize;
        cursor = page
            .last()
            .and_then(|r| r["paging_token"].as_str())
            .map(str::to_string);
        records.extend(page);
        let oldest = records
            .last()
            .and_then(|r| r["created_at"].as_str())
            .and_then(epoch);
        if short || cursor.is_none() || oldest.is_some_and(|t| now - t > HISTORY_DAYS * 86_400) {
            complete = true;
            break;
        }
    }
    Ok(summarize(
        account,
        (&as_of, from_ledger),
        now,
        &records,
        complete,
    ))
}

pub fn summarize(
    account: &str,
    (as_of, history_from_ledger): (&str, u32),
    now: i64,
    records: &[serde_json::Value],
    complete: bool,
) -> KeyActivity {
    let mut last_sent = None;
    let mut sent_recent = 0;
    let mut calls_recent = 0;
    let mut contracts = std::collections::BTreeSet::new();
    let mut days = std::collections::BTreeSet::new();
    let mut privileged_calls = Vec::new();
    for r in records {
        if r["source_account"].as_str() != Some(account) {
            continue;
        }
        let (Some(time), Some(t)) = (
            r["created_at"].as_str(),
            r["created_at"].as_str().and_then(epoch),
        ) else {
            continue;
        };
        let tx = r["transaction_hash"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if last_sent.is_none() {
            last_sent = Some(Sent {
                time: time.into(),
                kind: r["type"].as_str().unwrap_or("unknown").into(),
                tx: tx.clone(),
            });
        }
        let age = now - t;
        let call = contract_call(r);
        if age <= RECENT_DAYS * 86_400 {
            sent_recent += 1;
            days.insert(time.get(..10).unwrap_or(time).to_string());
            if let Some((c, _, _, _)) = &call {
                calls_recent += 1;
                contracts.insert(c.clone());
            }
        }
        if age <= HISTORY_DAYS * 86_400 {
            if let Some((contract, function, category, hash)) =
                call.and_then(|(c, f, inputs, h)| call_category(&f, inputs).map(|k| (c, f, k, h)))
            {
                let code = matches!(category, Category::ReplaceCode | Category::SetDeployCode);
                privileged_calls.push(Call {
                    time: time.into(),
                    contract,
                    function,
                    category,
                    tx,
                    code_hash: hash.filter(|_| code),
                });
            }
        }
    }
    KeyActivity {
        account: account.into(),
        as_of: as_of.into(),
        history_from_ledger,
        recent_days: RECENT_DAYS,
        history_days: HISTORY_DAYS,
        last_sent,
        sent_recent,
        active_days_recent: days.len(),
        contract_calls_recent: calls_recent,
        contracts_called_recent: contracts.len(),
        privileged_calls,
        read_back_to: records
            .last()
            .and_then(|r| r["created_at"].as_str())
            .map(str::to_string),
        complete,
        limits: LIMITS.iter().map(|s| s.to_string()).collect(),
    }
}

type ContractCall = (String, String, Vec<Input>, Option<String>);

/// Contract, function name, argument types and first 32-byte argument of an invoke_contract operation.
fn contract_call(r: &serde_json::Value) -> Option<ContractCall> {
    if r["type"] != "invoke_host_function" {
        return None;
    }
    let params = r["parameters"].as_array()?;
    let val = |i: usize| -> Option<ScVal> {
        ScVal::from_xdr_base64(params.get(i)?["value"].as_str()?, Limits::none()).ok()
    };
    let ScVal::Address(a) = val(0)? else {
        return None;
    };
    let ScVal::Symbol(f) = val(1)? else {
        return None;
    };
    let inputs = (2..params.len())
        .map(|i| Input {
            name: "arg".into(),
            ty: match val(i) {
                // stands in for a caller, so add_/remove_ calls are judged like listed functions
                Some(ScVal::Address(_)) => {
                    return Input {
                        name: "caller".into(),
                        ty: "Address".into(),
                    }
                }
                Some(ScVal::Bytes(b)) if b.len() == 32 => "BytesN<32>".into(),
                _ => "Val".into(),
            },
        })
        .collect();
    let hash = (2..params.len()).find_map(|i| match val(i) {
        Some(ScVal::Bytes(b)) if b.len() == 32 => {
            Some(b.iter().map(|x| format!("{x:02x}")).collect::<String>())
        }
        _ => None,
    });
    Some((
        Address::from(&a).to_string(),
        f.to_utf8_string_lossy(),
        inputs,
        hash,
    ))
}

/// A call has no Wasm to read, so `upgrade` is taken at its word as replacing code.
fn call_category(name: &str, inputs: Vec<Input>) -> Option<Category> {
    let f = Function {
        name: name.into(),
        inputs,
        doc: String::new(),
    };
    classify(&f, true)
}

/// Seconds since 1970 for `YYYY-MM-DDTHH:MM:SSZ`.
pub fn epoch(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[10] != b'T' {
        return None;
    }
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (hh, mm, ss) = (n(11..13)?, n(14..16)?, n(17..19)?);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

#[cfg(test)]
mod tests {
    use super::epoch;

    #[test]
    fn epoch_matches_known_times() {
        assert_eq!(epoch("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(epoch("2000-03-01T00:00:00Z"), Some(951_868_800));
        assert_eq!(epoch("2026-12-24T12:00:55Z"), Some(1_798_113_655));
        assert_eq!(epoch("not a time"), None);
    }
}
