//! Which exported functions look privileged, judged by name and signature.
//!
//! This is a candidate list, not proof: the spec says what a function takes,
//! not whose authorization it checks. Callers show it as "functions that look
//! like admin actions" and pair it with who actually holds the admin address.

use crate::spec::Function;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// Swaps this contract's own code.
    ReplaceCode,
    /// Changes the code used for contracts this one deploys.
    SetDeployCode,
    /// Hands admin or another role to a different address.
    ChangeControl,
    /// Stops or restricts normal use.
    Pause,
    /// Moves funds out under an admin path (rescue, sweep, fee withdrawal, clawback).
    MoveFunds,
    /// Changes settings such as fees, routers, oracles or pool lists.
    SetParameters,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Category::ReplaceCode => "replaces this contract's code",
            Category::SetDeployCode => "changes code for contracts it deploys",
            Category::ChangeControl => "changes who holds control",
            Category::Pause => "pauses or restricts use",
            Category::MoveFunds => "moves funds out",
            Category::SetParameters => "changes settings",
        }
    }
}

const ROLES: &[&str] = &[
    "admin",
    "owner",
    "manager",
    "operator",
    "governor",
    "guardian",
    "role",
    "council",
    "keeper",
    "controller",
    "privileged",
    "authority",
    "setter",
];
const PAUSE: &[&str] = &[
    "pause",
    "freeze",
    "shutdown",
    "halt",
    "emergency_mode",
    "kill",
    "set_status",
];
const FUNDS: &[&str] = &[
    "rescue",
    "sweep",
    "skim",
    "recover",
    "drain",
    "emergency_withdraw",
    "withdraw_fee",
    "collect_fee",
    "claim_fee",
    "withdraw_protocol",
    "claim_protocol",
    "collect_protocol",
    "clawback",
];
const SETTERS: &[&str] = &["set_", "update_", "config_", "configure"];
/// `add_liquidity` or `add_reward` are user calls; adding or removing counts as
/// changing settings only when the function names who is calling.
const LIST_EDITS: &[&str] = &["add_", "remove_"];
const CALLER_ARGS: &[&str] = &["admin", "owner", "manager", "operator", "caller", "user"];

fn has_any(name: &str, words: &[&str]) -> bool {
    words.iter().any(|w| name.contains(w))
}

/// `can_replace_code` comes from the Wasm imports; an "upgrade" function in a
/// contract that cannot replace its own code must be changing something else.
pub fn classify(f: &Function, can_replace_code: bool) -> Option<Category> {
    let n = f.name.to_ascii_lowercase();
    if n.starts_with("get_") || n.starts_with("is_") || n.starts_with("query") {
        return None;
    }
    // an allowlist of code hashes (add_allowed_hash) changes who may use the contract, not its code
    if n.contains("allowed_hash") {
        return if has_any(&n, SETTERS) || has_any(&n, LIST_EDITS) {
            Some(Category::SetParameters)
        } else {
            None
        };
    }
    let code_like = n.contains("upgrade")
        || n.contains("_code")
        || n.contains("wasm")
        || n.contains("_hash")
        || n.contains("executable")
        // Reflector's and others' name for it: update_contract(wasm_hash)
        || (n == "update_contract" && f.takes("BytesN<32>"));
    if code_like && f.inputs.is_empty() && !n.contains("upgrade") {
        // vault_wasm_hash() and the like are reads
        return None;
    }
    if code_like {
        let names_this_contract =
            n.contains("upgrade") || n.contains("update_current") || n == "update_contract";
        if can_replace_code && names_this_contract {
            return Some(Category::ReplaceCode);
        }
        if f.takes("BytesN<32>") || n.contains("wasm") || n.contains("_hash") {
            return Some(Category::SetDeployCode);
        }
    }
    if has_any(&n, ROLES)
        && (has_any(&n, SETTERS)
            || has_any(
                &n,
                &[
                    "transfer", "accept", "propose", "commit", "apply", "revert", "renounce",
                    "revoke", "grant",
                ],
            ))
    {
        return Some(Category::ChangeControl);
    }
    if has_any(&n, PAUSE) {
        return Some(Category::Pause);
    }
    if has_any(&n, FUNDS) {
        return Some(Category::MoveFunds);
    }
    if has_any(&n, SETTERS) {
        return Some(Category::SetParameters);
    }
    let names_caller = f.inputs.iter().any(|i| {
        let a = i.name.to_ascii_lowercase();
        i.ty == "Address" && !a.starts_with("new") && has_any(&a, CALLER_ARGS)
    });
    if has_any(&n, LIST_EDITS) && names_caller {
        return Some(Category::SetParameters);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::Input;

    fn f(name: &str, inputs: &[(&str, &str)]) -> Function {
        Function {
            name: name.into(),
            inputs: inputs
                .iter()
                .map(|(n, t)| Input {
                    name: (*n).into(),
                    ty: (*t).into(),
                })
                .collect(),
            doc: String::new(),
        }
    }

    #[test]
    fn upgrade_is_code_replacement_only_when_the_wasm_allows_it() {
        let up = f("upgrade", &[("wasm_hash", "BytesN<32>")]);
        assert_eq!(classify(&up, true), Some(Category::ReplaceCode));
        assert_eq!(classify(&up, false), Some(Category::SetDeployCode));
    }

    #[test]
    fn update_contract_with_a_hash_replaces_code() {
        let u = f("update_contract", &[("wasm_hash", "BytesN<32>")]);
        assert_eq!(classify(&u, true), Some(Category::ReplaceCode));
        let other = f("update_contract", &[("owner", "Address")]);
        assert_eq!(classify(&other, true), Some(Category::SetParameters));
    }

    #[test]
    fn claiming_protocol_fees_moves_funds() {
        let c = f(
            "claim_protocol_fees",
            &[("token", "Address"), ("to", "Address")],
        );
        assert_eq!(classify(&c, true), Some(Category::MoveFunds));
    }

    #[test]
    fn an_allowlist_of_hashes_is_a_setting() {
        let add = f("add_allowed_hash", &[("hash", "BytesN<32>")]);
        assert_eq!(classify(&add, true), Some(Category::SetParameters));
        assert_eq!(
            classify(&f("is_allowed_hash", &[("hash", "BytesN<32>")]), true),
            None
        );
    }

    #[test]
    fn setting_code_for_other_contracts_is_a_code_change() {
        let set = f("set_vault_code", &[("new_code", "BytesN<32>")]);
        assert_eq!(classify(&set, true), Some(Category::SetDeployCode));
        assert_eq!(classify(&f("vault_code", &[]), true), None);
    }

    #[test]
    fn user_list_edits_are_not_admin_actions() {
        let liq = f(
            "add_liquidity",
            &[("token_a", "Address"), ("to", "Address")],
        );
        assert_eq!(classify(&liq, false), None);
        assert_eq!(
            classify(&f("remove_reward", &[("to_remove", "Address")]), false),
            None
        );
        let pool = f(
            "remove_pool",
            &[("user", "Address"), ("pool_index", "BytesN<32>")],
        );
        assert_eq!(classify(&pool, false), Some(Category::SetParameters));
    }

    #[test]
    fn code_hash_getters_are_reads() {
        assert_eq!(classify(&f("vault_wasm_hash", &[]), false), None);
    }

    #[test]
    fn factory_hash_setters_change_deploy_code() {
        assert_eq!(
            classify(&f("set_pool_hash", &[("h", "BytesN<32>")]), false),
            Some(Category::SetDeployCode)
        );
    }

    #[test]
    fn role_transfers_are_control_changes() {
        for n in [
            "transfer_admin",
            "accept_admin",
            "set_admin",
            "commit_transfer_ownership",
            "set_privileged_addrs",
            "set_fee_to_setter",
        ] {
            assert_eq!(
                classify(&f(n, &[("a", "Address")]), false),
                Some(Category::ChangeControl),
                "{n}"
            );
        }
    }

    #[test]
    fn pauses_and_fund_moves() {
        assert_eq!(classify(&f("pause", &[]), false), Some(Category::Pause));
        assert_eq!(
            classify(&f("set_emergency_mode", &[("v", "bool")]), false),
            Some(Category::Pause)
        );
        assert_eq!(
            classify(&f("rescue_tokens", &[]), false),
            Some(Category::MoveFunds)
        );
    }

    #[test]
    fn plain_user_functions_and_reads_are_not_flagged() {
        for n in [
            "swap",
            "deposit",
            "withdraw",
            "get_admin",
            "balance",
            "claim",
            "config",
            "init_standard_pool",
        ] {
            assert_eq!(classify(&f(n, &[]), true), None, "{n}");
        }
    }

    #[test]
    fn each_kind_of_power_is_described_in_its_own_words() {
        let labels = [
            Category::ReplaceCode,
            Category::SetDeployCode,
            Category::ChangeControl,
            Category::Pause,
            Category::MoveFunds,
            Category::SetParameters,
        ]
        .map(Category::label);
        for (i, label) in labels.iter().enumerate() {
            assert!(!label.is_empty());
            assert!(!labels[..i].contains(label), "{label}");
        }
    }
}
