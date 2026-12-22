//! Powers manifests: what a protocol says about its own controls, checked
//! against what Lever reads from the chain.
//!
//! SDF's DeFi security standards ask protocols to publish "every privileged
//! role" and upgrade path on a public risk page. A manifest is the
//! machine-readable form of those statements. The checker gives each claim a
//! verdict and lists powers seen on chain that the manifest does not mention.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MANIFEST_VERSION: u32 = 1;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Manifest {
    pub manifest: u32,
    pub protocol: String,
    /// Who wrote it. Examples drafted from public docs must say so.
    pub author: String,
    pub network: String,
    pub contracts: Vec<ContractClaims>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ContractClaims {
    pub id: String,
    pub name: String,
    pub claims: Vec<Claim>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Source {
    pub quote: String,
    pub url: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Claim {
    /// Whether anyone can replace the contract's code.
    ReplaceableCode { value: bool, source: Option<Source> },
    /// Whether the contract has admin functions that pause or restrict use.
    Pausable { value: bool, source: Option<Source> },
    /// A role at a storage path, optionally with its holder and signing rule.
    Role {
        path: String,
        address: Option<String>,
        keys_needed: Option<u64>,
        of: Option<u64>,
        source: Option<Source>,
    },
    /// No address can act as admin (none stored, or every one locked).
    NoActiveRoles { source: Option<Source> },
    /// Every role needs at least this many keys to act.
    MinKeys { value: u64, source: Option<Source> },
    /// A delay the protocol states; recorded, not checked from storage.
    Delay {
        what: String,
        seconds: u64,
        source: Option<Source>,
    },
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Matches,
    Differs,
    /// The report does not hold what is needed to judge it.
    CannotCheck,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClaimResult {
    pub contract: String,
    pub claim: String,
    pub observed: String,
    pub verdict: Verdict,
}

#[derive(Debug, Clone, Serialize)]
pub struct CheckResult {
    pub protocol: String,
    pub author: String,
    pub results: Vec<ClaimResult>,
    /// Powers seen on chain that the manifest does not mention.
    pub unclaimed: Vec<String>,
}

fn held_summary(h: &Value) -> String {
    match h["kind"].as_str() {
        Some("keys") => {
            let of = h["of"].as_u64().unwrap_or(0);
            format!(
                "{} of {of} key{}",
                h["needed"],
                if of == 1 { "" } else { "s" }
            )
        }
        Some("contract") => match keys_behind(h) {
            Some(n) => format!(
                "a contract whose owner needs {n} key{}",
                if n == 1 { "" } else { "s" }
            ),
            None => "a contract".into(),
        },
        Some("locked") => "locked: no keys can sign".into(),
        Some(k) => k.replace('_', " "),
        None => "unknown".into(),
    }
}

/// A pending role holds no power yet; a locked or missing account cannot sign.
fn can_act(role: &Value) -> bool {
    role["pending"] != true
        && !matches!(
            role["held_by"]["kind"].as_str(),
            Some("locked") | Some("missing_account")
        )
}

/// Keys that must sign for a holder: its own, or those of the single owner of
/// an owner-controlled contract. `None` when that cannot be read from the report.
fn keys_behind(h: &Value) -> Option<u64> {
    match h["kind"].as_str()? {
        "keys" => h["needed"].as_u64(),
        "contract" if h["contract_kind"] == "ownable" => {
            let inner = h["inner"].as_array()?;
            match inner.as_slice() {
                [only]
                    if only["path"]
                        .as_str()?
                        .to_ascii_lowercase()
                        .ends_with("owner") =>
                {
                    keys_behind(&only["held_by"])
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn replaceable(report: &Value) -> Option<bool> {
    match report["code"]["kind"].as_str()? {
        "wasm" => report["code"]["can_replace_own_code"].as_bool(),
        "external_ref" => Some(true),
        "stellar_asset" => Some(false),
        _ => None,
    }
}

fn verdict(ok: bool) -> Verdict {
    if ok {
        Verdict::Matches
    } else {
        Verdict::Differs
    }
}

/// Checks a manifest against reports keyed by contract ID.
pub fn check(m: &Manifest, reports: &std::collections::HashMap<String, Value>) -> CheckResult {
    let mut results = Vec::new();
    let mut unclaimed = Vec::new();
    for c in &m.contracts {
        let label = format!("{} ({})", c.name, c.id);
        let Some(r) = reports.get(&c.id) else {
            results.push(ClaimResult {
                contract: label,
                claim: "all claims".into(),
                observed: "no report for this contract".into(),
                verdict: Verdict::CannotCheck,
            });
            continue;
        };
        let roles = r["roles"].as_array().cloned().unwrap_or_default();
        let mut claimed_paths = Vec::new();
        let mut claimed_code = false;
        let mut claimed_pause = false;
        for claim in &c.claims {
            let (text, observed, v) = match claim {
                Claim::ReplaceableCode { value, .. } => {
                    claimed_code = true;
                    let o = replaceable(r);
                    (
                        format!("code can be replaced: {value}"),
                        o.map_or("unknown".into(), |b| format!("code can be replaced: {b}")),
                        o.map_or(Verdict::CannotCheck, |b| verdict(b == *value)),
                    )
                }
                Claim::Pausable { value, .. } => {
                    claimed_pause = true;
                    let has = r["admin_functions"]
                        .as_array()
                        .is_some_and(|fs| fs.iter().any(|f| f["category"] == "pause"));
                    (
                        format!("pausable: {value}"),
                        format!("pause-like admin functions present: {has}"),
                        verdict(has == *value),
                    )
                }
                Claim::Role {
                    path,
                    address,
                    keys_needed,
                    of,
                    ..
                } => {
                    claimed_paths.push(path.clone());
                    match roles.iter().find(|x| x["path"] == path.as_str()) {
                        None => (
                            format!("role {path}"),
                            "no role at that path".into(),
                            Verdict::Differs,
                        ),
                        Some(x) => {
                            let h = &x["held_by"];
                            let addr_ok =
                                address.as_ref().is_none_or(|a| x["address"] == a.as_str());
                            let keys_ok =
                                keys_needed.is_none_or(|k| h["needed"].as_u64() == Some(k));
                            let of_ok = of.is_none_or(|k| h["of"].as_u64() == Some(k));
                            let mut want = format!("role {path}");
                            if let Some(a) = address {
                                want.push_str(&format!(" held by {a}"));
                            }
                            if let (Some(k), Some(n)) = (keys_needed, of) {
                                want.push_str(&format!(", {k} of {n} keys"));
                            }
                            (
                                want,
                                format!(
                                    "{} held by {}, {}",
                                    path,
                                    x["address"].as_str().unwrap_or("?"),
                                    held_summary(h)
                                ),
                                verdict(addr_ok && keys_ok && of_ok),
                            )
                        }
                    }
                }
                Claim::NoActiveRoles { .. } => {
                    claimed_paths.extend(
                        roles
                            .iter()
                            .filter_map(|x| x["path"].as_str().map(str::to_string)),
                    );
                    let active: Vec<String> = roles
                        .iter()
                        .filter(|x| can_act(x))
                        .filter_map(|x| x["path"].as_str().map(str::to_string))
                        .collect();
                    (
                        "no role can act".into(),
                        if active.is_empty() {
                            "no role can act".into()
                        } else {
                            format!("roles that can act: {}", active.join(", "))
                        },
                        verdict(active.is_empty()),
                    )
                }
                Claim::MinKeys { value, .. } => {
                    let mut weak = Vec::new();
                    let mut unknown = Vec::new();
                    for x in roles.iter().filter(|x| can_act(x)) {
                        let path = x["path"].as_str().unwrap_or("?");
                        match keys_behind(&x["held_by"]) {
                            Some(n) if n < *value => {
                                weak.push(format!("{path} ({})", held_summary(&x["held_by"])))
                            }
                            Some(_) => {}
                            None => unknown.push(path.to_string()),
                        }
                    }
                    let observed = if !weak.is_empty() {
                        format!("below it: {}", weak.join(", "))
                    } else if !unknown.is_empty() {
                        format!("keys not resolved for: {}", unknown.join(", "))
                    } else {
                        "all roles meet it".into()
                    };
                    let v = if !weak.is_empty() {
                        Verdict::Differs
                    } else if !unknown.is_empty() {
                        Verdict::CannotCheck
                    } else {
                        Verdict::Matches
                    };
                    (
                        format!("every role needs at least {value} keys"),
                        observed,
                        v,
                    )
                }
                Claim::Delay { what, seconds, .. } => (
                    format!("{what} waits {seconds} seconds"),
                    "delays are not read from storage generically".into(),
                    Verdict::CannotCheck,
                ),
            };
            results.push(ClaimResult {
                contract: label.clone(),
                claim: text,
                observed,
                verdict: v,
            });
        }
        if !claimed_code && replaceable(r) == Some(true) {
            unclaimed.push(format!("{label}: code can be replaced"));
        }
        if !claimed_pause
            && r["admin_functions"]
                .as_array()
                .is_some_and(|fs| fs.iter().any(|f| f["category"] == "pause"))
        {
            unclaimed.push(format!("{label}: has pause-like admin functions"));
        }
        for x in &roles {
            let path = x["path"].as_str().unwrap_or("?").to_string();
            if !claimed_paths.contains(&path) && can_act(x) {
                unclaimed.push(format!(
                    "{label}: role {path} ({})",
                    held_summary(&x["held_by"])
                ));
            }
        }
    }
    CheckResult {
        protocol: m.protocol.clone(),
        author: m.author.clone(),
        results,
        unclaimed,
    }
}
