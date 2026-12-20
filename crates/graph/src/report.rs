//! One contract's power map as a versioned, serializable report.
//!
//! Every statement in a report points at where it came from: a ledger entry,
//! an import in the contract's Wasm, or an account as Horizon returned it.

use serde::Serialize;

use lever_rpc::{keys, Transport};
use lever_wasm::{Category, WasmFacts};
use stellar_xdr::{Limits, WriteXdr};

use crate::account::{AccountControl, Control};
use crate::holder::{CodeSource, ContractKind, Holder, Resolver};
use crate::{fetch_instance, Address, Error, Executable, LeafValue};

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Serialize)]
pub struct ContractReport {
    pub schema: u32,
    pub network: String,
    pub contract: String,
    pub code: Code,
    pub roles: Vec<Role>,
    pub switches: Vec<Switch>,
    pub dependencies: Vec<Dependency>,
    pub admin_functions: Vec<AdminFunction>,
    pub evidence: Vec<Evidence>,
    pub limits: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Code {
    Wasm {
        hash: String,
        can_replace_own_code: bool,
        replace_via: Vec<&'static str>,
        deploys_contracts: bool,
    },
    StellarAsset,
    /// Protocol 28: code is whatever `owner` stores under `tag`, so the owner
    /// can change it for every contract that points there.
    ExternalRef {
        owner: String,
        tag: String,
    },
}

#[derive(Debug, Serialize)]
pub struct Role {
    /// Storage path the address was found at, e.g. `Config.admin`.
    pub path: String,
    pub address: String,
    pub held_by: HeldBy,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HeldBy {
    Keys {
        needed: usize,
        of: usize,
        threshold: u8,
        rewire_needed: Option<usize>,
        other_signers: Vec<String>,
    },
    Locked {
        rewire_needed: Option<usize>,
    },
    MissingAccount,
    Contract {
        contract_kind: ContractKind,
        can_replace_own_code: Option<bool>,
        inner: Vec<Role>,
        truncated: bool,
    },
    Unresolved {
        reason: String,
    },
    Other,
}

#[derive(Debug, Serialize)]
pub struct Switch {
    pub path: String,
    pub value: String,
}

#[derive(Debug, Serialize)]
pub struct Dependency {
    pub path: String,
    pub address: String,
}

#[derive(Debug, Serialize)]
pub struct AdminFunction {
    pub name: String,
    pub signature: String,
    pub category: Category,
    pub meaning: &'static str,
}

#[derive(Debug, Serialize)]
pub struct Evidence {
    pub claim: String,
    pub source: String,
}

const ROLE_WORDS: &[&str] = &[
    "admin",
    "owner",
    "manager",
    "operator",
    "controller",
    "guardian",
    "governor",
    "keeper",
    "council",
    "emergency",
    "pause",
    "setter",
    "authority",
    "privileged",
    "signer",
    "role",
];
const SWITCH_WORDS: &[&str] = &[
    "pause",
    "emergency",
    "frozen",
    "freeze",
    "status",
    "deadline",
    "enabled",
];

fn last_segment(path: &str) -> String {
    path.rsplit(['.', '['])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase()
}

fn is_role(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    ROLE_WORDS.iter().any(|w| p.contains(w))
}

impl From<&AccountControl> for HeldBy {
    fn from(c: &AccountControl) -> Self {
        let rewire_needed = match c.rewire {
            Control::Keys { needed, .. } => Some(needed),
            Control::Locked => None,
        };
        match c.contract_calls {
            Control::Keys {
                needed,
                of,
                threshold,
            } => HeldBy::Keys {
                needed,
                of,
                threshold,
                rewire_needed,
                other_signers: c.other_signers.clone(),
            },
            Control::Locked => HeldBy::Locked { rewire_needed },
        }
    }
}

fn held_by(h: &Holder) -> HeldBy {
    match h {
        Holder::Account(c) => c.into(),
        Holder::MissingAccount(_) => HeldBy::MissingAccount,
        Holder::Contract {
            kind,
            can_replace_own_code,
            inner,
            truncated,
            ..
        } => HeldBy::Contract {
            contract_kind: *kind,
            can_replace_own_code: *can_replace_own_code,
            inner: inner
                .iter()
                .map(|(path, h)| Role {
                    path: path.clone(),
                    address: holder_address(h),
                    held_by: held_by(h),
                })
                .collect(),
            truncated: *truncated,
        },
        Holder::Unresolved { reason, .. } => HeldBy::Unresolved {
            reason: reason.clone(),
        },
        Holder::Other(_) => HeldBy::Other,
    }
}

fn holder_address(h: &Holder) -> String {
    match h {
        Holder::Account(c) => c.account.clone(),
        Holder::MissingAccount(a) | Holder::Other(a) => a.clone(),
        Holder::Contract { address, .. } | Holder::Unresolved { address, .. } => address.clone(),
    }
}

impl<T: Transport, C: CodeSource> Resolver<'_, T, C> {
    pub fn report(&self, network: &str, contract: &str) -> Result<ContractReport, Error> {
        let instance = fetch_instance(self.rpc, contract)?;
        let instance_key = keys::contract_instance(&keys::contract_id(contract)?)
            .to_xdr_base64(Limits::none())
            .map_err(|e| Error::Unexpected(e.to_string()))?;
        let mut evidence = vec![Evidence {
            claim: format!(
                "instance storage as of ledger entry last modified at ledger {}",
                instance.last_modified_ledger
            ),
            source: format!("getLedgerEntries key {instance_key} via {}", self.rpc.url()),
        }];
        let mut limits = vec![
            "Admin functions are candidates by name and signature; the spec does not say whose authorization each one checks.".to_string(),
            "Roles are storage addresses under role-like names; a role stored under an unusual name is listed as a dependency.".to_string(),
        ];

        let mut admin_functions = Vec::new();
        let mut roles = Vec::new();
        let code = match &instance.executable {
            Executable::Wasm { hash } => {
                let facts: WasmFacts = lever_wasm::analyze(&self.code.wasm(hash)?)
                    .map_err(|e| Error::Unexpected(format!("{contract}: {e}")))?;
                let replace_via: Vec<&'static str> = facts
                    .host_fns
                    .iter()
                    .filter(|f| f.power == Some(lever_wasm::Power::ReplaceOwnCode))
                    .map(|f| f.name)
                    .collect();
                evidence.push(Evidence {
                    claim: if replace_via.is_empty() {
                        "the Wasm imports no host function that replaces the contract's code".into()
                    } else {
                        format!("the Wasm imports {}", replace_via.join(" and "))
                    },
                    source: format!("import section of Wasm {hash}"),
                });
                for (f, category) in facts
                    .privileged()
                    .map_err(|e| Error::Unexpected(e.to_string()))?
                {
                    let args: Vec<String> = f
                        .inputs
                        .iter()
                        .map(|i| format!("{}: {}", i.name, i.ty))
                        .collect();
                    admin_functions.push(AdminFunction {
                        signature: format!("{}({})", f.name, args.join(", ")),
                        name: f.name,
                        category,
                        meaning: category.label(),
                    });
                }
                Code::Wasm {
                    hash: hash.clone(),
                    can_replace_own_code: facts.can_replace_own_code(),
                    replace_via,
                    deploys_contracts: facts.has(lever_wasm::Power::DeployContracts),
                }
            }
            Executable::StellarAsset => {
                limits.push(
                    "Stellar Asset Contract: its powers come from the issuer account's flags."
                        .into(),
                );
                Code::StellarAsset
            }
            Executable::ExternalRef { owner, tag } => {
                let h = self.resolve(owner).unwrap_or_else(|e| Holder::Unresolved {
                    address: owner.to_string(),
                    reason: e.to_string(),
                });
                roles.push(Role {
                    path: "executable_owner".into(),
                    address: owner.to_string(),
                    held_by: held_by(&h),
                });
                Code::ExternalRef {
                    owner: owner.to_string(),
                    tag: tag.clone(),
                }
            }
        };

        let mut dependencies = Vec::new();
        for (path, address) in instance.addresses() {
            if is_role(path) {
                let h = self
                    .resolve(address)
                    .unwrap_or_else(|e| Holder::Unresolved {
                        address: address.to_string(),
                        reason: e.to_string(),
                    });
                if let Holder::Account(c) = &h {
                    evidence.push(Evidence {
                        claim: format!("signers and thresholds of {}", c.account),
                        source: format!(
                            "{}/accounts/{} (last modified at ledger {})",
                            self.horizon.url(),
                            c.account,
                            c.last_modified_ledger
                        ),
                    });
                }
                roles.push(Role {
                    path: path.into(),
                    address: address.to_string(),
                    held_by: held_by(&h),
                });
            } else if !matches!(address, Address::Other(_)) {
                dependencies.push(Dependency {
                    path: path.into(),
                    address: address.to_string(),
                });
            }
        }

        let switches = instance
            .leaves
            .iter()
            .filter(|l| {
                SWITCH_WORDS
                    .iter()
                    .any(|w| last_segment(&l.path).contains(w))
            })
            .filter_map(|l| {
                let value = match &l.value {
                    LeafValue::Bool(b) => b.to_string(),
                    LeafValue::Int(n) => n.clone(),
                    _ => return None,
                };
                Some(Switch {
                    path: l.path.clone(),
                    value,
                })
            })
            .collect();

        Ok(ContractReport {
            schema: SCHEMA_VERSION,
            network: network.into(),
            contract: contract.into(),
            code,
            roles,
            switches,
            dependencies,
            admin_functions,
            evidence,
            limits,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_paths() {
        for p in [
            "Admin",
            "Config.admin",
            "EmPauseAdmins[0]",
            "OperationsAdmin",
            "Controller",
            "Role(keeper)",
        ] {
            assert!(is_role(p), "{p}");
        }
        for p in [
            "Config.aqua_router",
            "BLNDTkn",
            "Config.oracle",
            "Config.treasury",
        ] {
            assert!(!is_role(p), "{p}");
        }
    }

    #[test]
    fn switch_names_use_the_last_segment() {
        assert_eq!(last_segment("Config.paused"), "paused");
        assert_eq!(last_segment("EmergencyMode"), "emergencymode");
    }
}
