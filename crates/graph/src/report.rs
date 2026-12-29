//! One contract's power map as a versioned, serializable report.
//!
//! Every statement in a report points at where it came from: a ledger entry,
//! an import in the contract's Wasm, or an account as Horizon returned it.

use serde::Serialize;

use lever_rpc::{keys, Transport};
use lever_wasm::{Category, WasmFacts};
use stellar_xdr::{Limits, WriteXdr};

use crate::account::{AccountControl, Control};
use crate::assets::{self, Balance};
use crate::freeze::FreezeView;
use crate::holder::{CodeSource, ContractKind, Holder, Resolver};
use crate::{fetch_instance, Address, Error, Executable, Instance, LeafValue};

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Serialize)]
pub struct ContractReport {
    pub schema: u32,
    pub network: String,
    pub contract: String,
    /// Set when a protocol adapter recognised the contract.
    pub protocol: Option<String>,
    pub code: Code,
    pub roles: Vec<Role>,
    pub switches: Vec<Switch>,
    pub dependencies: Vec<Dependency>,
    pub admin_functions: Vec<AdminFunction>,
    /// Issuer and asset-contract powers over tokens this contract depends on.
    pub asset_powers: Vec<AssetPower>,
    pub network_freeze: FreezeView,
    /// Delays between an admin action and its effect.
    pub delays: Vec<Note>,
    pub notes: Vec<Note>,
    /// New code already scheduled, waiting for its deadline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_upgrade: Option<crate::pending::PendingUpgrade>,
    /// Whether the wait before an upgrade can be skipped, tried in simulation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait_skip: Option<crate::skip::SkipTest>,
    pub evidence: Vec<Evidence>,
    pub limits: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct AssetPower {
    pub path: String,
    pub token: String,
    pub asset: String,
    pub issuer: Option<String>,
    pub issuer_held_by: Option<HeldBy>,
    /// Issuer has AUTH_REVOCABLE: the SAC admin can deauthorize, freezing a holder's balance.
    pub can_freeze_balance: bool,
    /// This contract's own balance entry carries the clawback flag.
    pub can_claw_back_balance: bool,
    pub sac_admin: Option<String>,
    pub sac_admin_held_by: Option<HeldBy>,
    /// This contract's balance entry, if it has one.
    pub balance: Option<Balance>,
    pub note: Option<String>,
    /// Set when the asset could not be read: the other fields then say nothing.
    pub unresolved: Option<String>,
}

impl AssetPower {
    /// A dependency or reserve that could not be read stays in the report as a gap.
    pub fn unread(path: &str, token: &str, reason: String) -> Self {
        AssetPower {
            path: path.into(),
            token: token.into(),
            asset: "not read".into(),
            issuer: None,
            issuer_held_by: None,
            can_freeze_balance: false,
            can_claw_back_balance: false,
            sac_admin: None,
            sac_admin_held_by: None,
            balance: None,
            note: None,
            unresolved: Some(reason),
        }
    }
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
    /// A role waiting to be accepted or applied (`FutureAdmin`, `PendingOwner`):
    /// listed, but it holds no power yet.
    pub pending: bool,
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
        functions: Vec<String>,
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
    /// Who can call it. Without a protocol adapter or a successful simulation this is not known.
    pub who: String,
    /// What simulateTransaction said when the call was tried against current state.
    pub simulation: Option<SimulatedCall>,
}

#[derive(Debug, Serialize)]
pub struct SimulatedCall {
    pub succeeded: bool,
    /// Each address the call needed authorization from, with the role it holds here.
    pub needs_auth_from: Vec<String>,
    pub error: Option<String>,
    pub ledger: u32,
    /// For a function that takes its caller as an argument: every role address
    /// tried as the caller that succeeded. Empty for other functions.
    pub callers: Vec<String>,
    /// For such a function: whether an address holding no role succeeded too.
    pub outsider_succeeded: Option<bool>,
    /// For a first step such as `commit_upgrade`: the wait the simulated call writes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<crate::callers::Wait>,
    /// The simulated call put new code in place there and then, by the network's own event.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub replaced_code: bool,
}

pub const WHO_UNKNOWN: &str = "not known: listed by name and signature";

/// Who can call a function, worded from what the simulations showed and no further.
pub fn who_from_simulation(
    needs: &[String],
    callers: &[String],
    outsider_succeeded: Option<bool>,
    ledger: u32,
) -> String {
    if outsider_succeeded == Some(true) {
        return format!("anyone: the call also succeeded for an address that holds no role (simulated at ledger {ledger})");
    }
    if needs.is_empty() {
        return format!("anyone: the simulated call needed no authorization (ledger {ledger})");
    }
    if callers.len() > 1 {
        return format!(
            "authorization from any one of {} (each simulated at ledger {ledger})",
            callers.join(", ")
        );
    }
    format!(
        "authorization from {} (simulated at ledger {ledger})",
        needs.join(" and ")
    )
}

/// A protocol-specific fact, with where it was checked.
#[derive(Debug, Serialize)]
pub struct Note {
    pub text: String,
    pub source: String,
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
    "govern",
    "keeper",
    "upgrader",
    "dao",
    "multisig",
    "timelock",
    "council",
    "emergency",
    "pause",
    "setter",
    "authority",
    "privileged",
    "signer",
    "role",
];
pub(crate) const SWITCH_WORDS: &[&str] = &[
    "pause",
    "emergency",
    "frozen",
    "freeze",
    "status",
    "deadline",
    "enabled",
];

pub(crate) fn last_segment(path: &str) -> String {
    path.rsplit(['.', '['])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase()
}

pub fn is_pending(path: &str) -> bool {
    let p = last_segment(path);
    ["future", "pending", "proposed", "candidate"]
        .iter()
        .any(|w| p.contains(w))
}

pub fn is_role(path: &str) -> bool {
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
            functions,
            inner,
            truncated,
            ..
        } => HeldBy::Contract {
            contract_kind: *kind,
            can_replace_own_code: *can_replace_own_code,
            functions: functions.clone(),
            inner: inner
                .iter()
                .map(|(path, h)| Role {
                    path: path.clone(),
                    address: holder_address(h),
                    held_by: held_by(h),
                    pending: is_pending(path),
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
    fn resolve_or_gap(&self, a: &Address) -> Holder {
        self.resolve(a).unwrap_or_else(|e| Holder::Unresolved {
            address: a.to_string(),
            reason: e.to_string(),
        })
    }

    /// Role-like addresses stored in an instance, each resolved to who holds it.
    fn roles_in(&self, instance: &Instance) -> Vec<Role> {
        instance
            .addresses()
            .filter(|(path, _)| is_role(path))
            .map(|(path, a)| Role {
                path: path.into(),
                address: a.to_string(),
                held_by: held_by(&self.resolve_or_gap(a)),
                pending: is_pending(path),
            })
            .collect()
    }

    /// Who holds an address, and for a contract admin, the roles stored inside it.
    fn admin_view(&self, a: &Address) -> HeldBy {
        let h = self.resolve_or_gap(a);
        match (&h, a) {
            (
                Holder::Contract {
                    kind,
                    can_replace_own_code,
                    functions,
                    ..
                },
                Address::Contract(id),
            ) if !kind.holds_for_others() => match fetch_instance(self.rpc, id) {
                Ok(inst) => HeldBy::Contract {
                    contract_kind: *kind,
                    can_replace_own_code: *can_replace_own_code,
                    functions: functions.clone(),
                    inner: self.roles_in(&inst),
                    truncated: false,
                },
                Err(e) => HeldBy::Unresolved {
                    reason: e.to_string(),
                },
            },
            _ => held_by(&h),
        }
    }

    pub(crate) fn asset_power(
        &self,
        path: &str,
        token: &str,
        holder: &Address,
    ) -> Result<Option<AssetPower>, Error> {
        let Some(info) = assets::sac_info(self.rpc, path, token, holder)? else {
            return Ok(None);
        };
        let issuer_account = match &info.issuer {
            Some(i) => self.horizon.account(i)?,
            None => None,
        };
        let native = info.asset == "native";
        let can_freeze = issuer_account
            .as_ref()
            .is_some_and(|a| a.flags.auth_revocable);
        Ok(Some(AssetPower {
            path: info.path,
            token: info.token,
            asset: info.asset,
            issuer_held_by: issuer_account
                .as_ref()
                .map(|a| (&crate::account::control(a)).into()),
            issuer: info.issuer,
            can_freeze_balance: can_freeze,
            can_claw_back_balance: info.balance.as_ref().is_some_and(|b| b.clawback),
            sac_admin_held_by: info.sac_admin.as_ref().map(|a| {
                let addr = if a.starts_with('C') {
                    Address::Contract(a.clone())
                } else {
                    Address::Account(a.clone())
                };
                self.admin_view(&addr)
            }),
            note: native.then(|| {
                "Native XLM has no issuer: only a CAP-77 quorum freeze by tier-1 validators can lock it.".to_string()
            }),
            sac_admin: info.sac_admin,
            balance: info.balance,
            unresolved: None,
        }))
    }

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
            "Roles are addresses in instance storage under role-like names (plus what protocol adapters add); a role under an unusual name is listed as a dependency, and one kept in persistent storage does not appear.".to_string(),
        ];

        let mut admin_functions = Vec::new();
        let mut roles = Vec::new();
        let mut privileged_fns: Vec<lever_wasm::Function> = Vec::new();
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
                    privileged_fns.push(f.clone());
                    admin_functions.push(AdminFunction {
                        signature: format!("{}({})", f.name, args.join(", ")),
                        name: f.name,
                        category,
                        meaning: category.label(),
                        who: WHO_UNKNOWN.into(),
                        simulation: None,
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
                    pending: false,
                });
                Code::ExternalRef {
                    owner: owner.to_string(),
                    tag: tag.clone(),
                }
            }
        };

        let mut dependencies = Vec::new();
        let mut asset_powers = Vec::new();
        for (path, address) in instance.addresses() {
            if matches!(address, Address::Other(_)) {
                continue;
            }
            if is_role(path) {
                let h = self.resolve_or_gap(address);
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
                    pending: is_pending(path),
                });
                continue;
            }
            dependencies.push(Dependency {
                path: path.into(),
                address: address.to_string(),
            });
            if let Address::Contract(token) = address {
                match self.asset_power(path, token, &instance.contract) {
                    Ok(Some(p)) => asset_powers.push(p),
                    Ok(None) => {}
                    Err(e) => {
                        limits.push(format!("Could not read dependency {path} ({token}): {e}"));
                        asset_powers.push(AssetPower::unread(path, token, e.to_string()));
                    }
                }
            }
        }

        let role_addresses: Vec<Address> = roles
            .iter()
            .map(|r| {
                if r.address.starts_with('C') {
                    Address::Contract(r.address.clone())
                } else {
                    Address::Account(r.address.clone())
                }
            })
            .collect();
        let network_freeze = match crate::freeze::fetch_freeze(self.rpc) {
            Ok(f) => {
                if let Some(l) = f.last_modified_ledger {
                    evidence.push(Evidence {
                        claim: format!(
                            "CAP-77 frozen keys (config setting 17), last changed at ledger {l}"
                        ),
                        source: format!(
                            "getLedgerEntries config settings 17 and 19 via {}",
                            self.rpc.url()
                        ),
                    });
                }
                f.view(&instance.contract, &role_addresses)
            }
            Err(e) => {
                limits.push(format!("Could not read CAP-77 freeze settings: {e}"));
                FreezeView::unread(e.to_string())
            }
        };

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

        let wasm_hash = match &instance.executable {
            Executable::Wasm { hash } => Some(hash.as_str()),
            _ => None,
        };
        let candidates: Vec<(String, Address)> = roles
            .iter()
            .map(|r| {
                let a = if r.address.starts_with('C') {
                    Address::Contract(r.address.clone())
                } else {
                    Address::Account(r.address.clone())
                };
                (r.path.clone(), a)
            })
            .collect();
        let role_of = |addr: &str| -> String {
            let paths: Vec<&str> = roles
                .iter()
                .filter(|r| r.address == addr)
                .map(|r| r.path.as_str())
                .collect();
            if paths.is_empty() {
                addr.to_string()
            } else {
                format!("{addr} ({})", paths.join(", "))
            }
        };
        let mut first_step: Option<(usize, String)> = None;
        if self.simulate_calls && !privileged_fns.is_empty() {
            let mut sim_ledger = None;
            for (i, (f, out)) in privileged_fns
                .iter()
                .zip(admin_functions.iter_mut())
                .enumerate()
            {
                if self.only_code_functions
                    && !matches!(
                        out.category,
                        Category::ReplaceCode | Category::SetDeployCode
                    )
                {
                    continue;
                }
                match crate::callers::who_can_call(self.rpc, &instance, f, wasm_hash, &candidates) {
                    Ok(Some(r)) => {
                        let c = r.check;
                        sim_ledger = Some(c.ledger);
                        if c.wait.is_some() && out.category == Category::ReplaceCode {
                            first_step = c.needs_auth_from.first().map(|a| (i, a.clone()));
                        }
                        let needs: Vec<String> =
                            c.needs_auth_from.iter().map(|a| role_of(a)).collect();
                        let callers: Vec<String> =
                            r.succeeded_for.iter().map(|a| role_of(a)).collect();
                        if c.succeeded && out.who == WHO_UNKNOWN {
                            out.who = who_from_simulation(
                                &needs,
                                &callers,
                                r.outsider_succeeded,
                                c.ledger,
                            );
                        }
                        out.simulation = Some(SimulatedCall {
                            succeeded: c.succeeded,
                            needs_auth_from: needs,
                            error: c.error,
                            ledger: c.ledger,
                            callers,
                            outsider_succeeded: r.outsider_succeeded,
                            wait: c.wait,
                            replaced_code: c.replaced_code,
                        });
                    }
                    Ok(None) => {}
                    Err(e) => limits.push(format!("Could not simulate {}: {e}", f.name)),
                }
            }
            if let Some(l) = sim_ledger {
                evidence.push(Evidence {
                    claim: format!("callers of admin functions checked with simulateTransaction against ledger {l}; nothing was signed or submitted"),
                    source: format!("simulateTransaction via {}", self.rpc.url()),
                });
            }
            limits.push("A simulation that fails (for example, nothing pending to accept) leaves that function's caller unconfirmed; arguments are current storage values or placeholders, so a call that only fails for those arguments is not proof of who may call it.".into());
        }

        // the clock is read only when the contract stores an upgrade deadline
        // scheduled: still waiting, so there is a wait left to skip
        let mut scheduled = false;
        let pending_upgrade = match crate::pending::deadline(&instance) {
            Some(_) => match self.rpc.latest_close_time() {
                Ok(now) => {
                    let p = crate::pending::pending_upgrade(&instance, now);
                    scheduled = p.as_ref().is_some_and(|p| p.ready_at > now);
                    p
                }
                Err(e) => {
                    limits.push(format!("Whether an upgrade is scheduled was not read: {e}"));
                    None
                }
            },
            None => None,
        };
        let first = first_step.map(|(i, signer)| (&privileged_fns[i], signer));
        let wait_skip = if self.simulate_calls
            && !self.only_code_functions
            && (scheduled || (first.is_some() && pending_upgrade.is_none()))
        {
            let functions: Vec<(lever_wasm::Function, Category)> = privileged_fns
                .iter()
                .cloned()
                .zip(admin_functions.iter().map(|f| f.category))
                .collect();
            let first = first.as_ref().filter(|_| !scheduled);
            match crate::skip::skip_test(
                self.rpc,
                &instance,
                &functions,
                wasm_hash,
                &candidates,
                first.map(|(f, a)| (*f, a.as_str())),
            ) {
                Ok(mut t) => {
                    t.needs = t.needs.iter().map(|a| role_of(a)).collect();
                    Some(t)
                }
                // recordings made before this test hold no answer for it
                Err(Error::Rpc(lever_rpc::Error::Fixture(_))) => None,
                Err(e) => {
                    limits.push(format!(
                        "Whether the wait can be skipped was not tested: {e}"
                    ));
                    None
                }
            }
        } else {
            None
        };
        let mut report = ContractReport {
            pending_upgrade,
            wait_skip,
            schema: SCHEMA_VERSION,
            network: network.into(),
            contract: contract.into(),
            protocol: None,
            code,
            roles,
            switches,
            dependencies,
            admin_functions,
            asset_powers,
            network_freeze,
            delays: Vec::new(),
            notes: Vec::new(),
            evidence,
            limits,
        };
        crate::adapters::enrich(self, &instance, &mut report);
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_never_one_role_when_several_or_anyone_can_call() {
        let a = vec!["GA (Admin)".to_string()];
        let both = vec!["GA (Admin)".to_string(), "GO (Operator)".to_string()];
        let several = who_from_simulation(&a, &both, Some(false), 9);
        assert!(
            several.contains("any one of GA (Admin), GO (Operator)"),
            "{several}"
        );
        let open = who_from_simulation(&a, &a, Some(true), 9);
        assert!(open.starts_with("anyone"), "{open}");
        let one = who_from_simulation(&a, &a, Some(false), 9);
        assert_eq!(one, "authorization from GA (Admin) (simulated at ledger 9)");
    }

    #[test]
    fn role_paths() {
        for p in [
            "Admin",
            "Config.admin",
            "EmPauseAdmins[0]",
            "OperationsAdmin",
            "Controller",
            "Role(keeper)",
            "Governance",
            "Upgrader",
            "DaoTreasuryMultisig",
        ] {
            assert!(is_role(p), "{p}");
        }
        assert!(is_pending("FutureEmergencyAdmin"));
        assert!(is_pending("Config.pending_admin"));
        assert!(!is_pending("EmergencyAdmin"));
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
