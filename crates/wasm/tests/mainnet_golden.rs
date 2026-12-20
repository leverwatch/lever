//! Mainnet Wasm, fetched by hash into fixtures/wasm/cache (not committed; see SOURCES.tsv).
//! Expected values come from a separate Python parser run on the same files on 20 Dec 2026,
//! not from this crate. Run `cargo run -p lever-wasm --example record_wasm` first.

use lever_wasm::{analyze, Power};

struct Expect {
    label: &'static str,
    replace: bool,
    deploy: bool,
    imports: usize,
    exports: usize,
}

const EXPECT: &[Expect] = &[
    Expect {
        label: "aquarius-router",
        replace: true,
        deploy: true,
        imports: 65,
        exports: 78,
    },
    Expect {
        label: "blend-backstop-v2.1",
        replace: false,
        deploy: false,
        imports: 41,
        exports: 18,
    },
    Expect {
        label: "blend-comet-v1.1",
        replace: false,
        deploy: false,
        imports: 40,
        exports: 29,
    },
    Expect {
        label: "blend-emitter",
        replace: false,
        deploy: false,
        imports: 23,
        exports: 10,
    },
    Expect {
        label: "blend-pool-factory-v2.1",
        replace: false,
        deploy: true,
        imports: 23,
        exports: 4,
    },
    Expect {
        label: "blend-pool-fixed",
        replace: false,
        deploy: false,
        imports: 49,
        exports: 28,
    },
    Expect {
        label: "defindex-factory",
        replace: false,
        deploy: true,
        imports: 19,
        exports: 14,
    },
    Expect {
        label: "defindex-strategy-blend-usdc-fixed",
        replace: false,
        deploy: false,
        imports: 31,
        exports: 9,
    },
    Expect {
        label: "soroswap-aggregator-v3",
        replace: true,
        deploy: false,
        imports: 40,
        exports: 13,
    },
    Expect {
        label: "soroswap-factory",
        replace: false,
        deploy: true,
        imports: 20,
        exports: 13,
    },
    Expect {
        label: "soroswap-router",
        replace: false,
        deploy: false,
        imports: 28,
        exports: 21,
    },
];

#[test]
#[ignore = "needs fixtures/wasm/cache: cargo run -p lever-wasm --example record_wasm"]
fn mainnet_contracts_match_independent_parse() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/wasm/cache");
    for e in EXPECT {
        let bytes = std::fs::read(format!("{dir}/{}.wasm", e.label))
            .unwrap_or_else(|err| panic!("{}: {err} (run the record_wasm example)", e.label));
        let f = analyze(&bytes).unwrap();
        assert_eq!(f.can_replace_own_code(), e.replace, "{} replace", e.label);
        assert_eq!(
            f.has(Power::DeployContracts),
            e.deploy,
            "{} deploy",
            e.label
        );
        assert_eq!(f.imports.len(), e.imports, "{} imports", e.label);
        assert_eq!(f.exports.len(), e.exports, "{} exports", e.label);
        assert!(f.custom_section("contractspecv0"), "{} has a spec", e.label);
    }
}

const LABELS: &[&str] = &[
    "aquarius-router",
    "blend-backstop-v2.1",
    "blend-comet-v1.1",
    "blend-emitter",
    "blend-pool-factory-v2.1",
    "blend-pool-fixed",
    "defindex-factory",
    "defindex-strategy-blend-usdc-fixed",
    "soroswap-aggregator-v3",
    "soroswap-factory",
    "soroswap-router",
];

fn cached(label: &str) -> lever_wasm::WasmFacts {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/wasm/cache");
    let bytes = std::fs::read(format!("{dir}/{label}.wasm"))
        .unwrap_or_else(|err| panic!("{label}: {err} (run the record_wasm example)"));
    analyze(&bytes).unwrap()
}

#[test]
#[ignore = "needs fixtures/wasm/cache: cargo run -p lever-wasm --example record_wasm"]
fn spec_function_names_match_stellar_cli() {
    // fixtures/wasm/interface/*.txt: `stellar contract info interface` (CLI 30.0.1), names only
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/wasm/interface");
    for label in LABELS {
        let expected: Vec<String> = std::fs::read_to_string(format!("{dir}/{label}.txt"))
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();
        let mut got: Vec<String> = cached(label)
            .functions()
            .unwrap()
            .into_iter()
            .map(|f| f.name)
            .collect();
        got.sort();
        assert_eq!(got, expected, "{label}");
    }
}

#[test]
#[ignore = "needs fixtures/wasm/cache: cargo run -p lever-wasm --example record_wasm"]
fn aggregator_candidate_admin_functions() {
    use lever_wasm::Category::*;
    let mut got: Vec<(String, lever_wasm::Category)> = cached("soroswap-aggregator-v3")
        .privileged()
        .unwrap()
        .into_iter()
        .map(|(f, c)| (f.name, c))
        .collect();
    got.sort();
    let want = [
        ("accept_admin", ChangeControl),
        ("pause", Pause),
        ("set_fees", SetParameters),
        ("set_routers", SetParameters),
        ("set_treasury", SetParameters),
        ("sweep", MoveFunds),
        ("transfer_admin", ChangeControl),
        ("unpause", Pause),
        ("upgrade", ReplaceCode),
    ];
    let want: Vec<(String, lever_wasm::Category)> =
        want.iter().map(|(n, c)| (n.to_string(), *c)).collect();
    assert_eq!(got, want);
}

#[test]
#[ignore = "needs fixtures/wasm/cache: cargo run -p lever-wasm --example record_wasm"]
fn upgrade_named_functions_only_replace_code_where_the_wasm_can() {
    for label in LABELS {
        let f = cached(label);
        let replaces = f
            .privileged()
            .unwrap()
            .iter()
            .any(|(_, c)| *c == lever_wasm::Category::ReplaceCode);
        assert!(!replaces || f.can_replace_own_code(), "{label}");
    }
}
