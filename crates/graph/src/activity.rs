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
    /// UTC dates, among the last `recent_days` (today included), on which it sent at least one operation.
    pub active_days_recent: usize,
    /// Contract calls among them, and how many different contracts they reached.
    pub contract_calls_recent: usize,
    pub contracts_called_recent: usize,
    /// Calls in the last `history_days` whose function name looks privileged, newest first,
    /// including calls made from inside a batch call.
    pub privileged_calls: Vec<Call>,
    /// Calls folded into one line per function by [`KeyActivity::focus`]; empty until then.
    pub grouped_calls: Vec<CallGroup>,
    /// Calls found inside batch calls in the last `history_days`.
    pub batched_calls: usize,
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
    /// Set when the call was made from inside another call, such as a batch: that call's function.
    pub via: Option<String>,
    /// The first true/false argument, such as the on/off of `set_emergency_mode`.
    pub flag: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct CallGroup {
    pub function: String,
    pub category: Category,
    pub count: usize,
    /// How many different contracts the calls went to.
    pub contracts: usize,
    pub latest_time: String,
    pub latest_tx: String,
    pub via: Option<String>,
}

/// Code, control and fund calls stay one per row; other privileged calls are grouped.
pub fn one_by_one(c: Category) -> bool {
    matches!(
        c,
        Category::ReplaceCode
            | Category::SetDeployCode
            | Category::ChangeControl
            | Category::MoveFunds
    )
}

impl KeyActivity {
    /// Keeps code, control, fund and pause calls to `contracts` one per row and folds every
    /// other privileged call into one group per function, so a busy account stays readable.
    pub fn focus(&mut self, contracts: &std::collections::BTreeSet<String>) {
        let mut groups: std::collections::BTreeMap<
            (String, Option<String>),
            (CallGroup, std::collections::BTreeSet<String>),
        > = Default::default();
        let calls = std::mem::take(&mut self.privileged_calls);
        for c in calls {
            if (one_by_one(c.category) || c.category == Category::Pause)
                && contracts.contains(&c.contract)
            {
                self.privileged_calls.push(c);
                continue;
            }
            let e = groups
                .entry((c.function.clone(), c.via.clone()))
                .or_insert_with(|| {
                    (
                        CallGroup {
                            function: c.function.clone(),
                            category: c.category,
                            count: 0,
                            contracts: 0,
                            latest_time: c.time.clone(),
                            latest_tx: c.tx.clone(),
                            via: c.via.clone(),
                        },
                        Default::default(),
                    )
                });
            e.0.count += 1;
            e.1.insert(c.contract);
            // calls arrive newest first, so the first one seen is the latest
        }
        self.grouped_calls = groups
            .into_values()
            .map(|(mut g, set)| {
                g.contracts = set.len();
                g
            })
            .collect();
        self.grouped_calls
            .sort_by_key(|g| std::cmp::Reverse(g.count));
    }
}

const LIMITS: &[&str] = &[
    "Counts only operations this account sent. A Soroban admin can also authorize a call inside a transaction someone else sends; Horizon does not list those under the admin.",
    "Privileged calls are picked by function name, the same way admin functions are listed: a name is a strong hint, not proof of what the call changed.",
    "Failed transactions are not counted.",
    "Horizon keeps history only from history_from_ledger on; anything older cannot be seen here.",
    "Calls made from inside a batch are found when the batch passes each call as a contract address, a function name and a list of arguments; a batch built another way is counted as one call by its own name.",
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
    let first_day = now.div_euclid(86_400) - (RECENT_DAYS - 1);
    let mut privileged_calls = Vec::new();
    let mut batched_calls = 0;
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
        let calls = invocations(r);
        if age <= RECENT_DAYS * 86_400 {
            sent_recent += 1;
            if let Some(outer) = calls.first() {
                calls_recent += 1;
                contracts.insert(outer.contract.clone());
            }
        }
        // whole UTC dates, so a 30-day window never touches 31 of them
        if t.div_euclid(86_400) >= first_day {
            days.insert(t.div_euclid(86_400));
        }
        if age <= HISTORY_DAYS * 86_400 {
            batched_calls += calls.iter().filter(|c| c.via.is_some()).count();
            for c in calls {
                let Some(category) = call_category(&c.function, c.inputs) else {
                    continue;
                };
                let code = matches!(category, Category::ReplaceCode | Category::SetDeployCode);
                privileged_calls.push(Call {
                    time: time.into(),
                    contract: c.contract,
                    function: c.function,
                    category,
                    tx: tx.clone(),
                    code_hash: c.hash.filter(|_| code),
                    via: c.via,
                    flag: c.flag,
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
        grouped_calls: Vec::new(),
        batched_calls,
        read_back_to: records
            .last()
            .and_then(|r| r["created_at"].as_str())
            .map(str::to_string),
        complete,
        limits: LIMITS.iter().map(|s| s.to_string()).collect(),
    }
}

struct Invocation {
    contract: String,
    function: String,
    inputs: Vec<Input>,
    hash: Option<String>,
    via: Option<String>,
    flag: Option<bool>,
}

/// The operation's own contract call first, then every call found inside its arguments.
fn invocations(r: &serde_json::Value) -> Vec<Invocation> {
    if r["type"] != "invoke_host_function" {
        return Vec::new();
    }
    let Some(params) = r["parameters"].as_array() else {
        return Vec::new();
    };
    let vals: Vec<ScVal> = params
        .iter()
        .filter_map(|p| ScVal::from_xdr_base64(p["value"].as_str()?, Limits::none()).ok())
        .collect();
    if vals.len() != params.len() || vals.len() < 2 {
        return Vec::new();
    }
    let (ScVal::Address(a), ScVal::Symbol(f)) = (&vals[0], &vals[1]) else {
        return Vec::new();
    };
    let outer = describe(a, &f.to_utf8_string_lossy(), &vals[2..], None);
    let mut out = vec![];
    for v in &vals[2..] {
        inner_calls(v, &outer.function, &mut out, 0);
    }
    out.insert(0, outer);
    out
}

/// A call passed as data: `[contract address, function name, [arguments]]`.
fn inner_calls(v: &ScVal, via: &str, out: &mut Vec<Invocation>, depth: usize) {
    if depth > 4 {
        return;
    }
    let ScVal::Vec(Some(items)) = v else {
        if let ScVal::Map(Some(m)) = v {
            for e in m.iter() {
                inner_calls(&e.val, via, out, depth + 1);
            }
        }
        return;
    };
    if let [ScVal::Address(a @ stellar_xdr::ScAddress::Contract(_)), ScVal::Symbol(f), ScVal::Vec(args)] =
        items.as_slice()
    {
        let args: Vec<ScVal> = args.as_ref().map(|a| a.to_vec()).unwrap_or_default();
        out.push(describe(
            a,
            &f.to_utf8_string_lossy(),
            &args,
            Some(via.to_string()),
        ));
        return;
    }
    for item in items.iter() {
        inner_calls(item, via, out, depth + 1);
    }
}

/// Argument types and the first 32-byte argument (a Wasm hash, for code calls).
fn describe(
    contract: &stellar_xdr::ScAddress,
    function: &str,
    args: &[ScVal],
    via: Option<String>,
) -> Invocation {
    let inputs = args
        .iter()
        .map(|v| match v {
            // stands in for a caller, so add_/remove_ calls are judged like listed functions
            ScVal::Address(_) => Input {
                name: "caller".into(),
                ty: "Address".into(),
            },
            ScVal::Bytes(b) if b.len() == 32 => Input {
                name: "arg".into(),
                ty: "BytesN<32>".into(),
            },
            _ => Input {
                name: "arg".into(),
                ty: "Val".into(),
            },
        })
        .collect();
    let hash = args.iter().find_map(|v| match v {
        ScVal::Bytes(b) if b.len() == 32 => Some(b.iter().map(|x| format!("{x:02x}")).collect()),
        _ => None,
    });
    let flag = args.iter().find_map(|v| match v {
        ScVal::Bool(b) => Some(*b),
        _ => None,
    });
    Invocation {
        contract: Address::from(contract).to_string(),
        function: function.into(),
        inputs,
        hash,
        via,
        flag,
    }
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
