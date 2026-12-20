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

/// Any funded account works as the simulated transaction's source; it signs
/// nothing. This one is the locked admin of a Blend pool, which can never
/// authorize anything itself, so it cannot be mistaken for a real caller.
pub const SIMULATION_SOURCE: &str = "GAX2VVWVHU5YQY5J3NJBXKHI3FFKZN54BE6GRJCWSIKSBZTQWJJNJMPC";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CallCheck {
    pub succeeded: bool,
    /// Addresses whose authorization the call required, in order.
    pub needs_auth_from: Vec<String>,
    pub error: Option<String>,
    pub ledger: u32,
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

pub fn check_call<T: Transport>(
    rpc: &Rpc<T>,
    contract: &str,
    function: &str,
    args: Vec<ScVal>,
) -> Result<CallCheck, Error> {
    let sim = rpc.simulate(&envelope(SIMULATION_SOURCE, contract, function, args)?)?;
    let mut needs = Vec::new();
    for a in &sim.auth {
        let entry = SorobanAuthorizationEntry::from_xdr_base64(a, Limits::none())
            .map_err(|e| Error::Unexpected(format!("auth entry: {e}")))?;
        match &entry.credentials {
            SorobanCredentials::Address(c) => needs.push(Address::from(&c.address).to_string()),
            SorobanCredentials::SourceAccount => needs.push(SIMULATION_SOURCE.to_string()),
            _ => needs.push("other credential type".into()),
        }
    }
    Ok(CallCheck {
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
const MAX_ATTEMPTS: usize = 4;

/// `admin` names the caller; `new_admin` or `pending_owner` names a target.
fn is_caller_param(name: &str) -> bool {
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

/// Tries the call with each candidate caller (role addresses first) and keeps
/// the first simulation that succeeds. `None` when no attempt could be built.
pub fn who_can_call<T: Transport>(
    rpc: &Rpc<T>,
    instance: &Instance,
    f: &Function,
    wasm_hash: Option<&str>,
    candidates: &[(String, Address)],
) -> Result<Option<CallCheck>, Error> {
    let caller_param = f
        .inputs
        .iter()
        .find(|i| i.ty == "Address" && is_caller_param(&i.name));
    let callers: Vec<Option<&Address>> = match caller_param {
        None => vec![None],
        Some(p) => {
            // roles whose storage path shares a word with the parameter go first
            let word = p.name.to_ascii_lowercase();
            let mut c: Vec<&(String, Address)> = candidates.iter().collect();
            c.sort_by_key(|(path, _)| {
                !path
                    .to_ascii_lowercase()
                    .contains(word.trim_end_matches('s'))
            });
            c.into_iter()
                .take(MAX_ATTEMPTS)
                .map(|(_, a)| Some(a))
                .collect()
        }
    };
    let mut last = None;
    for caller in callers {
        let Some(args) = synth_args(f, instance, wasm_hash, caller) else {
            return Ok(last);
        };
        let check = check_call(rpc, instance.contract.as_str(), &f.name, args)?;
        if check.succeeded {
            return Ok(Some(check));
        }
        last = Some(check);
    }
    Ok(last)
}

#[cfg(test)]
mod tests {
    use super::*;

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
