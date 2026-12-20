//! Small modules written in WAT, so each power is tested on its own.

use lever_wasm::{analyze, Power};

fn module(imports: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module {imports}
            (memory (export "memory") 1)
            (func (export "hello") (result i64) i64.const 2)
            (@custom "contractspecv0" "")
        )"#
    ))
    .unwrap()
}

#[test]
fn update_current_contract_wasm_means_replaceable() {
    let f = analyze(&module(
        r#"(import "l" "6" (func (param i64) (result i64)))"#,
    ))
    .unwrap();
    assert!(f.can_replace_own_code());
}

#[test]
fn executable_ref_update_also_means_replaceable() {
    let f = analyze(&module(
        r#"(import "l" "j" (func (param i64 i64) (result i64)))"#,
    ))
    .unwrap();
    assert!(f.can_replace_own_code());
}

#[test]
fn deploy_and_tag_powers_are_separate_from_replacing_code() {
    let f = analyze(&module(
        r#"(import "l" "e" (func (param i64 i64 i64 i64) (result i64)))
           (import "l" "h" (func (param i64) (result i64)))"#,
    ))
    .unwrap();
    assert!(!f.can_replace_own_code());
    assert!(f.has(Power::DeployContracts));
    assert!(f.has(Power::PublishExecutableRefs));
}

#[test]
fn same_code_in_another_module_is_not_a_host_power() {
    // only the host module "l" can replace code; a lookalike import name must not count
    let f = analyze(&module(
        r#"(import "x" "6" (func (param i64) (result i64)))"#,
    ))
    .unwrap();
    assert!(!f.can_replace_own_code());
    assert_eq!(f.imports.len(), 1);
}

#[test]
fn non_function_imports_are_ignored() {
    let f = analyze(&module(r#"(import "l" "6" (global i64))"#)).unwrap();
    assert!(f.imports.is_empty());
    assert!(!f.can_replace_own_code());
}

#[test]
fn reads_exports_and_custom_sections() {
    let f = analyze(&module("")).unwrap();
    assert_eq!(f.exports, ["hello"]);
    assert!(f.custom_section("contractspecv0"));
}

#[test]
fn our_compiled_testnet_contract() {
    // built from fixtures/wasm/upg/lib.rs.txt; it calls update_current_contract_wasm
    let bytes = include_bytes!("../../../fixtures/wasm/upg/upg-v1.wasm");
    let f = analyze(bytes).unwrap();
    assert!(f.can_replace_own_code());
    assert!(f.exports.contains(&"upgrade".to_string()));
    assert!(f.exports.contains(&"version".to_string()));
    assert!(f.custom_section("contractspecv0"));
}
