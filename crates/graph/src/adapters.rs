//! Protocol knowledge the code alone cannot give: who may call which function,
//! built-in delays, and holdings kept outside instance storage.
//!
//! Every statement here names where it was checked. Adapters only add or
//! sharpen facts; they never remove a role or an asset power.

use lever_rpc::Transport;
use stellar_xdr::{ScSymbol, ScVal, ScVec};

use crate::holder::{CodeSource, Resolver};
use crate::instance::read_persistent;
use crate::report::{ContractReport, Dependency, Note};
use crate::{Address, Instance, LeafValue};

pub(crate) fn enrich<T: Transport, C: CodeSource>(
    r: &Resolver<'_, T, C>,
    instance: &Instance,
    rep: &mut ContractReport,
) {
    let has = |n: &str| rep.admin_functions.iter().any(|f| f.name == n);
    if has("queue_set_reserve") && has("set_emissions_config") && has("set_status") {
        blend_pool(r, instance, rep);
    }
}

const BLEND_SOURCE: &str = "blend-contracts-v2 pool/src/contract.rs (require_auth per function)";
const BLEND_DOCS: &str =
    "https://docs.blend.capital/tech-docs/core-contracts/lending-pool/pool-management";

fn sym(s: &str) -> ScVal {
    ScVal::Symbol(ScSymbol(s.try_into().expect("short symbol")))
}

fn blend_status(code: &str) -> Option<&'static str> {
    Some(match code {
        "0" => "Admin Active: functioning normally",
        "1" => "Active: functioning normally",
        "2" => "Admin On Ice: borrowing disabled",
        "3" => "On Ice: borrowing disabled",
        "4" => "Admin Frozen: borrowing and deposits disabled",
        "5" => "Frozen: borrowing and deposits disabled",
        "6" => "Setup: borrowing and deposits disabled",
        _ => return None,
    })
}

fn blend_pool<T: Transport, C: CodeSource>(
    r: &Resolver<'_, T, C>,
    instance: &Instance,
    rep: &mut ContractReport,
) {
    rep.protocol = Some("Blend v2 lending pool".into());
    for f in &mut rep.admin_functions {
        let who = match f.name.as_str() {
            "propose_admin"
            | "update_pool"
            | "queue_set_reserve"
            | "cancel_set_reserve"
            | "set_status"
            | "set_emissions_config" => "the pool Admin",
            "accept_admin" => "the proposed admin, after propose_admin",
            "update_status" => "anyone: it sets the status from the backstop's health",
            "set_reserve" => "anyone, once a change the Admin queued is unlocked (7 days)",
            _ => continue,
        };
        f.who = format!("{who} ({BLEND_SOURCE})");
    }
    rep.delays.push(Note {
        text: "Reserve changes (new assets, risk and rate parameters) wait 7 days between queue_set_reserve and set_reserve, and the Admin can cancel them meanwhile.".into(),
        source: BLEND_DOCS.into(),
    });
    rep.notes.push(Note {
        text: "The oracle is fixed when the pool is created; the Admin cannot change it.".into(),
        source: "https://docs.blend.capital/pool-creators/selecting-an-oracle".into(),
    });
    if let Some(LeafValue::Int(code)) = instance.get("Config.status") {
        if let Some(label) = blend_status(code) {
            rep.notes.push(Note {
                text: format!("Pool status {code}, {label}."),
                source: BLEND_DOCS.into(),
            });
        }
    }

    // reserves live in persistent storage under ResList, not in the instance
    let pool = instance.contract.as_str();
    let reserves = match read_persistent(r.rpc, pool, sym("ResList"), "ResList") {
        Ok(Some(leaves)) => leaves,
        Ok(None) => return,
        Err(e) => {
            rep.limits
                .push(format!("Could not read the Blend reserve list: {e}"));
            rep.asset_powers.push(crate::report::AssetPower::unread(
                "ResList",
                pool,
                e.to_string(),
            ));
            return;
        }
    };
    for leaf in reserves {
        let LeafValue::Address(Address::Contract(token)) = &leaf.value else {
            continue;
        };
        rep.dependencies.push(Dependency {
            path: leaf.path.clone(),
            address: token.clone(),
        });
        match r.asset_power(&leaf.path, token, &instance.contract) {
            Ok(Some(p)) => rep.asset_powers.push(p),
            Ok(None) => {}
            Err(e) => {
                rep.limits
                    .push(format!("Could not read reserve {token}: {e}"));
                rep.asset_powers.push(crate::report::AssetPower::unread(
                    &leaf.path,
                    token,
                    e.to_string(),
                ));
            }
        }
        let key = ScVal::Vec(Some(ScVec(
            vec![
                sym("ResInit"),
                ScVal::Address(stellar_xdr::ScAddress::Contract(
                    lever_rpc::keys::contract_id(token).expect("token id from the ledger"),
                )),
            ]
            .try_into()
            .expect("two items"),
        )));
        match read_persistent(r.rpc, pool, key, "ResInit") {
            Ok(Some(leaves)) => {
                let unlock = leaves
                    .iter()
                    .find(|l| l.path.ends_with("unlock_time"))
                    .map(|l| format!("{:?}", l.value))
                    .unwrap_or_else(|| "unknown".into());
                rep.delays.push(Note {
                    text: format!(
                        "A queued reserve change for {token} is waiting (unlock_time {unlock})."
                    ),
                    source: format!("persistent entry ResInit({token}) of {pool}"),
                });
            }
            Ok(None) => {}
            Err(e) => rep
                .limits
                .push(format!("Could not read queued changes for {token}: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_status_labels_follow_the_docs() {
        assert_eq!(blend_status("3"), Some("On Ice: borrowing disabled"));
        assert_eq!(
            blend_status("6"),
            Some("Setup: borrowing and deposits disabled")
        );
        assert_eq!(blend_status("7"), None);
    }
}
