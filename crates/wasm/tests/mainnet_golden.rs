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
