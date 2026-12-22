//! Account control for real mainnet admin accounts, replayed from Horizon responses recorded from 20 to 22 Dec 2026.

use lever_graph::{account, Control};
use lever_rpc::{FixtureTransport, Horizon};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/rpc");
const HORIZON: &str = "https://horizon.stellar.org";

fn control_of(id: &str) -> lever_graph::AccountControl {
    let t = FixtureTransport::replay(DIR);
    let acc = Horizon::new(HORIZON, &t)
        .account(id)
        .unwrap()
        .expect("account exists");
    account::control(&acc)
}

#[test]
fn soroswap_aggregator_admin_is_one_key() {
    let c = control_of("GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER");
    assert_eq!(
        c.contract_calls,
        Control::Keys {
            needed: 1,
            of: 1,
            threshold: 0
        }
    );
    assert_eq!(
        c.rewire,
        Control::Keys {
            needed: 1,
            of: 1,
            threshold: 0
        }
    );
}

#[test]
fn blend_fixed_pool_admin_cannot_sign_at_all() {
    let c = control_of("GAX2VVWVHU5YQY5J3NJBXKHI3FFKZN54BE6GRJCWSIKSBZTQWJJNJMPC");
    assert_eq!(c.contract_calls, Control::Locked);
    assert_eq!(c.rewire, Control::Locked);
}

#[test]
fn aquarius_admin_is_two_of_three() {
    let c = control_of("GAV5FBMKD2ZF4X2MGWDNQYUP7KFL7MRM6HZBY7HKQLB4BRHSCCX5J6VS");
    assert_eq!(
        c.contract_calls,
        Control::Keys {
            needed: 2,
            of: 3,
            threshold: 2
        }
    );
    assert!(c.other_signers.is_empty());
}
