//! What a new build of a contract can do that the running code cannot.
//!
//! Names come from the contract spec; reach comes from the instructions. From each exported
//! function the call graph is followed to the host functions it can get to. An indirect call is
//! taken to reach every function placed in a table, so "cannot reach" holds and "can reach" may
//! be broader than what the code does in practice.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use wasmparser::{ElementItems, ExternalKind, Operator, Parser, Payload, TypeRef};

use crate::{analyze, host, privilege, Category, Error, Function, Power};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The running code can never replace itself; the new build can.
    BecameReplaceable,
    /// A function that can reach the host call replacing the contract's code, and could not before.
    CodeFunctionAdded,
    /// A function that looks like an admin action and was not there, or did nothing, before.
    AdminFunctionAdded,
    /// A function that could ask for a signature and no longer can.
    AuthRemoved,
    /// A function that changes something without asking for a signature, and was not there or could
    /// change nothing before.
    UnsignedFunctionAdded,
    /// The build can deploy contracts, upload Wasm or publish shared code, and could not before.
    HostPowerAdded,
    /// The new build cannot replace itself, so no later upgrade is possible.
    BecameFixed,
    /// A function that used to change something and now cannot, such as one made to always fail.
    Disabled,
    FunctionAdded,
    FunctionRemoved,
    SignatureChanged,
}

impl Kind {
    /// Worth stopping a release for until someone has looked at it.
    pub fn adds_power(self) -> bool {
        matches!(
            self,
            Kind::BecameReplaceable
                | Kind::CodeFunctionAdded
                | Kind::AdminFunctionAdded
                | Kind::AuthRemoved
                | Kind::UnsignedFunctionAdded
                | Kind::HostPowerAdded
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub kind: Kind,
    /// What to pass to `--allow` to accept it. A function that never asks for a signature has its
    /// own ID, so accepting `upgrade` does not accept an `upgrade` anyone can call.
    pub id: String,
    pub function: Option<String>,
    pub text: String,
}

/// The host powers one exported function can get to.
#[derive(Default)]
struct Reach {
    /// By plain calls only.
    direct: Vec<Power>,
    /// Also through any function placed in a table.
    any: Vec<Power>,
    /// It can write or delete stored data, create or change code, or call another contract.
    /// Without that a function only reads or fails, so a missing signature check is harmless.
    acts: bool,
}

/// Host calls in the ledger module that only read, or only pay to keep data alive.
const LEDGER_READS: &[&str] = &["0", "1", "7", "8", "9", "a", "b", "c", "d", "f", "g"];

/// Unknown ledger calls count as acting, so a newer protocol cannot slip one past.
fn acts(module: &str, code: &str) -> bool {
    module == "d" || (module == "l" && !LEDGER_READS.contains(&code))
}

struct Build {
    functions: BTreeMap<String, Function>,
    admin: BTreeMap<String, Category>,
    reach: BTreeMap<String, Reach>,
    replaces_itself: bool,
    powers: Vec<&'static (Power, &'static str, &'static str)>,
}

/// Powers over other contracts' code: the ID to accept each, and what it means.
const HOST_POWERS: &[(Power, &str, &str)] = &[
    (
        Power::DeployContracts,
        "deploy-contracts",
        "deploy other contracts",
    ),
    (
        Power::PublishExecutableRefs,
        "publish-code",
        "publish code that other contracts run",
    ),
    (
        Power::UploadWasm,
        "upload-code",
        "upload new code to the ledger",
    ),
];

impl Build {
    fn read(wasm: &[u8]) -> Result<Build, Error> {
        let facts = analyze(wasm)?;
        let reach = reach(wasm)?;
        let mut functions: BTreeMap<String, Function> = facts
            .functions()?
            .into_iter()
            .map(|f| (f.name.clone(), f))
            .collect();
        // an exported function missing from the spec can still be called
        for name in reach.keys() {
            functions.entry(name.clone()).or_insert_with(|| Function {
                name: name.clone(),
                inputs: vec![],
                doc: String::new(),
            });
        }
        // the constructor runs once, when the contract is created, so an upgrade never calls it
        functions.retain(|n, _| n != "__constructor" && reach.contains_key(n));
        // toolchains export a do-nothing "_" to mark the module as a contract
        functions.retain(|n, _| n != "_" || reach[n].acts);
        let mut admin: BTreeMap<String, Category> = facts
            .privileged()?
            .into_iter()
            .map(|(f, c)| (f.name, c))
            .collect();
        for (n, f) in &functions {
            if !admin.contains_key(n) {
                if let Some(c) = privilege::classify(f, facts.can_replace_own_code()) {
                    admin.insert(n.clone(), c);
                }
            }
        }
        admin.retain(|n, _| functions.contains_key(n) && reach[n].acts);
        Ok(Build {
            functions,
            admin,
            reach,
            replaces_itself: facts.can_replace_own_code(),
            powers: HOST_POWERS.iter().filter(|p| facts.has(p.0)).collect(),
        })
    }

    /// The function can change something and never asks for a signature itself. The network calls
    /// `__check_auth` to check signatures, so it is never asked for one.
    fn unsigned(&self, function: &str) -> bool {
        let r = &self.reach[function];
        function != "__check_auth" && r.acts && !r.any.contains(&Power::RequireAuth)
    }

    /// (by plain calls, by any call)
    fn replaces_code(&self, function: &str) -> (bool, bool) {
        self.reach.get(function).map_or((false, false), |r| {
            let has = |p: &[Power]| p.contains(&Power::ReplaceOwnCode);
            (has(&r.direct), has(&r.any))
        })
    }
}

pub fn signature(f: &Function) -> String {
    let args: Vec<String> = f
        .inputs
        .iter()
        .map(|i| format!("{}: {}", i.name, i.ty))
        .collect();
    format!("{}({})", f.name, args.join(", "))
}

/// Everything the new build changes about what the contract can do, new powers first.
pub fn compare(running: &[u8], new: &[u8]) -> Result<Vec<Change>, Error> {
    let (old, new) = (Build::read(running)?, Build::read(new)?);
    let mut out = Vec::new();
    let mut add = |kind, id: String, function: Option<&str>, text: String| {
        out.push(Change {
            kind,
            id,
            function: function.map(str::to_string),
            text,
        })
    };
    if new.replaces_itself && !old.replaces_itself {
        add(
            Kind::BecameReplaceable,
            "replace-code".into(),
            None,
            "the running code can never be replaced; the new build can replace itself".into(),
        );
    }
    if old.replaces_itself && !new.replaces_itself {
        add(
            Kind::BecameFixed,
            "fixed".into(),
            None,
            "the new build cannot replace its own code, so this would be the last upgrade".into(),
        );
    }
    for p in &new.powers {
        if !old.powers.iter().any(|q| q.0 == p.0) {
            add(
                Kind::HostPowerAdded,
                p.1.into(),
                None,
                format!("the new build can {}", p.2),
            );
        }
    }
    for (name, f) in &new.functions {
        let sig = signature(f);
        let before = old.functions.get(name);
        let (id, unsigned) = if new.unsigned(name) {
            (
                format!("{name}:unsigned"),
                "; it never asks for a signature itself",
            )
        } else {
            (name.clone(), "")
        };
        let acts = new.reach[name].acts;
        let acted = before.is_some() && old.reach[name].acts;
        let asked = before.is_some() && old.reach[name].any.contains(&Power::RequireAuth);
        let (now, then) = (new.replaces_code(name), old.replaces_code(name));
        if (now.0 && !then.0) || (now.1 && !then.1) {
            let verb = if before.is_some() {
                "now can"
            } else {
                "is new and can"
            };
            add(
                Kind::CodeFunctionAdded,
                id.clone(),
                Some(name),
                format!("{sig} {verb} replace the contract's code{unsigned}"),
            );
        } else if let (Some(c), None) = (new.admin.get(name), old.admin.get(name)) {
            add(
                Kind::AdminFunctionAdded,
                id.clone(),
                Some(name),
                format!(
                    "{sig} looks like a new admin action: by its name it {}{unsigned}",
                    c.label()
                ),
            );
        } else if new.unsigned(name) && !acted && !asked {
            let verb = if before.is_some() {
                "now can"
            } else {
                "is new and can"
            };
            add(
                Kind::UnsignedFunctionAdded,
                id.clone(),
                Some(name),
                format!("{sig} {verb} change data or call other contracts{unsigned}"),
            );
        } else if before.is_none() {
            add(Kind::FunctionAdded, id.clone(), Some(name), sig.clone());
        }
        if let Some(b) = before {
            if acted && !acts {
                add(
                    Kind::Disabled,
                    name.clone(),
                    Some(name),
                    format!("{sig} can no longer change anything"),
                );
            }
            if asked && new.unsigned(name) {
                add(
                    Kind::AuthRemoved,
                    id,
                    Some(name),
                    format!("{sig} could ask for a signature before; the new build never does"),
                );
            }
            if b.inputs != f.inputs {
                add(
                    Kind::SignatureChanged,
                    name.clone(),
                    Some(name),
                    format!("{} became {sig}", signature(b)),
                );
            }
        }
    }
    for (name, f) in &old.functions {
        if !new.functions.contains_key(name) {
            add(
                Kind::FunctionRemoved,
                name.clone(),
                Some(name),
                signature(f),
            );
        }
    }
    out.sort_by_key(|c| (!c.kind.adds_power(), c.kind as u8));
    Ok(out)
}

/// For every exported function, the host powers its instructions can get to.
fn reach(wasm: &[u8]) -> Result<BTreeMap<String, Reach>, Error> {
    let bad = |e: wasmparser::BinaryReaderError| Error::Parse(e.to_string());
    let mut imports: Vec<(Option<Power>, bool)> = Vec::new();
    let mut exports: Vec<(String, u32)> = Vec::new();
    let mut table: BTreeSet<u32> = BTreeSet::new();
    // per defined function: direct callees, and whether it makes an indirect call
    let mut bodies: Vec<(BTreeSet<u32>, bool)> = Vec::new();
    for payload in Parser::new(0).parse_all(wasm) {
        match payload.map_err(bad)? {
            Payload::ImportSection(r) => {
                for i in r {
                    let i = i.map_err(bad)?;
                    if matches!(i.ty, TypeRef::Func(_)) {
                        let power = host::lookup(i.module, i.name).and_then(|f| f.power);
                        imports.push((power, acts(i.module, i.name)));
                    }
                }
            }
            Payload::ExportSection(r) => {
                for e in r {
                    let e = e.map_err(bad)?;
                    if e.kind == ExternalKind::Func {
                        exports.push((e.name.to_string(), e.index));
                    }
                }
            }
            Payload::ElementSection(r) => {
                for e in r {
                    match e.map_err(bad)?.items {
                        ElementItems::Functions(f) => {
                            for i in f {
                                table.insert(i.map_err(bad)?);
                            }
                        }
                        ElementItems::Expressions(_, x) => {
                            for expr in x {
                                for op in expr.map_err(bad)?.get_operators_reader() {
                                    if let Operator::RefFunc { function_index } = op.map_err(bad)? {
                                        table.insert(function_index);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Payload::CodeSectionEntry(body) => {
                let (mut calls, mut indirect) = (BTreeSet::new(), false);
                for op in body.get_operators_reader().map_err(bad)? {
                    match op.map_err(bad)? {
                        Operator::Call { function_index }
                        | Operator::ReturnCall { function_index } => {
                            calls.insert(function_index);
                        }
                        Operator::RefFunc { function_index } => {
                            table.insert(function_index);
                        }
                        Operator::CallIndirect { .. }
                        | Operator::ReturnCallIndirect { .. }
                        | Operator::CallRef { .. }
                        | Operator::ReturnCallRef { .. } => indirect = true,
                        _ => {}
                    }
                }
                bodies.push((calls, indirect));
            }
            _ => {}
        }
    }
    let walk = |start: u32, through_tables: bool| {
        let (mut seen, mut queue) = (BTreeSet::from([start]), vec![start]);
        let (mut found, mut acts) = (Vec::new(), false);
        while let Some(i) = queue.pop() {
            let i = i as usize;
            if let Some((power, act)) = imports.get(i) {
                found.extend(*power);
                acts |= act;
                continue;
            }
            let Some((calls, indirect)) = bodies.get(i - imports.len()) else {
                continue;
            };
            let from_tables = table.iter().filter(|_| *indirect && through_tables);
            for next in calls.iter().chain(from_tables) {
                if seen.insert(*next) {
                    queue.push(*next);
                }
            }
        }
        (found, acts)
    };
    Ok(exports
        .into_iter()
        .map(|(name, start)| {
            let (any, acts) = walk(start, true);
            let reach = Reach {
                direct: walk(start, false).0,
                any,
                acts,
            };
            (name, reach)
        })
        .collect())
}
