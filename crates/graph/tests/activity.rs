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

fn contract_val(n: u8) -> ScVal {
    ScVal::Address(ScAddress::Contract(Hash([n; 32]).into()))
}

fn inner(contract: u8, function: &str, args: Vec<ScVal>) -> ScVal {
    ScVal::Vec(Some(
        vec![
            contract_val(contract),
            ScVal::Symbol(ScSymbol(function.try_into().unwrap())),
            ScVal::Vec(Some(args.try_into().unwrap())),
        ]
        .try_into()
        .unwrap(),
    ))
}

/// Shaped like Aquarius's `batch(admins, calls, flag)`, read from mainnet on 26 Dec 2026.
fn batch(time: &str, calls: Vec<ScVal>) -> Value {
    let admins = ScVal::Vec(Some(vec![contract_val(1)].try_into().unwrap()));
    let list = ScVal::Vec(Some(calls.try_into().unwrap()));
    call(ADMIN, time, "batch", vec![admins, list, ScVal::Bool(false)])
}

#[test]
fn calls_inside_a_batch_are_read_with_the_hash_they_name() {
    let hash = ScVal::Bytes(vec![0xb3u8; 32].try_into().unwrap());
    let recs = vec![batch(
        "2026-12-06T21:20:21Z",
        vec![
            inner(9, "commit_upgrade", vec![contract_val(2), hash]),
            inner(9, "apply_upgrade", vec![contract_val(2)]),
            inner(8, "swap", vec![ScVal::U32(1)]),
        ],
    )];
    let a = summarize(ADMIN, (AS_OF, 59_880_241), now(), &recs, true);
    let got: Vec<_> = a
        .privileged_calls
        .iter()
        .map(|c| (c.function.as_str(), c.category, c.via.as_deref()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("commit_upgrade", Category::ReplaceCode, Some("batch")),
            ("apply_upgrade", Category::ReplaceCode, Some("batch")),
        ]
    );
    assert_eq!(
        a.privileged_calls[0].code_hash.as_deref(),
        Some("b3".repeat(32).as_str())
    );
    assert_eq!(a.batched_calls, 3);
    // the batch itself is one operation and one contract call
    assert_eq!(a.contract_calls_recent, 1);
}

#[test]
fn a_daily_key_is_active_on_at_most_30_of_the_last_30_days() {
    let recs: Vec<Value> = (0..40)
        .map(|d| {
            let t = epoch(AS_OF).unwrap() - d * 86_400;
            let day = t.div_euclid(86_400);
            // civil date for the record time, rebuilt from the day number
            let (y, m, dd) = civil(day);
            call(
                ADMIN,
                &format!("{y:04}-{m:02}-{dd:02}T20:00:00Z"),
                "deposit",
                vec![],
            )
        })
        .collect();
    let a = summarize(ADMIN, (AS_OF, 59_880_241), now(), &recs, true);
    assert_eq!(a.active_days_recent, 30);
}

fn civil(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[test]
fn focus_keeps_code_calls_on_mapped_contracts_and_groups_the_rest() {
    let hash = ScVal::Bytes(vec![1u8; 32].try_into().unwrap());
    let mapped = stellar_strkey::Contract([9; 32])
        .to_string()
        .as_str()
        .to_string();
    let recs = vec![batch(
        "2026-12-06T21:20:21Z",
        vec![
            inner(9, "commit_upgrade", vec![hash.clone()]),
            inner(5, "commit_upgrade", vec![hash.clone()]),
            inner(6, "commit_upgrade", vec![hash]),
            inner(9, "set_emergency_mode", vec![ScVal::Bool(true)]),
        ],
    )];
    let mut a = summarize(ADMIN, (AS_OF, 59_880_241), now(), &recs, true);
    a.focus(&[mapped.clone()].into_iter().collect());
    // the code call and the pause switch on the mapped contract stay one per row
    let kept: Vec<_> = a
        .privileged_calls
        .iter()
        .map(|c| (c.function.as_str(), c.flag))
        .collect();
    assert_eq!(
        kept,
        vec![("commit_upgrade", None), ("set_emergency_mode", Some(true))]
    );
    assert!(a.privileged_calls.iter().all(|c| c.contract == mapped));
    let groups: Vec<_> = a
        .grouped_calls
        .iter()
        .map(|g| (g.function.as_str(), g.count, g.contracts))
        .collect();
    assert_eq!(groups, vec![("commit_upgrade", 2, 2)]);
}
