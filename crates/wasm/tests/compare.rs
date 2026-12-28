//! What a release check must catch, each on a small module written in WAT.

use lever_wasm::compare::{compare, Change, Kind};

const AUTH: &str = r#"(import "a" "0" (func $auth (param i64) (result i64)))"#;
const PUT: &str = r#"(import "l" "_" (func $put (param i64) (result i64)))"#;
const SWAP: &str = r#"(import "l" "6" (func $swap (param i64) (result i64)))"#;

fn build(body: &str) -> Vec<u8> {
    wat::parse_str(format!("(module {body})")).unwrap()
}

fn func(name: &str, calls: &[&str]) -> String {
    let calls: String = calls
        .iter()
        .map(|c| format!("(drop (call ${c} (i64.const 0)))"))
        .collect();
    format!(r#"(func (export "{name}") (result i64) {calls} (i64.const 2))"#)
}

fn kinds(c: &[Change]) -> Vec<(Kind, Option<&str>)> {
    c.iter().map(|c| (c.kind, c.function.as_deref())).collect()
}

#[test]
fn the_same_build_changes_nothing() {
    let a = build(&format!(
        "{AUTH}{SWAP}{}",
        func("upgrade", &["auth", "swap"])
    ));
    assert_eq!(compare(&a, &a).unwrap(), vec![]);
}

#[test]
fn a_new_admin_function_is_a_new_power() {
    let old = build(&format!("{AUTH}{PUT}{}", func("deposit", &["auth"])));
    let new = build(&format!(
        "{AUTH}{PUT}{}{}",
        func("deposit", &["auth"]),
        func("sweep", &["auth", "put"])
    ));
    let c = compare(&old, &new).unwrap();
    assert_eq!(kinds(&c), [(Kind::AdminFunctionAdded, Some("sweep"))]);
    assert!(!c[0].text.contains("never asks"), "{}", c[0].text);
}

#[test]
fn a_new_admin_function_without_a_signature_says_so() {
    let old = build(&format!("{AUTH}{PUT}{}", func("deposit", &["auth"])));
    let new = build(&format!(
        "{AUTH}{PUT}{}{}",
        func("deposit", &["auth"]),
        func("sweep", &["put"])
    ));
    let c = compare(&old, &new).unwrap();
    assert!(c[0].text.contains("never asks for a signature"));
    assert_eq!(c[0].id, "sweep:unsigned");
}

#[test]
fn a_dropped_signature_is_caught_even_when_nothing_else_moves() {
    let old = build(&format!(
        "{AUTH}{PUT}{}",
        func("withdraw", &["auth", "put"])
    ));
    let new = build(&format!("{AUTH}{PUT}{}", func("withdraw", &["put"])));
    let c = compare(&old, &new).unwrap();
    assert_eq!(kinds(&c), [(Kind::AuthRemoved, Some("withdraw"))]);
    assert_eq!(c[0].id, "withdraw:unsigned");
}

#[test]
fn a_harmless_name_that_replaces_the_code_is_caught() {
    let old = build(&format!(
        "{AUTH}{SWAP}{}",
        func("upgrade", &["auth", "swap"])
    ));
    let new = build(&format!(
        "{AUTH}{SWAP}{}{}",
        func("upgrade", &["auth", "swap"]),
        func("sync", &["swap"])
    ));
    let c = compare(&old, &new).unwrap();
    assert_eq!(kinds(&c), [(Kind::CodeFunctionAdded, Some("sync"))]);
    assert!(c[0].text.contains("never asks for a signature"));
}

#[test]
fn gaining_and_losing_the_power_to_upgrade() {
    let fixed = build(&format!("{AUTH}{}", func("deposit", &["auth"])));
    let open = build(&format!(
        "{AUTH}{SWAP}{}{}",
        func("deposit", &["auth"]),
        func("upgrade", &["auth", "swap"])
    ));
    assert_eq!(
        kinds(&compare(&fixed, &open).unwrap()),
        [
            (Kind::BecameReplaceable, None),
            (Kind::CodeFunctionAdded, Some("upgrade"))
        ]
    );
    let back = compare(&open, &fixed).unwrap();
    assert_eq!(
        kinds(&back),
        [
            (Kind::BecameFixed, None),
            (Kind::FunctionRemoved, Some("upgrade"))
        ]
    );
    assert!(back.iter().all(|c| !c.kind.adds_power()));
}

#[test]
fn deploying_contracts_is_a_new_power() {
    let old = build(&func("go", &[]));
    let new = build(&format!(
        r#"(import "l" "3" (func $deploy (param i64) (result i64))){}"#,
        func("go", &["deploy"])
    ));
    assert_eq!(
        kinds(&compare(&old, &new).unwrap()),
        [
            (Kind::UnsignedFunctionAdded, Some("go")),
            (Kind::HostPowerAdded, None)
        ]
    );
}

#[test]
fn calls_through_helpers_and_tables_are_followed() {
    let helper = |inner: &str| {
        build(&format!(
            r#"{AUTH}{SWAP}(type $t (func (param i64) (result i64)))
               (table 1 funcref) (elem (i32.const 0) $deep)
               (func $deep (param i64) (result i64) {inner})
               (func (export "poke") (result i64)
                 (call_indirect (type $t) (i64.const 0) (i32.const 0)))"#
        ))
    };
    let old = helper("(call $auth (local.get 0))");
    let new = helper("(call $swap (local.get 0))");
    assert_eq!(
        kinds(&compare(&old, &new).unwrap()),
        [
            (Kind::CodeFunctionAdded, Some("poke")),
            (Kind::AuthRemoved, Some("poke"))
        ]
    );
}

#[test]
fn the_constructor_is_not_a_new_way_in() {
    let old = build(&format!(
        "{AUTH}{SWAP}{}",
        func("upgrade", &["auth", "swap"])
    ));
    let new = build(&format!(
        "{AUTH}{SWAP}{}{}",
        func("upgrade", &["auth", "swap"]),
        func("__constructor", &["swap"])
    ));
    assert_eq!(compare(&old, &new).unwrap(), vec![]);
}

#[test]
fn a_file_that_is_not_wasm_is_an_error() {
    let ok = build(&func("go", &[]));
    assert!(compare(&ok, b"not wasm").is_err());
}

#[test]
fn a_plain_call_is_caught_where_a_table_already_hid_a_possible_one() {
    // "poke" makes an indirect call, so before the change it might already have replaced the code
    let module = |poke: &str| {
        build(&format!(
            r#"{SWAP}(type $t (func (param i64) (result i64)))
               (table 1 funcref) (elem (i32.const 0) $deep)
               (func $deep (param i64) (result i64) (call $swap (local.get 0)))
               (func (export "poke") (result i64) {poke}
                 (call_indirect (type $t) (i64.const 0) (i32.const 0)))"#
        ))
    };
    let (old, new) = (module(""), module("(drop (call $swap (i64.const 0)))"));
    assert_eq!(
        kinds(&compare(&old, &new).unwrap()),
        [(Kind::CodeFunctionAdded, Some("poke"))]
    );
    assert_eq!(compare(&old, &old).unwrap(), vec![]);
}

#[test]
fn a_function_made_to_do_nothing_is_not_a_lost_check() {
    // three mainnet upgrades in Dec 2026 did this to renounce_ownership, to switch it off
    let old = build(&format!(
        "{AUTH}{PUT}{}",
        func("renounce", &["auth", "put"])
    ));
    let new = build(&format!("{AUTH}{PUT}{}", func("renounce", &[])));
    let c = compare(&old, &new).unwrap();
    assert_eq!(kinds(&c), [(Kind::Disabled, Some("renounce"))]);
    assert!(!c[0].kind.adds_power());
}

#[test]
fn a_new_read_is_not_a_power_even_with_an_admin_sounding_name() {
    let old = build(&format!("{AUTH}{}", func("deposit", &["auth"])));
    let new = build(&format!(
        r#"{AUTH}(import "l" "1" (func $get (param i64) (result i64))){}{}"#,
        func("deposit", &["auth"]),
        func("paused", &["get"])
    ));
    assert_eq!(
        kinds(&compare(&old, &new).unwrap()),
        [(Kind::FunctionAdded, Some("paused"))]
    );
}

#[test]
fn a_new_function_that_writes_without_a_signature_is_a_new_power() {
    let calls = |import: &str| {
        build(&format!(
            "{AUTH}{import}{}{}",
            func("deposit", &["auth"]),
            func("tidy", &["f"])
        ))
    };
    let old = build(&format!("{AUTH}{}", func("deposit", &["auth"])));
    for (module, code) in [("l", "_"), ("l", "2"), ("d", "_"), ("d", "0"), ("l", "zz")] {
        let new = calls(&format!(
            r#"(import "{module}" "{code}" (func $f (param i64) (result i64)))"#
        ));
        let c = compare(&old, &new).unwrap();
        assert_eq!(
            kinds(&c),
            [(Kind::UnsignedFunctionAdded, Some("tidy"))],
            "{module}.{code}"
        );
        assert_eq!(c[0].id, "tidy:unsigned");
    }
}

#[test]
fn an_account_contracts_own_signature_check_is_not_called_unsigned() {
    let old = build(&format!("{AUTH}{PUT}{}", func("go", &["auth"])));
    let new = build(&format!(
        "{AUTH}{PUT}{}{}",
        func("go", &["auth"]),
        func("__check_auth", &["put"])
    ));
    assert_eq!(
        kinds(&compare(&old, &new).unwrap()),
        [(Kind::FunctionAdded, Some("__check_auth"))]
    );
}

#[test]
fn a_harmless_function_that_starts_to_act_is_caught() {
    let module = |body: &str| build(&format!("{AUTH}{PUT}{body}"));
    let (read, write) = (
        module(&func("tally", &[])),
        module(&func("tally", &["put"])),
    );
    assert_eq!(
        kinds(&compare(&read, &write).unwrap()),
        [(Kind::UnsignedFunctionAdded, Some("tally"))]
    );
    let (stub, real) = (
        module(&func("sweep", &[])),
        module(&func("sweep", &["auth", "put"])),
    );
    assert_eq!(
        kinds(&compare(&stub, &real).unwrap()),
        [(Kind::AdminFunctionAdded, Some("sweep"))]
    );
}

#[test]
fn the_contract_marker_is_ignored_only_while_it_does_nothing() {
    let old = build(&format!("{PUT}{}", func("go", &[])));
    let marked = build(&format!("{PUT}{}{}", func("go", &[]), func("_", &[])));
    let armed = build(&format!("{PUT}{}{}", func("go", &[]), func("_", &["put"])));
    assert_eq!(compare(&old, &marked).unwrap(), vec![]);
    assert_eq!(
        kinds(&compare(&marked, &armed).unwrap()),
        [(Kind::UnsignedFunctionAdded, Some("_"))]
    );
}

#[test]
fn every_kind_of_new_power_stops_a_release() {
    use Kind::*;
    for k in [
        BecameReplaceable,
        CodeFunctionAdded,
        AdminFunctionAdded,
        AuthRemoved,
        UnsignedFunctionAdded,
        HostPowerAdded,
    ] {
        assert!(k.adds_power(), "{k:?}");
    }
    for k in [
        BecameFixed,
        Disabled,
        FunctionAdded,
        FunctionRemoved,
        SignatureChanged,
    ] {
        assert!(!k.adds_power(), "{k:?}");
    }
}

#[test]
fn new_powers_are_listed_before_other_changes() {
    let old = build(&format!("{AUTH}{PUT}{}", func("deposit", &["auth"])));
    let new = build(&format!("{AUTH}{PUT}{}", func("sweep", &["auth", "put"])));
    assert_eq!(
        kinds(&compare(&old, &new).unwrap()),
        [
            (Kind::AdminFunctionAdded, Some("sweep")),
            (Kind::FunctionRemoved, Some("deposit"))
        ]
    );
}

#[test]
fn a_power_the_contract_already_had_is_not_new() {
    let deploy = r#"(import "l" "3" (func $deploy (param i64) (result i64)))"#;
    let old = build(&format!(
        "{AUTH}{deploy}{}",
        func("go", &["auth", "deploy"])
    ));
    assert_eq!(compare(&old, &old).unwrap(), vec![]);
}

#[test]
fn a_call_through_a_function_reference_is_followed() {
    // no table here: "sync" reaches the swap only through the reference it takes itself
    let module = |sync: &str| {
        build(&format!(
            r#"{AUTH}{SWAP}(type $t (func (result i64)))
               (func $swapper (export "upgrade") (result i64)
                 (drop (call $auth (i64.const 0))) (call $swap (i64.const 0)))
               (func (export "sync") (result i64) {sync})"#
        ))
    };
    let (old, new) = (
        module("(i64.const 2)"),
        module("(call_ref $t (ref.func $swapper))"),
    );
    let c = compare(&old, &new).unwrap();
    assert_eq!(kinds(&c), [(Kind::CodeFunctionAdded, Some("sync"))]);
}
