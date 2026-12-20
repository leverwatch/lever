//! Who actually holds an address that has power over a contract.
//!
//! A G address resolves to its keys. A C address resolves to what kind of
//! contract it is (a custom account, a timelock, governance, or something we
//! cannot place) and, for the kinds that exist to hold power for others,
//! to the accounts stored inside it, down to a fixed depth.

use std::collections::BTreeSet;

use lever_rpc::{Horizon, Rpc, Transport};
use lever_wasm::WasmFacts;

use crate::account::{self, AccountControl};
use crate::{fetch_instance, Address, Error, Executable};

/// Fetches contract code by Wasm hash. Kept separate so tests and the offline
/// demo can serve code from a local cache instead of the network.
pub trait CodeSource {
    fn wasm(&self, hash_hex: &str) -> Result<Vec<u8>, Error>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContractKind {
    /// Exports `__check_auth`: a smart account or multisig contract.
    CustomAccount,
    /// Has schedule or queue plus execute entry points.
    TimelockLike,
    /// Has propose and vote entry points.
    GovernanceLike,
    /// Built-in Stellar Asset Contract.
    StellarAsset,
    /// None of the above; its role cannot be read from the code.
    Unknown,
}

impl ContractKind {
    /// Kinds that hold power on behalf of other addresses, so we follow them.
    pub fn holds_for_others(self) -> bool {
        matches!(
            self,
            Self::CustomAccount | Self::TimelockLike | Self::GovernanceLike
        )
    }
}

pub fn kind_of(facts: &WasmFacts) -> ContractKind {
    let names: Vec<String> = facts
        .exports
        .iter()
        .map(|e| e.to_ascii_lowercase())
        .collect();
    let any = |words: &[&str]| names.iter().any(|n| words.iter().any(|w| n.contains(w)));
    // governance often has queue and execute too, so check it before timelocks
    if names.iter().any(|n| n == "__check_auth") {
        ContractKind::CustomAccount
    } else if any(&["propose"]) && any(&["vote"]) {
        ContractKind::GovernanceLike
    } else if any(&["schedule", "queue"]) && any(&["execute"]) {
        ContractKind::TimelockLike
    } else {
        ContractKind::Unknown
    }
}

#[derive(Debug, Clone)]
pub enum Holder {
    Account(AccountControl),
    /// The account does not exist: nobody can sign for it.
    MissingAccount(String),
    Contract {
        address: String,
        kind: ContractKind,
        executable: Executable,
        can_replace_own_code: Option<bool>,
        /// Accounts and contracts stored inside a contract that holds power for others.
        inner: Vec<(String, Holder)>,
        /// Stopped here because of the depth limit or a cycle.
        truncated: bool,
    },
    /// Muxed accounts and the like; shown, not followed.
    Other(String),
    /// Could not be read (not on this network, archived, or the RPC failed).
    /// Kept in the graph so a gap is visible instead of silently dropped.
    Unresolved {
        address: String,
        reason: String,
    },
}

pub struct Resolver<'a, T, C> {
    pub rpc: &'a Rpc<T>,
    pub horizon: &'a Horizon<T>,
    pub code: &'a C,
    pub max_depth: usize,
}

impl<T: Transport, C: CodeSource> Resolver<'_, T, C> {
    pub fn resolve(&self, address: &Address) -> Result<Holder, Error> {
        self.walk(address, 0, &mut BTreeSet::new())
    }

    fn walk(
        &self,
        address: &Address,
        depth: usize,
        seen: &mut BTreeSet<String>,
    ) -> Result<Holder, Error> {
        match address {
            Address::Account(id) => Ok(match self.horizon.account(id)? {
                Some(acc) => Holder::Account(account::control(&acc)),
                None => Holder::MissingAccount(id.clone()),
            }),
            Address::Other(s) => Ok(Holder::Other(s.clone())),
            Address::Contract(id) => {
                let first_visit = seen.insert(id.clone());
                let instance = fetch_instance(self.rpc, id)?;
                let (kind, can_replace) = match &instance.executable {
                    Executable::Wasm { hash } => {
                        let facts = lever_wasm::analyze(&self.code.wasm(hash)?)
                            .map_err(|e| Error::Unexpected(format!("{id}: {e}")))?;
                        (kind_of(&facts), Some(facts.can_replace_own_code()))
                    }
                    Executable::StellarAsset => (ContractKind::StellarAsset, Some(false)),
                    Executable::ExternalRef { .. } => (ContractKind::Unknown, None),
                };
                let follow = kind.holds_for_others() && first_visit && depth < self.max_depth;
                let mut inner = Vec::new();
                if follow {
                    for (path, a) in instance.addresses() {
                        if matches!(a, Address::Account(_) | Address::Contract(_)) {
                            let h = self.walk(a, depth + 1, seen).unwrap_or_else(|e| {
                                Holder::Unresolved {
                                    address: a.to_string(),
                                    reason: e.to_string(),
                                }
                            });
                            inner.push((path.to_string(), h));
                        }
                    }
                }
                Ok(Holder::Contract {
                    address: id.clone(),
                    kind,
                    executable: instance.executable,
                    can_replace_own_code: can_replace,
                    inner,
                    truncated: kind.holds_for_others() && !follow,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(exports: &[&str]) -> WasmFacts {
        let funcs: String = exports
            .iter()
            .map(|e| format!(r#"(func (export "{e}"))"#))
            .collect();
        lever_wasm::analyze(&wat::parse_str(format!("(module {funcs})")).unwrap()).unwrap()
    }

    #[test]
    fn check_auth_means_custom_account() {
        assert_eq!(
            kind_of(&facts(&["__check_auth", "add_signer"])),
            ContractKind::CustomAccount
        );
    }

    #[test]
    fn schedule_and_execute_mean_timelock() {
        assert_eq!(
            kind_of(&facts(&["schedule", "execute", "cancel"])),
            ContractKind::TimelockLike
        );
        assert_eq!(
            kind_of(&facts(&["queue_op", "execute_op"])),
            ContractKind::TimelockLike
        );
    }

    #[test]
    fn propose_and_vote_mean_governance() {
        assert_eq!(
            kind_of(&facts(&["propose", "vote", "queue", "execute"])),
            ContractKind::GovernanceLike
        );
    }

    #[test]
    fn ordinary_contracts_are_unknown() {
        assert_eq!(
            kind_of(&facts(&["swap", "deposit", "execute"])),
            ContractKind::Unknown
        );
    }
}
