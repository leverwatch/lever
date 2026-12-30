//! Who must authorize a call, asked of the network itself.
//!
//! simulateTransaction runs the call against current ledger state in
//! recording mode and returns every authorization the call needs. Nothing is
//! signed or submitted. This works whether or not the contract's source is
//! public, and it reflects the state the contract is in right now.

use serde::Serialize;

use lever_rpc::{keys, Rpc, Transport};
use stellar_xdr::{
    HostFunction, InvokeContractArgs, InvokeHostFunctionOp, Limits, Memo, MuxedAccount, Operation,
    OperationBody, Preconditions, ReadXdr, ScAddress, ScSymbol, ScVal, SequenceNumber,
    SorobanAuthorizationEntry, SorobanCredentials, Transaction, TransactionEnvelope,
    TransactionExt, TransactionV1Envelope, Uint256, WriteXdr,
};

use crate::{Address, Error};

/// The simulated transaction's source; it signs nothing. This is the all-zero
/// ed25519 key: nobody holds its private key and it holds no role in any
/// mapped contract, so its authorization never stands for a real caller.
pub const SIMULATION_SOURCE: &str = "GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAWHF";

/// Passed as the caller to see whether a function admits anyone, not only a role.
pub const OUTSIDER: &str = SIMULATION_SOURCE;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CallCheck {
    pub succeeded: bool,
    /// Addresses whose authorization the call required, in order.
    pub needs_auth_from: Vec<String>,
    pub error: Option<String>,
    pub ledger: u32,
    /// For a first step (commit_, propose_, ...): the deadline the call would write, as a wait.
    pub wait: Option<Wait>,
    /// The simulated call put code in place there and then: the network emitted its own
    /// `executable_update` event for this contract. A name never decides this.
    pub replaced_code: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Wait {
    /// Seconds from the latest ledger's close time to the deadline the simulated call writes.
    pub seconds: u64,
    /// Storage key the deadline is written under, e.g. `UpgradeDeadline`.
    pub key: String,
}

/// Names of the first step of a two-step action: the second can only follow after a wait.
pub fn is_first_step(name: &str) -> bool {
    ["commit_", "propose_", "schedule_", "queue_", "prepare_"]
        .iter()
        .any(|p| name.starts_with(p))
}

/// Names that call off a pending action: they never put new code in place.
pub fn is_cancel(name: &str) -> bool {
    [
        "revert_",
        "cancel_",
        "abort_",
        "reject_",
        "revoke_",
        "renounce_",
    ]
    .iter()
    .any(|p| name.starts_with(p))
}

pub fn envelope(
    source: &str,
    contract: &str,
    function: &str,
    args: Vec<ScVal>,
) -> Result<String, Error> {
    let src = stellar_strkey::ed25519::PublicKey::from_string(source)
        .map_err(|_| lever_rpc::Error::Address(source.into()))?;
    let bad = |what: &str| Error::Unexpected(format!("cannot encode {what} for {function}"));
    let op = Operation {
        source_account: None,
        body: OperationBody::InvokeHostFunction(InvokeHostFunctionOp {
            host_function: HostFunction::InvokeContract(InvokeContractArgs {
                contract_address: ScAddress::Contract(keys::contract_id(contract)?),
                function_name: ScSymbol(function.try_into().map_err(|_| bad("name"))?),
                args: args.try_into().map_err(|_| bad("args"))?,
            }),
            auth: Default::default(),
        }),
    };
    let tx = Transaction {
        source_account: MuxedAccount::Ed25519(Uint256(src.0)),
        fee: 100,
        // simulation does not check the sequence number; a fixed one keeps recorded fixtures stable
        seq_num: SequenceNumber(0),
        cond: Preconditions::None,
        memo: Memo::None,
        operations: vec![op].try_into().map_err(|_| bad("operation"))?,
        ext: TransactionExt::V0,
    };
    TransactionEnvelope::Tx(TransactionV1Envelope {
        tx,
        signatures: Default::default(),
    })
    .to_xdr_base64(Limits::none())
    .map_err(|e| Error::Unexpected(e.to_string()))
}

/// A time in the future that the call would write into the contract's own storage: the
/// deadline a two-step action waits for. Only values up to 400 days ahead count.
pub fn written_deadline(
    changes: &[lever_rpc::StateChange],
    contract: &str,
    close: u64,
) -> Option<Wait> {
    use stellar_xdr::{LedgerEntry, LedgerEntryData};
    let decode = |s: &Option<String>| {
        s.as_ref()
            .and_then(|b| LedgerEntry::from_xdr_base64(b, Limits::none()).ok())
    };
    let mut found: Vec<(String, u64)> = Vec::new();
    for ch in changes {
        let Some(LedgerEntry {
            data: LedgerEntryData::ContractData(after),
            ..
        }) = decode(&ch.after)
        else {
            continue;
        };
        if Address::from(&after.contract).to_string() != contract {
            continue;
        }
        if let ScVal::ContractInstance(inst) = &after.val {
            let before: Vec<(ScVal, ScVal)> = match decode(&ch.before) {
                Some(LedgerEntry {
                    data: LedgerEntryData::ContractData(b),
                    ..
                }) => match b.val {
                    ScVal::ContractInstance(i) => i
                        .storage
                        .map(|m| m.iter().map(|e| (e.key.clone(), e.val.clone())).collect())
                        .unwrap_or_default(),
                    _ => vec![],
                },
                _ => vec![],
            };
            for e in inst.storage.iter().flat_map(|m| m.iter()) {
                if before.iter().any(|(k, v)| *k == e.key && *v == e.val) {
                    continue;
                }
                if let ScVal::U64(t) = e.val {
                    found.push((key_label(&e.key), t));
                }
            }
        } else if let ScVal::U64(t) = after.val {
            found.push((key_label(&after.key), t));
        }
    }
    let ahead: Vec<(String, u64)> = found
        .into_iter()
        .filter(|(_, t)| *t > close && *t <= close + 400 * 86_400)
        .collect();
    let named = |k: &str| {
        let k = k.to_ascii_lowercase();
        ["deadline", "delay", "eta", "time", "ready", "unlock"]
            .iter()
            .any(|w| k.contains(w))
    };
    ahead
        .iter()
        .find(|(k, _)| named(k))
        .or(ahead.first())
        .map(|(k, t)| Wait {
            seconds: t - close,
            key: k.clone(),
        })
}

/// Whether the events hold the network's own `executable_update` for this contract.
pub fn emits_code_replacement(events: &[String], contract: &str) -> bool {
    use stellar_xdr::{ContractEventBody, ContractEventType, DiagnosticEvent};
    events.iter().any(|b| {
        let Ok(d) = DiagnosticEvent::from_xdr_base64(b, Limits::none()) else {
            return false;
        };
        let ContractEventBody::V0(body) = &d.event.body;
        let of_this = d.event.contract_id.as_ref().is_some_and(|id| {
            Address::from(&ScAddress::Contract(id.clone())).to_string() == contract
        });
        of_this
            && d.event.type_ == ContractEventType::System
            && matches!(body.topics.first(), Some(ScVal::Symbol(s)) if s.to_utf8_string_lossy() == "executable_update")
    })
}

fn key_label(k: &ScVal) -> String {
    match k {
        ScVal::Symbol(s) => s.to_utf8_string_lossy(),
        ScVal::Vec(Some(v)) => v.first().map(key_label).unwrap_or_default(),
        ScVal::String(s) => s.to_utf8_string_lossy(),
        other => format!("{other:?}").chars().take(40).collect(),
    }
}

/// Every address whose authorization the simulated call asked for, in order.
pub(crate) fn signers(sim: &lever_rpc::Simulation) -> Result<Vec<String>, Error> {
    let mut needs = Vec::new();
    for a in &sim.auth {
        let entry = SorobanAuthorizationEntry::from_xdr_base64(a, Limits::none())
            .map_err(|e| Error::Unexpected(format!("auth entry: {e}")))?;
        match &entry.credentials {
            SorobanCredentials::Address(c) | SorobanCredentials::AddressV2(c) => {
                needs.push(Address::from(&c.address).to_string())
            }
            SorobanCredentials::AddressWithDelegates(w) => {
                needs.push(Address::from(&w.address_credentials.address).to_string())
            }
            SorobanCredentials::SourceAccount => needs.push(SIMULATION_SOURCE.to_string()),
        }
    }
    Ok(needs)
}

pub fn check_call<T: Transport>(
    rpc: &Rpc<T>,
    contract: &str,
    function: &str,
    args: Vec<ScVal>,
) -> Result<CallCheck, Error> {
    let sim = rpc.simulate(&envelope(SIMULATION_SOURCE, contract, function, args)?)?;
    let needs = signers(&sim)?;
    let replaced_code = sim.error.is_none() && emits_code_replacement(&sim.events, contract);
    // an `upgrade` that replaced nothing may have scheduled it, whatever it is called
    let may_schedule = is_first_step(function)
        || (!is_cancel(function)
            && (function.contains("upgrade") || function.contains("update_contract")));
    let wait = if sim.error.is_none() && !replaced_code && may_schedule {
        match rpc.latest_close_time() {
            Ok(close) => written_deadline(&sim.state_changes, contract, close),
            // older recordings hold no clock reading; replaying them reports no wait
            Err(lever_rpc::Error::Fixture(_)) => None,
            // live, an unread clock is an error: dropping it would publish "no wait"
            Err(e) => return Err(e.into()),
        }
    } else {
        None
    };
    Ok(CallCheck {
        wait,
        replaced_code,
        succeeded: sim.error.is_none(),
        needs_auth_from: needs,
        error: sim
            .error
            .map(|e| e.lines().next().unwrap_or("").chars().take(300).collect()),
        ledger: sim.latest_ledger,
    })
}

use crate::{Instance, LeafValue};
use lever_wasm::Function;

/// Parameter names that usually mean "who is calling".
const CALLER_PARAMS: &[&str] = &[
    "admin",
    "user",
    "operator",
    "manager",
    "caller",
    "from",
    "owner",
    "emergency",
];
const MAX_CANDIDATES: usize = 10;

/// `admin` names the caller; `new_admin` or `pending_owner` names a target.
pub(crate) fn is_caller_param(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    !n.starts_with("new") && !n.contains("pending") && CALLER_PARAMS.iter().any(|w| n.contains(w))
}

fn current<'a>(instance: &'a Instance, param: &str) -> Option<&'a LeafValue> {
    let p = param.to_ascii_lowercase();
    instance.leaves.iter().find_map(|l| {
        let last = l
            .path
            .rsplit(['.', '['])
            .next()
            .unwrap_or(&l.path)
            .to_ascii_lowercase();
        (last == p).then_some(&l.value)
    })
}

fn int_val(ty: &str, n: &str) -> Option<ScVal> {
    use stellar_xdr::{Int128Parts, UInt128Parts};
    Some(match ty {
        "u32" => ScVal::U32(n.parse().ok()?),
        "i32" => ScVal::I32(n.parse().ok()?),
        "u64" => ScVal::U64(n.parse().ok()?),
        "i64" => ScVal::I64(n.parse().ok()?),
        "u128" => {
            let v: u128 = n.parse().ok()?;
            ScVal::U128(UInt128Parts {
                hi: (v >> 64) as u64,
                lo: v as u64,
            })
        }
        "i128" => {
            let v: i128 = n.parse().ok()?;
            ScVal::I128(Int128Parts {
                hi: (v >> 64) as i64,
                lo: v as u64,
            })
        }
        _ => return None,
    })
}

fn hash_val(hex: &str) -> Option<ScVal> {
    let mut b = [0u8; 32];
    for (i, x) in b.iter_mut().enumerate() {
        *x = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(ScVal::Bytes(b.to_vec().try_into().ok()?))
}

/// Harmless arguments for a call: current values from storage where a
/// parameter name matches one, the contract's own Wasm hash for hashes, empty
/// collections, and `caller` for the parameter that names who is calling.
/// `None` when a parameter type cannot be built without guessing.
pub fn synth_args(
    f: &Function,
    instance: &Instance,
    wasm_hash: Option<&str>,
    caller: Option<&Address>,
) -> Option<Vec<ScVal>> {
    let mut caller_used = false;
    let mut out = Vec::new();
    for input in &f.inputs {
        let name = input.name.to_ascii_lowercase();
        let v = match input.ty.as_str() {
            "Address" => {
                let addr = if !caller_used && caller.is_some() && is_caller_param(&name) {
                    caller_used = true;
                    caller.cloned()
                } else {
                    match current(instance, &input.name) {
                        Some(LeafValue::Address(a)) => Some(a.clone()),
                        _ => Some(instance.contract.clone()),
                    }
                };
                ScVal::Address(crate::assets::sc_address(&addr?).ok()?)
            }
            "BytesN<32>" => hash_val(wasm_hash?)?,
            "bool" => ScVal::Bool(matches!(
                current(instance, &input.name),
                Some(LeafValue::Bool(true))
            )),
            t @ ("u32" | "i32" | "u64" | "i64" | "u128" | "i128") => {
                match current(instance, &input.name) {
                    Some(LeafValue::Int(n)) => int_val(t, n)?,
                    _ => int_val(t, "0")?,
                }
            }
            t if t.starts_with("Vec<") => ScVal::Vec(Some(Default::default())),
            t if t.starts_with("Option<") => ScVal::Void,
            "String" => ScVal::String(Default::default()),
            "Symbol" => ScVal::Symbol(ScSymbol(name.as_str().try_into().ok()?)),
            _ => return None,
        };
        out.push(v);
    }
    Some(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Callers {
    /// The first attempt that succeeded, else the last one that failed.
    pub check: CallCheck,
    /// For a function that takes its caller as an argument: every candidate
    /// address whose attempt succeeded. Empty for other functions.
    pub succeeded_for: Vec<String>,
    /// For a function that takes its caller as an argument: whether an
    /// address that holds no role succeeded too. `None` for other functions.
    pub outsider_succeeded: Option<bool>,
}

/// Tries the call with every candidate caller and then with an outsider, so a
/// success for one role is never read as "only this role". A function with
/// no caller argument is simulated once. `None` when no attempt could be built.
pub fn who_can_call<T: Transport>(
    rpc: &Rpc<T>,
    instance: &Instance,
    f: &Function,
    wasm_hash: Option<&str>,
    candidates: &[(String, Address)],
) -> Result<Option<Callers>, Error> {
    let has_caller = f
        .inputs
        .iter()
        .any(|i| i.ty == "Address" && is_caller_param(&i.name));
    let contract = instance.contract.as_str();
    if !has_caller {
        let Some(args) = synth_args(f, instance, wasm_hash, None) else {
            return Ok(None);
        };
        let check = check_call(rpc, contract, &f.name, args)?;
        return Ok(Some(Callers {
            check,
            succeeded_for: Vec::new(),
            outsider_succeeded: None,
        }));
    }
    let mut seen: Vec<&Address> = Vec::new();
    for (_, a) in candidates {
        if !seen.contains(&a) && a.as_str() != OUTSIDER {
            seen.push(a);
        }
    }
    // A success shows that an address can call only when the call asked for that
    // address's own signature. When it asks for someone else (a stored role), the
    // parameter named a target, not the caller, and the stored signer is the answer.
    let asked = |c: &CallCheck, a: &str| c.succeeded && c.needs_auth_from.iter().any(|x| x == a);
    let mut first_ok = None;
    let mut other_ok = None;
    let mut last = None;
    let mut succeeded_for = Vec::new();
    for a in seen.into_iter().take(MAX_CANDIDATES) {
        let Some(args) = synth_args(f, instance, wasm_hash, Some(a)) else {
            return Ok(None);
        };
        let check = check_call(rpc, contract, &f.name, args)?;
        if asked(&check, a.as_str()) {
            succeeded_for.push(a.to_string());
            first_ok.get_or_insert(check);
        } else if check.succeeded {
            other_ok.get_or_insert(check);
        } else {
            last = Some(check);
        }
    }
    let outsider = Address::Account(OUTSIDER.into());
    let Some(args) = synth_args(f, instance, wasm_hash, Some(&outsider)) else {
        return Ok(None);
    };
    let out = check_call(rpc, contract, &f.name, args)?;
    let outsider_succeeded = Some(asked(&out, OUTSIDER));
    let check = match (first_ok, other_ok, last) {
        (Some(c), _, _) => c,
        (None, _, _) if outsider_succeeded == Some(true) => out,
        (None, Some(c), _) => c,
        (None, None, _) if out.succeeded => out,
        (None, None, Some(c)) => c,
        (None, None, None) => out,
    };
    Ok(Some(Callers {
        check,
        succeeded_for,
        outsider_succeeded,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance_entry(contract: [u8; 32], storage: Vec<(&str, ScVal)>) -> String {
        use stellar_xdr::{
            ContractDataDurability, ContractDataEntry, ContractExecutable, ExtensionPoint, Hash,
            LedgerEntry, LedgerEntryData, LedgerEntryExt, ScContractInstance, ScMap, ScMapEntry,
        };
        let map = ScMap(
            storage
                .into_iter()
                .map(|(k, v)| ScMapEntry {
                    key: ScVal::Symbol(ScSymbol(k.try_into().unwrap())),
                    val: v,
                })
                .collect::<Vec<_>>()
                .try_into()
                .unwrap(),
        );
        LedgerEntry {
            last_modified_ledger_seq: 1,
            data: LedgerEntryData::ContractData(ContractDataEntry {
                ext: ExtensionPoint::V0,
                contract: ScAddress::Contract(Hash(contract).into()),
                key: ScVal::LedgerKeyContractInstance,
                durability: ContractDataDurability::Persistent,
                val: ScVal::ContractInstance(ScContractInstance {
                    executable: ContractExecutable::Wasm(Hash([0; 32])),
                    storage: Some(map),
                }),
            }),
            ext: LedgerEntryExt::V0,
        }
        .to_xdr_base64(Limits::none())
        .unwrap()
    }

    #[test]
    fn a_first_step_that_writes_a_deadline_gives_the_wait() {
        let id = stellar_strkey::Contract([4; 32])
            .to_string()
            .as_str()
            .to_string();
        let close = 1_798_286_450;
        let before = instance_entry(
            [4; 32],
            vec![("Admin", ScVal::U32(1)), ("UpgradeDeadline", ScVal::U64(0))],
        );
        let after = instance_entry(
            [4; 32],
            vec![
                ("Admin", ScVal::U32(1)),
                ("UpgradeDeadline", ScVal::U64(close + 259_200)),
            ],
        );
        let change = lever_rpc::StateChange {
            key: String::new(),
            before: Some(before),
            after: Some(after.clone()),
        };
        assert_eq!(
            written_deadline(&[change], &id, close),
            Some(Wait {
                seconds: 259_200,
                key: "UpgradeDeadline".into()
            })
        );
        // another contract's storage, a past time, or a value years ahead is not a wait
        let other = stellar_strkey::Contract([5; 32])
            .to_string()
            .as_str()
            .to_string();
        let fresh = |a: String| lever_rpc::StateChange {
            key: String::new(),
            before: None,
            after: Some(a),
        };
        assert_eq!(written_deadline(&[fresh(after)], &other, close), None);
        let past = instance_entry([4; 32], vec![("UpgradeDeadline", ScVal::U64(close - 5))]);
        assert_eq!(written_deadline(&[fresh(past)], &id, close), None);
        let far = instance_entry(
            [4; 32],
            vec![("UpgradeDeadline", ScVal::U64(close + 5 * 365 * 86_400))],
        );
        assert_eq!(written_deadline(&[fresh(far)], &id, close), None);
    }

    #[test]
    fn only_a_time_the_call_itself_writes_is_a_wait() {
        let id = stellar_strkey::Contract([4; 32])
            .to_string()
            .as_str()
            .to_string();
        let close = 1_798_286_450;
        let entry = |fee: u32, unlock: u64| {
            let storage = vec![("Fee", ScVal::U32(fee)), ("Unlock", ScVal::U64(unlock))];
            Some(instance_entry([4; 32], storage))
        };
        let wait = |before, after| {
            let change = lever_rpc::StateChange {
                key: String::new(),
                before,
                after,
            };
            written_deadline(&[change], &id, close).map(|w| w.seconds)
        };
        // an older schedule was already there: this call only changed the fee
        assert_eq!(wait(entry(1, close + 500), entry(2, close + 500)), None);
        assert_eq!(
            wait(entry(1, close + 500), entry(1, close + 900)),
            Some(900)
        );
        // a time equal to now is not ahead
        assert_eq!(wait(None, entry(1, close)), None);
        assert_eq!(wait(None, entry(1, close + 1)), Some(1));
    }

    #[test]
    fn the_clock_is_read_only_for_calls_that_may_schedule() {
        let reads_clock = |function: &str| {
            let rpc = Rpc::new(
                "http://noclock",
                NoClock(|| lever_rpc::Error::Http {
                    status: 429,
                    url: "x".into(),
                }),
            );
            check_call(&rpc, instance().contract.as_str(), function, vec![]).is_err()
        };
        for f in ["commit_admin", "upgrade", "update_contract"] {
            assert!(reads_clock(f), "{f}");
        }
        for f in ["cancel_upgrade", "set_fee"] {
            assert!(!reads_clock(f), "{f}");
        }
    }

    #[test]
    fn numbers_are_passed_on_whole() {
        use stellar_xdr::{Int128Parts, UInt128Parts};
        assert_eq!(int_val("i32", "-7"), Some(ScVal::I32(-7)));
        assert_eq!(int_val("i64", "-7"), Some(ScVal::I64(-7)));
        // 2^64 + 5
        let big = "18446744073709551621";
        let unsigned = UInt128Parts { hi: 1, lo: 5 };
        assert_eq!(int_val("u128", big), Some(ScVal::U128(unsigned)));
        let signed = Int128Parts { hi: 1, lo: 5 };
        assert_eq!(int_val("i128", big), Some(ScVal::I128(signed)));
    }

    #[test]
    fn first_steps_are_named_as_such() {
        assert!(is_first_step("commit_upgrade"));
        assert!(is_first_step("propose_admin"));
        assert!(is_cancel("revert_upgrade"));
        assert!(!is_cancel("commit_upgrade"));
        assert!(!is_first_step("apply_upgrade"));
        assert!(!is_first_step("upgrade"));
    }

    #[test]
    fn caller_params_exclude_targets() {
        assert!(is_caller_param("admin"));
        assert!(is_caller_param("emergency_admin"));
        assert!(is_caller_param("user"));
        assert!(!is_caller_param("new_admin"));
        assert!(!is_caller_param("pending_owner"));
        assert!(!is_caller_param("token"));
    }

    fn instance() -> Instance {
        use crate::{Executable, Leaf};
        Instance {
            contract: Address::Contract(
                "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4".into(),
            ),
            executable: Executable::Wasm {
                hash: "00".repeat(32),
            },
            leaves: vec![
                Leaf {
                    path: "Config.protocol_bps".into(),
                    value: LeafValue::Int("30".into()),
                },
                Leaf {
                    path: "Config.treasury".into(),
                    value: LeafValue::Address(Address::Contract(
                        "CCIGFRCEKN33YOGN37URMPPCWLJ43U2BXNHCLKH7LKUXJJAUTJMFVASK".into(),
                    )),
                },
            ],
            last_modified_ledger: 1,
        }
    }

    fn func(inputs: &[(&str, &str)]) -> Function {
        Function {
            name: "f".into(),
            inputs: inputs
                .iter()
                .map(|(n, t)| lever_wasm::spec::Input {
                    name: (*n).into(),
                    ty: (*t).into(),
                })
                .collect(),
            doc: String::new(),
        }
    }

    #[test]
    fn args_reuse_current_storage_values() {
        let args = synth_args(
            &func(&[("protocol_bps", "u32"), ("treasury", "Address")]),
            &instance(),
            None,
            None,
        )
        .unwrap();
        assert_eq!(args[0], ScVal::U32(30));
        let ScVal::Address(ScAddress::Contract(_)) = &args[1] else {
            panic!("{:?}", args[1])
        };
    }

    #[test]
    fn caller_parameter_gets_the_candidate() {
        let admin =
            Address::Account("GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER".into());
        let args = synth_args(
            &func(&[("admin", "Address"), ("new_admin", "Address")]),
            &instance(),
            None,
            Some(&admin),
        )
        .unwrap();
        assert_eq!(
            args[0],
            ScVal::Address(crate::assets::sc_address(&admin).unwrap())
        );
        assert_ne!(args[1], args[0], "the target is not the caller");
    }

    #[test]
    fn hashes_use_the_current_wasm_and_unknown_types_give_up() {
        let h = "ab".repeat(32);
        let args = synth_args(
            &func(&[("wasm_hash", "BytesN<32>")]),
            &instance(),
            Some(&h),
            None,
        )
        .unwrap();
        let ScVal::Bytes(b) = &args[0] else { panic!() };
        assert_eq!(b.as_slice(), [0xab; 32]);
        assert!(synth_args(&func(&[("cfg", "ReserveConfig")]), &instance(), None, None).is_none());
        let empty = func(&[("note", "String"), ("limit", "Option<u32>")]);
        assert_eq!(
            synth_args(&empty, &instance(), None, None).unwrap(),
            [ScVal::String(Default::default()), ScVal::Void]
        );
    }

    /// Answers simulateTransaction with success, and the caller's authorization,
    /// only when the call's first address argument is in `allowed`.
    struct Gate {
        allowed: Vec<String>,
    }

    impl Transport for Gate {
        fn post(
            &self,
            _url: &str,
            body: &serde_json::Value,
        ) -> Result<serde_json::Value, lever_rpc::Error> {
            use stellar_xdr::{
                SorobanAddressCredentials, SorobanAuthorizedFunction, SorobanAuthorizedInvocation,
            };
            let b64 = body["params"]["transaction"].as_str().unwrap();
            let TransactionEnvelope::Tx(e) =
                TransactionEnvelope::from_xdr_base64(b64, Limits::none()).unwrap()
            else {
                panic!()
            };
            let OperationBody::InvokeHostFunction(op) = &e.tx.operations[0].body else {
                panic!()
            };
            let HostFunction::InvokeContract(call) = &op.host_function else {
                panic!()
            };
            let caller = call.args.iter().find_map(|a| match a {
                ScVal::Address(x) => Some(x.clone()),
                _ => None,
            });
            let ok = caller
                .as_ref()
                .is_some_and(|c| self.allowed.contains(&Address::from(c).to_string()));
            if !ok {
                return Ok(
                    serde_json::json!({"result": {"error": "HostError: Error(Contract, #102)", "latestLedger": 7}}),
                );
            }
            let entry = SorobanAuthorizationEntry {
                credentials: SorobanCredentials::Address(SorobanAddressCredentials {
                    address: caller.unwrap(),
                    nonce: 0,
                    signature_expiration_ledger: 0,
                    signature: ScVal::Void,
                }),
                root_invocation: SorobanAuthorizedInvocation {
                    function: SorobanAuthorizedFunction::ContractFn(call.clone()),
                    sub_invocations: Default::default(),
                },
            };
            let auth = entry.to_xdr_base64(Limits::none()).unwrap();
            Ok(
                serde_json::json!({"result": {"results": [{"auth": [auth], "xdr": "AAAAAQ=="}], "latestLedger": 7}}),
            )
        }
        fn get(&self, _url: &str) -> Result<Option<serde_json::Value>, lever_rpc::Error> {
            unreachable!()
        }
    }

    const ADMIN: &str = "GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER";
    const OPERATOR: &str = "GAV5FBMKD2ZF4X2MGWDNQYUP7KFL7MRM6HZBY7HKQLB4BRHSCCX5J6VS";
    const PAUSER: &str = "GC7LSNNCRW4PNLLHIXE53RB7N5BKSQVXTGWYHIYBA7LAWY7XYPC4JGCP";

    fn run(allowed: &[&str]) -> Callers {
        let rpc = Rpc::new(
            "http://gate",
            Gate {
                allowed: allowed.iter().map(|x| x.to_string()).collect(),
            },
        );
        let candidates: Vec<(String, Address)> = [
            ("Admin", ADMIN),
            ("Operator", OPERATOR),
            ("PauseAdmin", PAUSER),
        ]
        .iter()
        .map(|(p, a)| (p.to_string(), Address::Account(a.to_string())))
        .collect();
        who_can_call(
            &rpc,
            &instance(),
            &func(&[("user", "Address")]),
            None,
            &candidates,
        )
        .unwrap()
        .unwrap()
    }

    #[test]
    fn every_role_that_can_call_is_found_not_just_the_first() {
        let r = run(&[ADMIN, OPERATOR]);
        assert!(r.check.succeeded);
        assert_eq!(
            r.succeeded_for,
            vec![ADMIN.to_string(), OPERATOR.to_string()]
        );
        assert_eq!(r.outsider_succeeded, Some(false));

        let only = run(&[OPERATOR]);
        assert_eq!(only.succeeded_for, vec![OPERATOR.to_string()]);
        assert_eq!(only.check.needs_auth_from, vec![OPERATOR.to_string()]);
    }

    /// Asks for the stored controller's signature whatever address the call is given.
    struct Stored;

    impl Transport for Stored {
        fn post(
            &self,
            _url: &str,
            body: &serde_json::Value,
        ) -> Result<serde_json::Value, lever_rpc::Error> {
            use stellar_xdr::{
                SorobanAddressCredentials, SorobanAuthorizedFunction, SorobanAuthorizedInvocation,
            };
            let b64 = body["params"]["transaction"].as_str().unwrap();
            let TransactionEnvelope::Tx(e) =
                TransactionEnvelope::from_xdr_base64(b64, Limits::none()).unwrap()
            else {
                panic!()
            };
            let OperationBody::InvokeHostFunction(op) = &e.tx.operations[0].body else {
                panic!()
            };
            let HostFunction::InvokeContract(call) = &op.host_function else {
                panic!()
            };
            let stored = crate::assets::sc_address(&Address::Account(PAUSER.into())).unwrap();
            let entry = SorobanAuthorizationEntry {
                credentials: SorobanCredentials::Address(SorobanAddressCredentials {
                    address: stored,
                    nonce: 0,
                    signature_expiration_ledger: 0,
                    signature: ScVal::Void,
                }),
                root_invocation: SorobanAuthorizedInvocation {
                    function: SorobanAuthorizedFunction::ContractFn(call.clone()),
                    sub_invocations: Default::default(),
                },
            };
            let auth = entry.to_xdr_base64(Limits::none()).unwrap();
            Ok(
                serde_json::json!({"result": {"results": [{"auth": [auth], "xdr": "AAAAAQ=="}], "latestLedger": 7}}),
            )
        }
        fn get(&self, _url: &str) -> Result<Option<serde_json::Value>, lever_rpc::Error> {
            unreachable!()
        }
    }

    #[test]
    fn a_target_named_like_a_caller_is_not_mistaken_for_who_may_call() {
        // set_controller(manager): every attempt succeeds but asks for the stored controller
        let rpc = Rpc::new("http://stored", Stored);
        let candidates = vec![("Admin".to_string(), Address::Account(ADMIN.into()))];
        let r = who_can_call(
            &rpc,
            &instance(),
            &func(&[("manager", "Address")]),
            None,
            &candidates,
        )
        .unwrap()
        .unwrap();
        assert!(r.check.succeeded);
        assert_eq!(r.check.needs_auth_from, vec![PAUSER.to_string()]);
        assert!(r.succeeded_for.is_empty(), "{:?}", r.succeeded_for);
        assert_eq!(r.outsider_succeeded, Some(false));
    }

    /// Lets a role in without asking it to sign, and asks anyone else for their own signature.
    struct FreeForRoles;

    impl Transport for FreeForRoles {
        fn post(
            &self,
            url: &str,
            body: &serde_json::Value,
        ) -> Result<serde_json::Value, lever_rpc::Error> {
            let signs = Gate {
                allowed: vec![OUTSIDER.into()],
            }
            .post(url, body)?;
            if signs["result"]["error"].is_null() {
                return Ok(signs);
            }
            Ok(
                serde_json::json!({"result": {"results": [{"auth": [], "xdr": "AAAAAQ=="}], "latestLedger": 7}}),
            )
        }
        fn get(&self, _url: &str) -> Result<Option<serde_json::Value>, lever_rpc::Error> {
            unreachable!()
        }
    }

    #[test]
    fn a_call_open_to_anyone_shows_the_strangers_signature() {
        let rpc = Rpc::new("http://free", FreeForRoles);
        let candidates = [("Admin".to_string(), Address::Account(ADMIN.into()))];
        let f = func(&[("user", "Address")]);
        let r = who_can_call(&rpc, &instance(), &f, None, &candidates)
            .unwrap()
            .unwrap();
        assert!(r.succeeded_for.is_empty());
        assert_eq!(r.outsider_succeeded, Some(true));
        assert_eq!(r.check.needs_auth_from, [OUTSIDER]);
    }

    /// The simulation works, but reading the clock fails as told.
    struct NoClock(fn() -> lever_rpc::Error);

    impl Transport for NoClock {
        fn post(
            &self,
            _url: &str,
            body: &serde_json::Value,
        ) -> Result<serde_json::Value, lever_rpc::Error> {
            if body["method"] == "getLatestLedger" {
                return Err((self.0)());
            }
            Ok(
                serde_json::json!({"result": {"results": [{"auth": [], "xdr": "AAAAAQ=="}], "latestLedger": 7}}),
            )
        }
        fn get(&self, _url: &str) -> Result<Option<serde_json::Value>, lever_rpc::Error> {
            unreachable!()
        }
    }

    #[test]
    fn an_unread_clock_is_an_error_not_a_missing_wait() {
        let call = |e| {
            let rpc = Rpc::new("http://noclock", NoClock(e));
            check_call(&rpc, instance().contract.as_str(), "commit_upgrade", vec![])
        };
        let limited = || lever_rpc::Error::Http {
            status: 429,
            url: "x".into(),
        };
        assert!(matches!(call(limited), Err(Error::Rpc(e)) if e.is_transient()));
        let replay = call(|| lever_rpc::Error::Fixture("no recorded response".into())).unwrap();
        assert!(replay.succeeded && replay.wait.is_none());
    }

    /// Succeeds for one caller, but asks for a stored address to sign. Everyone else is refused
    /// with an error that names them.
    struct StoredSigner {
        works_for: &'static str,
    }

    impl Transport for StoredSigner {
        fn post(
            &self,
            url: &str,
            body: &serde_json::Value,
        ) -> Result<serde_json::Value, lever_rpc::Error> {
            let everyone = [ADMIN, OPERATOR, PAUSER, OUTSIDER];
            let answers = |who: &str| {
                let gate = Gate {
                    allowed: vec![who.into()],
                };
                let v = gate.post(url, body)?;
                Ok::<_, lever_rpc::Error>(v["result"]["error"].is_null())
            };
            let mut caller = "";
            for who in everyone {
                if answers(who)? {
                    caller = who;
                }
            }
            if caller != self.works_for {
                return Ok(
                    serde_json::json!({"result": {"error": format!("refused {caller}"), "latestLedger": 7}}),
                );
            }
            Ok(
                serde_json::json!({"result": {"results": [{"auth": [], "xdr": "AAAAAQ=="}], "latestLedger": 7}}),
            )
        }
        fn get(&self, _url: &str) -> Result<Option<serde_json::Value>, lever_rpc::Error> {
            unreachable!()
        }
    }

    #[test]
    fn the_answer_shown_is_the_attempt_that_explains_it() {
        // only an outsider can call: that attempt is shown, not a role's failure
        let r = run(&[OUTSIDER]);
        assert!(r.check.succeeded);
        assert_eq!(r.check.needs_auth_from, [OUTSIDER]);

        let stored = |works_for| {
            let rpc = Rpc::new("http://stored", StoredSigner { works_for });
            let candidates = [("Admin".to_string(), Address::Account(ADMIN.into()))];
            let f = func(&[("user", "Address")]);
            who_can_call(&rpc, &instance(), &f, None, &candidates)
                .unwrap()
                .unwrap()
        };
        // the call works, but not with the caller's own signature: no role is credited
        for works_for in [ADMIN, OUTSIDER] {
            let r = stored(works_for);
            assert!(r.check.succeeded, "{works_for}");
            assert!(r.succeeded_for.is_empty());
            assert_eq!(r.outsider_succeeded, Some(false));
        }
        // nobody can call: a role's refusal is shown, not the outsider's
        let nobody = stored("");
        assert!(!nobody.check.succeeded);
        let error = nobody.check.error.unwrap();
        assert!(error.contains(ADMIN), "{error}");
    }

    #[test]
    fn a_function_open_to_any_signer_is_marked_so() {
        let r = run(&[ADMIN, OUTSIDER]);
        assert_eq!(r.outsider_succeeded, Some(true));
        let none = run(&[]);
        assert!(!none.check.succeeded);
        assert!(none.succeeded_for.is_empty());
    }

    #[test]
    fn envelope_is_deterministic() {
        let a = envelope(
            SIMULATION_SOURCE,
            "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4",
            "pause",
            vec![],
        )
        .unwrap();
        let b = envelope(
            SIMULATION_SOURCE,
            "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4",
            "pause",
            vec![],
        )
        .unwrap();
        assert_eq!(a, b);
        let parsed = TransactionEnvelope::from_xdr_base64(&a, Limits::none()).unwrap();
        let TransactionEnvelope::Tx(e) = parsed else {
            panic!()
        };
        assert!(
            e.signatures.is_empty(),
            "simulation envelopes carry no signatures"
        );
    }
}
