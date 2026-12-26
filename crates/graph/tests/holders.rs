//! Resolving admin addresses, using recorded mainnet responses and stand-in contract code.

use std::collections::HashMap;

use lever_graph::{Address, CodeSource, ContractKind, Control, Error, Holder, Resolver};
use lever_rpc::{FixtureTransport, Horizon, Rpc};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/rpc");

/// Serves made-up code per Wasm hash, so a real contract can be treated as a
/// smart account without shipping anyone's binary.
struct FakeCode(HashMap<&'static str, Vec<u8>>);

impl CodeSource for FakeCode {
    fn wasm(&self, hash: &str) -> Result<Vec<u8>, Error> {
        self.0
            .get(hash)
            .cloned()
            .ok_or_else(|| Error::Unexpected(format!("no stand-in code for {hash}")))
    }
}

fn wat(exports: &[&str]) -> Vec<u8> {
    let funcs: String = exports
        .iter()
        .map(|e| format!(r#"(func (export "{e}"))"#))
        .collect();
    wat::parse_str(format!("(module {funcs})")).unwrap()
}

const AGGREGATOR_WASM: &str = "72138d720c2d89831906a5f6e88dcf832abda02125fa32e9f0ebf1714041901f";
const AQUARIUS_WASM: &str = "b369fb31aea78d4bae7678405b1b46fe6349ea1b9997cf643fb23ffe72865442";

fn with<R>(code: FakeCode, f: impl FnOnce(&Resolver<&FixtureTransport, FakeCode>) -> R) -> R {
    let t = FixtureTransport::replay(DIR);
    let rpc = Rpc::new("https://rpc.lightsail.network", &t);
    let horizon = Horizon::new("https://horizon.stellar.org", &t);
    let r = Resolver {
        rpc: &rpc,
        horizon: &horizon,
        code: &code,
        max_depth: 3,
        simulate_calls: false,
        only_code_functions: false,
    };
    f(&r)
}

#[test]
fn account_admins_resolve_to_their_keys() {
    with(FakeCode(HashMap::new()), |r| {
        let h = r
            .resolve(&Address::Account(
                "GAX2VVWVHU5YQY5J3NJBXKHI3FFKZN54BE6GRJCWSIKSBZTQWJJNJMPC".into(),
            ))
            .unwrap();
        let Holder::Account(c) = h else {
            panic!("{h:?}")
        };
        assert_eq!(c.contract_calls, Control::Locked);
    });
}

#[test]
fn custom_account_admin_is_followed_and_gaps_stay_visible() {
    // pretend the aggregator is a smart account; its stored addresses become its inner holders
    let code = FakeCode(HashMap::from([
        (AGGREGATOR_WASM, wat(&["__check_auth"])),
        (AQUARIUS_WASM, wat(&["swap"])),
    ]));
    with(code, |r| {
        let h = r
            .resolve(&Address::Contract(
                "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4".into(),
            ))
            .unwrap();
        let Holder::Contract {
            kind,
            inner,
            truncated,
            can_replace_own_code,
            ..
        } = h
        else {
            panic!()
        };
        assert_eq!(kind, ContractKind::CustomAccount);
        assert_eq!(can_replace_own_code, Some(false));
        assert!(!truncated);

        let find = |p: &str| {
            inner
                .iter()
                .find(|(path, _)| path == p)
                .map(|(_, h)| h)
                .unwrap()
        };
        let Holder::Account(admin) = find("Config.admin") else {
            panic!()
        };
        assert_eq!(
            admin.contract_calls,
            Control::Keys {
                needed: 1,
                of: 1,
                threshold: 0
            }
        );

        // an ordinary contract is classified but not followed
        let Holder::Contract { kind, inner, .. } = find("Config.aqua_router") else {
            panic!()
        };
        assert_eq!(*kind, ContractKind::Unknown);
        assert!(inner.is_empty());

        // never recorded: shows up as unresolved instead of failing the whole map
        assert!(matches!(
            find("Config.soroswap_router"),
            Holder::Unresolved { .. }
        ));
    });
}

#[test]
fn depth_limit_marks_truncation() {
    let code = FakeCode(HashMap::from([(AGGREGATOR_WASM, wat(&["__check_auth"]))]));
    let t = FixtureTransport::replay(DIR);
    let rpc = Rpc::new("https://rpc.lightsail.network", &t);
    let horizon = Horizon::new("https://horizon.stellar.org", &t);
    let r = Resolver {
        rpc: &rpc,
        horizon: &horizon,
        code: &code,
        max_depth: 0,
        simulate_calls: false,
        only_code_functions: false,
    };
    let h = r
        .resolve(&Address::Contract(
            "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4".into(),
        ))
        .unwrap();
    let Holder::Contract {
        inner, truncated, ..
    } = h
    else {
        panic!()
    };
    assert!(truncated);
    assert!(inner.is_empty());
}
