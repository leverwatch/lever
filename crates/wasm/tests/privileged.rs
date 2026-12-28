//! How functions are sorted into admin actions, from a spec made for each case.

use lever_wasm::{compare::signature, privilege::classify, Category, Function, WasmFacts};
use lever_wasm::{spec, Power, HOST_FNS};
use stellar_xdr::{
    Limits, ScSpecEntry, ScSpecFunctionInputV0, ScSpecFunctionV0, ScSpecTypeBytesN, ScSpecTypeDef,
    ScSpecTypeVec, WriteXdr,
};

fn hash() -> ScSpecTypeDef {
    ScSpecTypeDef::BytesN(ScSpecTypeBytesN { n: 32 })
}

fn section(name: &str, inputs: Vec<(&str, ScSpecTypeDef)>) -> Vec<u8> {
    let inputs: Vec<_> = inputs
        .into_iter()
        .map(|(name, type_)| ScSpecFunctionInputV0 {
            doc: "".try_into().unwrap(),
            name: name.try_into().unwrap(),
            type_,
        })
        .collect();
    ScSpecEntry::FunctionV0(ScSpecFunctionV0 {
        doc: "".try_into().unwrap(),
        name: name.try_into().unwrap(),
        inputs: inputs.try_into().unwrap(),
        outputs: vec![].try_into().unwrap(),
    })
    .to_xdr(Limits::none())
    .unwrap()
}

fn function(name: &str, inputs: Vec<(&str, ScSpecTypeDef)>) -> Function {
    spec::functions(&section(name, inputs)).unwrap().remove(0)
}

fn facts(power: Option<Power>, spec: Vec<u8>) -> WasmFacts {
    WasmFacts {
        imports: vec![],
        host_fns: HOST_FNS.iter().filter(|f| f.power == power).collect(),
        exports: vec![],
        custom_sections: vec!["contractspecv0".into()],
        spec: Some(spec),
    }
}

#[test]
fn a_code_hash_is_deployed_code_only_where_the_contract_can_deploy() {
    let spec = || section("set_pool_hash", vec![("hash", hash())]);
    let category = |f: WasmFacts| f.privileged().unwrap()[0].1;
    let deploys = facts(Some(Power::DeployContracts), spec());
    assert_eq!(category(deploys), Category::SetDeployCode);
    let cannot = facts(Some(Power::ReplaceOwnCode), spec());
    assert_eq!(category(cannot), Category::SetParameters);
}

#[test]
fn reads_about_upgrades_are_not_admin_actions() {
    for name in ["get_upgrade_hash", "is_upgrade_allowed", "query_upgrade"] {
        assert_eq!(classify(&function(name, vec![("h", hash())]), true), None);
    }
}

#[test]
fn a_code_setter_is_known_by_its_name_or_by_its_argument() {
    let by_name = function("set_wasm", vec![("id", ScSpecTypeDef::U32)]);
    let by_argument = function("set_code", vec![("id", hash())]);
    for f in [by_name, by_argument] {
        assert_eq!(classify(&f, false), Some(Category::SetDeployCode), "{f:?}");
    }
}

#[test]
fn signatures_show_names_and_types() {
    let list = ScSpecTypeDef::Vec(Box::new(ScSpecTypeVec {
        element_type: Box::new(ScSpecTypeDef::Address),
    }));
    let f = function("swap", vec![("wasm_hash", hash()), ("path", list)]);
    assert_eq!(
        signature(&f),
        "swap(wasm_hash: BytesN<32>, path: Vec<Address>)"
    );
}

#[test]
fn a_missing_section_is_not_found() {
    let f = facts(None, vec![]);
    assert!(f.custom_section("contractspecv0"));
    assert!(!f.custom_section("contractmetav0"));
}
