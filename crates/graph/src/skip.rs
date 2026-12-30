//! Can the wait before an upgrade be skipped?
//!
//! A wait is only as good as the calls that can switch it off. This runs a whole upgrade in
//! one simulated transaction: a call that might remove the wait, then the first step, then
//! the second. If the network reports the code as replaced, the wait can be skipped, and the
//! simulation names every address that has to sign.
//!
//! simulateTransaction takes one call, so the steps go through a batch contract already on
//! mainnet. It has no owner and cannot be changed. Nothing is signed or submitted.

use serde::Serialize;
use stellar_xdr::{ScSymbol, ScVal};

use lever_rpc::{Rpc, Simulation, Transport};
use lever_wasm::{Category, Function};

use crate::callers::{
    emits_code_replacement, envelope, is_caller_param, is_cancel, is_first_step, signers,
    synth_args, written_deadline, Wait, SIMULATION_SOURCE,
};
use crate::{Address, Error, Instance};

/// `batch(auth_users, calls, return_result)`: runs each `(contract, function, args)` in order.
pub const BATCH: &str = "CBZX5A64HWVYXGGXSSWGYZZTUYFNGVKLAESK3XOZDJXYKLOY7MTCFAEV";

/// Most attempts for one contract; past this the answer says some were left out.
const MAX_ATTEMPTS: usize = 60;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The whole upgrade ran in one simulated transaction.
    Skipped,
    /// Every attempt was refused. Another way may exist.
    Refused,
    /// The steps could not be run, so there is no answer.
    NotTested,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SkipTest {
    pub outcome: Outcome,
    /// The calls that replaced the code, in order. Empty unless skipped.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<String>,
    /// Every address that has to sign those calls.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    /// Calls tried as a way to remove the wait.
    pub tried: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    pub ledger: u32,
}

#[derive(Debug, Clone)]
struct Step {
    label: String,
    function: String,
    args: Vec<ScVal>,
}

/// `first` is the call that starts the wait and the address that signs it. `None` when an
/// upgrade is already scheduled and only the second step is left.
pub fn skip_test<T: Transport>(
    rpc: &Rpc<T>,
    instance: &Instance,
    functions: &[(Function, Category)],
    wasm_hash: Option<&str>,
    candidates: &[(String, Address)],
    first: Option<(&Function, &str)>,
) -> Result<SkipTest, Error> {
    let not_tested = |why: &str, ledger| SkipTest {
        outcome: Outcome::NotTested,
        steps: vec![],
        needs: vec![],
        tried: vec![],
        why: Some(why.into()),
        ledger,
    };
    let signer = first.map(|(_, a)| address(a));
    let start: Vec<Step> = match first {
        Some((f, _)) => match synth_args(f, instance, wasm_hash, signer.as_ref()) {
            Some(args) => vec![Step::new(f, args, None)],
            None => {
                return Ok(not_tested(
                    "the first step's arguments could not be built",
                    0,
                ))
            }
        },
        None => vec![],
    };
    // must succeed: otherwise a refusal below would say nothing about the wait
    let ready = run(rpc, instance, &start)?;
    if ready.error.is_some() {
        return Ok(not_tested(
            "the first step could not be run inside a batch",
            ready.latest_ledger,
        ));
    }
    let mut ledger = ready.latest_ledger;

    let mut seconds = Vec::new();
    for (f, cat) in functions {
        if *cat != Category::ReplaceCode
            || is_cancel(&f.name)
            || first.is_some_and(|(x, _)| x.name == f.name)
        {
            continue;
        }
        for caller in callers(f, candidates, signer.as_ref()) {
            let Some(args) = synth_args(f, instance, wasm_hash, caller) else {
                continue;
            };
            let step = Step::new(f, args, None);
            let steps = join(&start, None, &step);
            // must be refused: this is the wait doing its job
            let sim = run(rpc, instance, &steps)?;
            ledger = sim.latest_ledger;
            if replaced(&sim, instance) {
                return skipped(&steps, &sim, vec![]);
            }
            // a call that succeeds and replaces nothing is a read, not the second step
            if sim.error.is_some() {
                seconds.push(step);
            }
        }
    }
    if seconds.is_empty() {
        return Ok(not_tested("no second step was found to run", ledger));
    }

    let mut tried: Vec<String> = Vec::new();
    let mut attempts = 0;
    for switch in switches(functions, instance, wasm_hash, candidates) {
        for second in &seconds {
            if attempts == MAX_ATTEMPTS {
                return Ok(SkipTest {
                    why: Some(format!("stopped after {MAX_ATTEMPTS} attempts")),
                    ..refused(tried, ledger)
                });
            }
            attempts += 1;
            if !tried.contains(&switch.label) {
                tried.push(switch.label.clone());
            }
            let steps = join(&start, Some(&switch), second);
            let sim = run(rpc, instance, &steps)?;
            ledger = sim.latest_ledger;
            if replaced(&sim, instance) {
                return skipped(&steps, &sim, tried);
            }
        }
    }
    Ok(refused(tried, ledger))
}

/// Who can schedule an upgrade of a contract that has one waiting, and the wait it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restart {
    pub function: String,
    pub needs: Vec<String>,
    pub wait: Wait,
}

/// While an upgrade waits, a contract can refuse to schedule another, and that refusal hides who
/// may do it. So this calls the waiting one off and schedules again, in one simulated transaction.
/// `cancel` is the call that calls it off and the address that signs it.
pub fn restart_test<T: Transport>(
    rpc: &Rpc<T>,
    instance: &Instance,
    functions: &[(Function, Category)],
    wasm_hash: Option<&str>,
    candidates: &[(String, Address)],
    cancel: (&Function, &str),
) -> Result<Option<Restart>, Error> {
    let by = address(cancel.1);
    let Some(args) = synth_args(cancel.0, instance, wasm_hash, Some(&by)) else {
        return Ok(None);
    };
    let off = Step::new(cancel.0, args, None);
    let mut firsts: Vec<&Function> = functions
        .iter()
        .filter(|(f, cat)| *cat == Category::ReplaceCode && !is_cancel(&f.name))
        .map(|(f, _)| f)
        .collect();
    // names like commit_upgrade lead: every other call costs the network a request per role
    firsts.sort_by_key(|f| !is_first_step(&f.name));
    for f in firsts {
        // whoever calls it off leads, then every role
        let mut who = callers(f, candidates, Some(&by));
        for c in callers(f, candidates, None) {
            if !who.contains(&c) {
                who.push(c);
            }
        }
        for caller in who {
            let Some(args) = synth_args(f, instance, wasm_hash, caller) else {
                continue;
            };
            let sim = run(rpc, instance, &[off.clone(), Step::new(f, args, None)])?;
            if sim.error.is_some() {
                continue;
            }
            let close = rpc.latest_close_time()?;
            // a call that succeeds and writes no deadline is a read, not the first step
            let Some(wait) =
                written_deadline(&sim.state_changes, instance.contract.as_str(), close)
            else {
                break;
            };
            return Ok(Some(Restart {
                function: f.name.clone(),
                needs: once(signers(&sim)?),
                wait,
            }));
        }
    }
    Ok(None)
}

fn once(all: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in all {
        if !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

fn refused(tried: Vec<String>, ledger: u32) -> SkipTest {
    SkipTest {
        outcome: Outcome::Refused,
        steps: vec![],
        needs: vec![],
        tried,
        why: None,
        ledger,
    }
}

fn skipped(steps: &[Step], sim: &Simulation, tried: Vec<String>) -> Result<SkipTest, Error> {
    Ok(SkipTest {
        outcome: Outcome::Skipped,
        steps: steps.iter().map(|s| s.label.clone()).collect(),
        needs: once(signers(sim)?),
        tried,
        why: None,
        ledger: sim.latest_ledger,
    })
}

fn replaced(sim: &Simulation, instance: &Instance) -> bool {
    sim.error.is_none() && emits_code_replacement(&sim.events, instance.contract.as_str())
}

fn address(a: &str) -> Address {
    if a.starts_with('C') {
        Address::Contract(a.into())
    } else {
        Address::Account(a.into())
    }
}

impl Step {
    fn new(f: &Function, args: Vec<ScVal>, shown: Option<&str>) -> Self {
        Step {
            label: match shown {
                Some(v) => format!("{}({v})", f.name),
                None => f.name.clone(),
            },
            function: f.name.clone(),
            args,
        }
    }
}

/// The switch goes first: a changed delay counts only for an upgrade started after it.
fn join(start: &[Step], switch: Option<&Step>, second: &Step) -> Vec<Step> {
    switch
        .into_iter()
        .chain(start)
        .chain([second])
        .cloned()
        .collect()
}

fn run<T: Transport>(
    rpc: &Rpc<T>,
    instance: &Instance,
    steps: &[Step],
) -> Result<Simulation, Error> {
    let bad = |what: &str| Error::Unexpected(format!("cannot encode {what} for a batch"));
    let list = |v: Vec<ScVal>| -> Result<ScVal, Error> {
        Ok(ScVal::Vec(Some(v.try_into().map_err(|_| bad("list"))?)))
    };
    let target = ScVal::Address(crate::assets::sc_address(&instance.contract)?);
    let calls = steps
        .iter()
        .map(|s| {
            let name = ScSymbol(s.function.as_str().try_into().map_err(|_| bad("name"))?);
            list(vec![
                target.clone(),
                ScVal::Symbol(name),
                list(s.args.clone())?,
            ])
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let args = vec![list(vec![])?, list(calls)?, ScVal::Bool(false)];
    Ok(rpc.simulate_nested(&envelope(SIMULATION_SOURCE, BATCH, "batch", args)?)?)
}

/// Who to pass as the caller. A role whose name matches the parameter comes first, so
/// `emergency_admin` is tried with `EmergencyAdmin` before any other role.
fn callers<'a>(
    f: &Function,
    candidates: &'a [(String, Address)],
    signer: Option<&'a Address>,
) -> Vec<Option<&'a Address>> {
    let Some(param) = f
        .inputs
        .iter()
        .find(|i| i.ty == "Address" && is_caller_param(&i.name))
    else {
        return vec![None];
    };
    let plain = |s: &str| s.replace('_', "").to_ascii_lowercase();
    let mut order: Vec<&(String, Address)> = candidates.iter().collect();
    order.sort_by_key(|(path, _)| plain(path) != plain(&param.name));
    let mut out: Vec<Option<&Address>> = Vec::new();
    for a in signer.into_iter().chain(order.into_iter().map(|(_, a)| a)) {
        if !out.contains(&Some(a)) {
            out.push(Some(a));
        }
    }
    // the first step's signer leads for the second step, the matching role for a switch
    out.truncate(if signer.is_some() { 1 } else { 10 });
    out
}

fn is_delay(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["delay", "wait", "timelock", "time_lock", "period"]
        .iter()
        .any(|w| n.contains(w))
}

/// Calls that might remove the wait: anything that turns a setting on or off, and anything
/// that sets a delay, tried at zero. The likeliest names come first.
fn switches(
    functions: &[(Function, Category)],
    instance: &Instance,
    wasm_hash: Option<&str>,
    candidates: &[(String, Address)],
) -> Vec<Step> {
    let mut found: Vec<(u8, Step)> = Vec::new();
    for (f, cat) in functions {
        if *cat == Category::ReplaceCode {
            continue;
        }
        let mut values: Vec<(usize, ScVal, &str)> = Vec::new();
        for (i, input) in f.inputs.iter().enumerate() {
            let sets_delay = is_delay(&input.name) || is_delay(&f.name);
            match input.ty.as_str() {
                "bool" => {
                    values.push((i, ScVal::Bool(true), "true"));
                    values.push((i, ScVal::Bool(false), "false"));
                }
                "u64" if sets_delay => values.push((i, ScVal::U64(0), "0")),
                "u32" if sets_delay => values.push((i, ScVal::U32(0), "0")),
                _ => {}
            }
        }
        let rank = if f.name.contains("emergency") {
            0
        } else if is_delay(&f.name) {
            1
        } else {
            2
        };
        for (i, value, shown) in values {
            for caller in callers(f, candidates, None) {
                if let Some(mut args) = synth_args(f, instance, wasm_hash, caller) {
                    args[i] = value.clone();
                    found.push((rank, Step::new(f, args, Some(shown))));
                }
            }
        }
    }
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, s)| s).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Executable, Leaf, LeafValue};
    use lever_rpc::keys;
    use lever_wasm::spec::Input;
    use serde_json::{json, Value};
    use std::sync::Mutex;
    use stellar_xdr::{
        ContractEvent, ContractEventBody, ContractEventType, ContractEventV0, DiagnosticEvent,
        ExtensionPoint, HostFunction, InvokeContractArgs, Limits, OperationBody, ReadXdr,
        SorobanAddressCredentials, SorobanAuthorizationEntry, SorobanAuthorizedFunction,
        SorobanAuthorizedInvocation, SorobanCredentials, TransactionEnvelope, WriteXdr,
    };

    const ADMIN: &str = "GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER";
    const EMERGENCY: &str = "GCGZ6E5RBUKLNB4VZ5RC65C4QMBSBJ3COVRRJCWAMCXJC36LB7YYWEKM";
    const HASH: &str = "0101010101010101010101010101010101010101010101010101010101010101";

    fn me() -> String {
        let id = stellar_strkey::Contract([4; 32]).to_string();
        id.as_str().to_string()
    }

    /// A made-up contract with a wait, run call by call as the batch asks.
    #[derive(Default)]
    struct Chain {
        /// `set_emergency_mode(true)` removes the wait.
        emergency_skips: bool,
        /// `set_delay(0)` is accepted and removes the wait.
        delay_can_be_zero: bool,
        /// Nothing enforces the wait at all.
        no_wait: bool,
        /// An upgrade was scheduled earlier.
        scheduled: bool,
        /// This network has no batch contract.
        no_batch: bool,
        /// The network reports the replacement for some other contract.
        replaces_another: bool,
        batches: Mutex<Vec<Vec<String>>>,
    }

    impl Chain {
        fn play(&self, calls: &[(String, Vec<ScVal>)]) -> Result<(Vec<String>, bool), String> {
            let (mut open, mut started) = (self.no_wait, self.scheduled);
            let (mut signers, mut replaced) = (vec![], false);
            let on = |args: &[ScVal]| args.contains(&ScVal::Bool(true));
            let who = |args: &[ScVal]| match &args[0] {
                ScVal::Address(a) => Address::from(a).to_string(),
                _ => panic!(),
            };
            for (name, args) in calls {
                match name.as_str() {
                    "set_emergency_mode" => {
                        if who(args) != EMERGENCY {
                            return Err("not the emergency admin".into());
                        }
                        signers.push(EMERGENCY);
                        open = on(args) && self.emergency_skips;
                    }
                    "set_delay" => {
                        if !self.delay_can_be_zero {
                            return Err("delay too short".into());
                        }
                        signers.push(ADMIN);
                        open = args[0] == ScVal::U64(0);
                    }
                    "commit_upgrade" => {
                        signers.push(ADMIN);
                        started = true;
                    }
                    "apply_upgrade" => {
                        if !started || !open {
                            return Err("too early".into());
                        }
                        signers.push(ADMIN);
                        replaced = true;
                    }
                    "next_upgrade" => {}
                    flag if flag.starts_with("set_flag") => {}
                    other => panic!("unexpected call {other}"),
                }
            }
            Ok((signers.into_iter().map(String::from).collect(), replaced))
        }
    }

    fn auth(who: &str) -> String {
        SorobanAuthorizationEntry {
            credentials: SorobanCredentials::Address(SorobanAddressCredentials {
                address: crate::assets::sc_address(&address(who)).unwrap(),
                nonce: 0,
                signature_expiration_ledger: 0,
                signature: ScVal::Void,
            }),
            root_invocation: SorobanAuthorizedInvocation {
                function: SorobanAuthorizedFunction::ContractFn(InvokeContractArgs {
                    contract_address: crate::assets::sc_address(&address(&me())).unwrap(),
                    function_name: "x".try_into().unwrap(),
                    args: Default::default(),
                }),
                sub_invocations: Default::default(),
            },
        }
        .to_xdr_base64(Limits::none())
        .unwrap()
    }

    fn update_event(contract: &str) -> String {
        let topics = vec![ScVal::Symbol("executable_update".try_into().unwrap())];
        DiagnosticEvent {
            in_successful_contract_call: true,
            event: ContractEvent {
                ext: ExtensionPoint::V0,
                contract_id: Some(keys::contract_id(contract).unwrap()),
                type_: ContractEventType::System,
                body: ContractEventBody::V0(ContractEventV0 {
                    topics: topics.try_into().unwrap(),
                    data: ScVal::Void,
                }),
            },
        }
        .to_xdr_base64(Limits::none())
        .unwrap()
    }

    fn items(v: &ScVal) -> Vec<ScVal> {
        let ScVal::Vec(Some(v)) = v else { panic!() };
        v.to_vec()
    }

    /// The calls a simulated batch makes, in order.
    fn calls_in(body: &Value) -> Vec<(String, Vec<ScVal>)> {
        let b64 = body["params"]["transaction"].as_str().unwrap();
        let TransactionEnvelope::Tx(t) =
            TransactionEnvelope::from_xdr_base64(b64, Limits::none()).unwrap()
        else {
            panic!()
        };
        let OperationBody::InvokeHostFunction(op) = &t.tx.operations[0].body else {
            panic!()
        };
        let HostFunction::InvokeContract(call) = &op.host_function else {
            panic!()
        };
        assert_eq!(Address::from(&call.contract_address).as_str(), BATCH);
        items(&call.args[1])
            .iter()
            .map(|c| {
                let c = items(c);
                let ScVal::Symbol(name) = &c[1] else { panic!() };
                (name.to_utf8_string_lossy(), items(&c[2]))
            })
            .collect()
    }

    impl Transport for Chain {
        fn post(&self, _: &str, body: &Value) -> Result<Value, lever_rpc::Error> {
            assert_eq!(body["params"]["authMode"], "record_allow_nonroot");
            let calls = calls_in(body);
            let names = calls.iter().map(|(n, _)| n.clone()).collect();
            self.batches.lock().unwrap().push(names);
            let played = if self.no_batch {
                Err("no such contract".to_string())
            } else {
                self.play(&calls)
            };
            let result = match played {
                Err(e) => json!({ "error": e, "latestLedger": 9 }),
                Ok((signers, replaced)) => {
                    let of = if self.replaces_another {
                        BATCH.to_string()
                    } else {
                        me()
                    };
                    let events: Vec<String> =
                        replaced.then(|| update_event(&of)).into_iter().collect();
                    let auth: Vec<String> = signers.iter().map(|s| auth(s)).collect();
                    json!({ "results": [{ "auth": auth, "xdr": "AAAAAQ==" }], "events": events, "latestLedger": 9 })
                }
            };
            Ok(json!({ "result": result }))
        }
        fn get(&self, _: &str) -> Result<Option<Value>, lever_rpc::Error> {
            panic!("nothing here reads Horizon")
        }
    }

    fn function(name: &str, inputs: &[(&str, &str)]) -> Function {
        Function {
            name: name.into(),
            doc: String::new(),
            inputs: inputs
                .iter()
                .map(|(n, ty)| Input {
                    name: (*n).into(),
                    ty: (*ty).into(),
                })
                .collect(),
        }
    }

    fn functions() -> Vec<(Function, Category)> {
        let code = Category::ReplaceCode;
        vec![
            (function("next_upgrade", &[]), code),
            (
                function(
                    "commit_upgrade",
                    &[("admin", "Address"), ("hash", "BytesN<32>")],
                ),
                code,
            ),
            (function("apply_upgrade", &[("admin", "Address")]), code),
            (function("revert_upgrade", &[("admin", "Address")]), code),
            (
                function("set_delay", &[("value", "u64")]),
                Category::SetParameters,
            ),
            (
                function(
                    "set_emergency_mode",
                    &[("emergency_admin", "Address"), ("value", "bool")],
                ),
                Category::Pause,
            ),
        ]
    }

    const ROLES: [(&str, &str); 2] = [("Admin", ADMIN), ("EmergencyAdmin", EMERGENCY)];

    fn instance() -> Instance {
        Instance {
            contract: address(&me()),
            executable: Executable::Wasm { hash: HASH.into() },
            leaves: ROLES
                .iter()
                .map(|(p, a)| Leaf {
                    path: (*p).into(),
                    value: LeafValue::Address(address(a)),
                })
                .collect(),
            last_modified_ledger: 9,
        }
    }

    fn test_on(chain: &Chain) -> SkipTest {
        test_with(chain, functions())
    }

    fn test_with(chain: &Chain, functions: Vec<(Function, Category)>) -> SkipTest {
        let instance = instance();
        let candidates: Vec<(String, Address)> = ROLES
            .iter()
            .map(|(p, a)| (p.to_string(), address(a)))
            .collect();
        let first = (!chain.scheduled).then(|| (&functions[1].0, ADMIN));
        skip_test(
            &Rpc::new("http://rpc", chain),
            &instance,
            &functions,
            Some(HASH),
            &candidates,
            first,
        )
        .unwrap()
    }

    #[test]
    fn an_emergency_switch_that_removes_the_wait_is_found_with_everyone_who_signs() {
        let chain = Chain {
            emergency_skips: true,
            ..Default::default()
        };
        let t = test_on(&chain);
        assert_eq!(t.outcome, Outcome::Skipped);
        assert_eq!(
            t.steps,
            [
                "set_emergency_mode(true)",
                "commit_upgrade",
                "apply_upgrade"
            ]
        );
        assert_eq!(t.needs, [EMERGENCY, ADMIN]);
        // the matching role is tried first, so one attempt is enough: the first step alone, two
        // controls, then the skip
        let batches = chain.batches.lock().unwrap();
        assert_eq!(batches.len(), 4, "{batches:?}");
        assert_eq!(batches[3][0], "set_emergency_mode");
        assert_eq!(t.tried, ["set_emergency_mode(true)"]);
    }

    #[test]
    fn numbers_are_set_to_zero_only_when_they_are_delays() {
        let numbers = [
            ("set_fee", "value", "u32"),
            ("set_cap", "value", "u64"),
            ("set_period", "value", "u32"),
            ("set_config", "min_delay", "u64"),
        ];
        let functions: Vec<_> = numbers
            .iter()
            .map(|(f, arg, ty)| (function(f, &[(arg, ty)]), Category::SetParameters))
            .collect();
        let found = switches(&functions, &instance(), Some(HASH), &[]);
        let labels: Vec<&str> = found.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["set_period(0)", "set_config(0)"]);
        assert_eq!(found[0].args, [ScVal::U32(0)]);
        assert_eq!(found[1].args, [ScVal::U64(0)]);
    }

    #[test]
    fn the_caller_is_matched_to_the_argument_that_names_one() {
        let roles = vec![
            ("Market".to_string(), address(&me())),
            ("Guardian".to_string(), address(ADMIN)),
            ("Owner".to_string(), address(EMERGENCY)),
        ];
        // `market` is an address too, but not the caller
        let f = function("pause", &[("market", "Address"), ("owner", "Address")]);
        let order: Vec<&str> = callers(&f, &roles, None)
            .iter()
            .map(|a| a.unwrap().as_str())
            .collect();
        assert_eq!(order[0], EMERGENCY);
    }

    #[test]
    fn a_delay_that_can_be_set_to_zero_is_found() {
        let t = test_on(&Chain {
            delay_can_be_zero: true,
            ..Default::default()
        });
        assert_eq!(t.outcome, Outcome::Skipped);
        assert_eq!(t.steps, ["set_delay(0)", "commit_upgrade", "apply_upgrade"]);
        assert_eq!(t.needs, [ADMIN]);
    }

    #[test]
    fn a_wait_that_holds_is_refused_and_lists_what_was_tried() {
        let chain = Chain::default();
        let t = test_on(&chain);
        assert_eq!(t.outcome, Outcome::Refused);
        assert!(t.steps.is_empty() && t.needs.is_empty() && t.why.is_none());
        assert_eq!(
            t.tried,
            [
                "set_emergency_mode(true)",
                "set_emergency_mode(false)",
                "set_delay(0)"
            ]
        );
        // calling an upgrade off is never tried as a way to finish one
        let batches = chain.batches.lock().unwrap();
        assert!(!batches.iter().flatten().any(|c| c == "revert_upgrade"));
    }

    #[test]
    fn a_wait_nothing_enforces_is_reported_without_a_switch() {
        let t = test_on(&Chain {
            no_wait: true,
            ..Default::default()
        });
        assert_eq!(t.outcome, Outcome::Skipped);
        assert_eq!(t.steps, ["commit_upgrade", "apply_upgrade"]);
        assert!(t.tried.is_empty());
    }

    #[test]
    fn an_upgrade_already_scheduled_needs_only_the_switch_and_the_second_step() {
        let t = test_on(&Chain {
            scheduled: true,
            emergency_skips: true,
            ..Default::default()
        });
        assert_eq!(t.steps, ["set_emergency_mode(true)", "apply_upgrade"]);
    }

    #[test]
    fn a_batch_that_cannot_run_is_not_an_answer() {
        let t = test_on(&Chain {
            no_batch: true,
            emergency_skips: true,
            ..Default::default()
        });
        assert_eq!(t.outcome, Outcome::NotTested);
        assert!(t.why.unwrap().contains("batch"));
    }

    #[test]
    fn code_replaced_in_another_contract_does_not_count() {
        let t = test_on(&Chain {
            emergency_skips: true,
            replaces_another: true,
            ..Default::default()
        });
        assert_eq!(t.outcome, Outcome::Refused);
    }

    #[test]
    fn a_contract_with_too_many_switches_says_some_were_left_out() {
        let mut many = functions();
        for i in 0..MAX_ATTEMPTS {
            let flag = function(&format!("set_flag_{i}"), &[("on", "bool")]);
            many.push((flag, Category::Pause));
        }
        let t = test_with(&Chain::default(), many);
        assert_eq!(t.outcome, Outcome::Refused);
        assert_eq!(t.why.as_deref(), Some("stopped after 60 attempts"));
        // both roles for each side of the emergency switch, the delay, then flags up to the limit
        assert_eq!(t.tried.len(), 3 + (MAX_ATTEMPTS - 5));
    }

    const NOW: u64 = 1_798_286_450;

    /// A contract with an upgrade waiting: only the admin may schedule the next one.
    #[derive(Default)]
    struct Waiting {
        batches: Mutex<Vec<Vec<String>>>,
    }

    impl Transport for Waiting {
        fn post(&self, _: &str, body: &Value) -> Result<Value, lever_rpc::Error> {
            if body["method"] == "getLatestLedger" {
                return Ok(json!({ "result": { "closeTime": NOW.to_string() } }));
            }
            let calls = calls_in(body);
            let names = calls.iter().map(|(n, _)| n.clone()).collect();
            self.batches.lock().unwrap().push(names);
            let who = |args: &[ScVal]| match &args[0] {
                ScVal::Address(a) => Address::from(a).to_string(),
                _ => panic!(),
            };
            let result = if who(&calls[1].1) == ADMIN {
                let auth = [auth(&who(&calls[0].1)), auth(ADMIN)];
                json!({
                    "results": [{ "auth": auth, "xdr": "AAAAAQ==" }],
                    "stateChanges": [{ "key": "", "after": deadline(NOW + 259_200) }],
                    "latestLedger": 9
                })
            } else {
                json!({ "error": "not the admin", "latestLedger": 9 })
            };
            Ok(json!({ "result": result }))
        }
        fn get(&self, _: &str) -> Result<Option<Value>, lever_rpc::Error> {
            panic!("nothing here reads Horizon")
        }
    }

    fn deadline(at: u64) -> String {
        use stellar_xdr::{
            ContractDataDurability, ContractDataEntry, ContractExecutable, Hash, LedgerEntry,
            LedgerEntryData, LedgerEntryExt, ScContractInstance, ScMap, ScMapEntry,
        };
        let entry = ScMapEntry {
            key: ScVal::Symbol("UpgradeDeadline".try_into().unwrap()),
            val: ScVal::U64(at),
        };
        LedgerEntry {
            last_modified_ledger_seq: 9,
            data: LedgerEntryData::ContractData(ContractDataEntry {
                ext: ExtensionPoint::V0,
                contract: crate::assets::sc_address(&address(&me())).unwrap(),
                key: ScVal::LedgerKeyContractInstance,
                durability: ContractDataDurability::Persistent,
                val: ScVal::ContractInstance(ScContractInstance {
                    executable: ContractExecutable::Wasm(Hash([1; 32])),
                    storage: Some(ScMap(vec![entry].try_into().unwrap())),
                }),
            }),
            ext: LedgerEntryExt::V0,
        }
        .to_xdr_base64(Limits::none())
        .unwrap()
    }

    /// The waiting upgrade is called off by the emergency admin.
    fn restart_on(chain: &Waiting, functions: Vec<(Function, Category)>) -> Option<Restart> {
        let candidates: Vec<(String, Address)> = ROLES
            .iter()
            .map(|(p, a)| (p.to_string(), address(a)))
            .collect();
        let off = function("revert_upgrade", &[("admin", "Address")]);
        restart_test(
            &Rpc::new("http://rpc", chain),
            &instance(),
            &functions,
            Some(HASH),
            &candidates,
            (&off, EMERGENCY),
        )
        .unwrap()
    }

    #[test]
    fn scheduling_again_is_tried_with_every_role_not_only_who_called_it_off() {
        let chain = Waiting::default();
        let again = restart_on(&chain, functions()).unwrap();
        assert_eq!(again.function, "commit_upgrade");
        assert_eq!(again.needs, [EMERGENCY, ADMIN]);
        assert_eq!(again.wait.seconds, 259_200);
        assert_eq!(
            *chain.batches.lock().unwrap(),
            [["revert_upgrade", "commit_upgrade"]; 2]
        );
    }

    #[test]
    fn a_contract_with_no_call_that_schedules_is_not_asked() {
        let chain = Waiting::default();
        let others = functions()
            .into_iter()
            .filter(|(f, cat)| is_cancel(&f.name) || *cat != Category::ReplaceCode)
            .collect();
        assert!(restart_on(&chain, others).is_none());
        assert!(chain.batches.lock().unwrap().is_empty());
    }
}
