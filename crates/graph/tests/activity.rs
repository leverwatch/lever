//! Key activity from Horizon operations: four real records for the Soroswap aggregator
//! admin (read 25 Dec 2026), plus made-up ones for the edges.

use lever_graph::activity::{epoch, summarize};
use lever_wasm::Category;
use serde_json::{json, Value};
use stellar_xdr::{Hash, Limits, ScAddress, ScSymbol, ScVal, WriteXdr};

const ADMIN: &str = "GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER";
const AS_OF: &str = "2026-12-25T20:47:40Z";

fn real() -> Vec<Value> {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/horizon/aggregator-admin-operations.json"
    ))
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn b64(v: ScVal) -> String {
    v.to_xdr_base64(Limits::none()).unwrap()
}

fn call(source: &str, time: &str, function: &str, args: Vec<ScVal>) -> Value {
    let mut params = vec![
        json!({ "type": "Address", "value": b64(ScVal::Address(ScAddress::Contract(Hash([7; 32]).into()))) }),
        json!({ "type": "Sym", "value": b64(ScVal::Symbol(ScSymbol(function.try_into().unwrap()))) }),
    ];
    params.extend(
        args.into_iter()
            .map(|a| json!({ "type": "Val", "value": b64(a) })),
    );
    json!({
        "source_account": source, "type": "invoke_host_function", "created_at": time,
        "transaction_hash": format!("tx-{function}-{time}"), "paging_token": "1", "parameters": params
    })
}

fn now() -> i64 {
    epoch(AS_OF).unwrap()
}

#[test]
fn real_records_give_last_sent_and_privileged_calls() {
    let a = summarize(ADMIN, (AS_OF, 59_880_241), now(), &real(), true);
    let last = a.last_sent.as_ref().unwrap();
    assert_eq!(last.time, "2026-12-24T12:00:55Z");
    assert!(last.tx.starts_with("d2bc3539"));
    // the payment was sent by another account, so it does not count
    assert_eq!(a.sent_recent, 3);
    assert_eq!(a.active_days_recent, 2);
    assert_eq!(a.contract_calls_recent, 3);
    let names: Vec<_> = a
        .privileged_calls
        .iter()
        .map(|c| (c.function.as_str(), c.category))
        .collect();
    // deposit is a user call and is left out
    assert_eq!(
        names,
        vec![
            ("set_liquidity_strategy", Category::SetParameters),
            ("rescue", Category::MoveFunds)
        ]
    );
    assert_eq!(
        a.privileged_calls[1].contract,
        "CD6X2YYTN7YCAGHQSMLJXSCANFLUM4ODZXHVK4UJ2Y564NC2EXIIDZN5"
    );
}

#[test]
fn windows_cut_counts_and_history_apart() {
    let recs = vec![
        call(
            ADMIN,
            "2026-12-20T00:00:00Z",
            "upgrade",
            vec![ScVal::Bytes(vec![1u8; 32].try_into().unwrap())],
        ),
        // 40 days back: outside the 30-day counts, inside the 90-day history
        call(ADMIN, "2026-11-15T00:00:00Z", "set_admin", vec![]),
        // 120 days back: outside both
        call(ADMIN, "2026-08-27T00:00:00Z", "pause", vec![]),
    ];
    let a = summarize(ADMIN, (AS_OF, 59_880_241), now(), &recs, true);
    assert_eq!(a.sent_recent, 1);
    let got: Vec<_> = a
        .privileged_calls
        .iter()
        .map(|c| (c.function.as_str(), c.category))
        .collect();
    assert_eq!(
        got,
        vec![
            ("upgrade", Category::ReplaceCode),
            ("set_admin", Category::ChangeControl)
        ]
    );
    assert_eq!(a.read_back_to.as_deref(), Some("2026-08-27T00:00:00Z"));
    // the Wasm hash an upgrade names is kept, so a reader can match it to the code running now
    assert_eq!(
        a.privileged_calls[0].code_hash.as_deref(),
        Some("01".repeat(32).as_str())
    );
    assert_eq!(a.privileged_calls[1].code_hash, None);
}

#[test]
fn list_edits_count_only_when_they_name_an_address() {
    let who = ScVal::Address(ScAddress::Contract(Hash([9; 32]).into()));
    let recs = vec![
        call(ADMIN, "2026-12-20T00:00:00Z", "add_depositor", vec![who]),
        call(
            ADMIN,
            "2026-12-19T00:00:00Z",
            "add_liquidity",
            vec![ScVal::U32(5)],
        ),
    ];
    let a = summarize(ADMIN, (AS_OF, 59_880_241), now(), &recs, true);
    let got: Vec<_> = a
        .privileged_calls
        .iter()
        .map(|c| c.function.as_str())
        .collect();
    assert_eq!(got, vec!["add_depositor"]);
}

#[test]
fn an_account_that_sent_nothing_has_no_last_sent() {
    let a = summarize(ADMIN, (AS_OF, 59_880_241), now(), &[], true);
    assert!(a.last_sent.is_none());
    assert_eq!(a.active_days_recent, 0);
    assert!(a.privileged_calls.is_empty());
    assert!(!a.limits.is_empty());
    assert_eq!(a.history_from_ledger, 59_880_241);
}
