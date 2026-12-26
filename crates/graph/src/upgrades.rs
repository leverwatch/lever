//! Lever's answers checked against what really happened: every code replacement the RPC
//! still keeps, with the addresses whose authorization the transaction carried, next to
//! the signer Lever's own simulation names for that contract's upgrade function today.

use serde::Serialize;
use stellar_xdr::{Limits, OperationBody, ReadXdr, SorobanCredentials, TransactionEnvelope};

use lever_rpc::{Event, Horizon, Rpc, Transport};

use crate::{Address, Error};

#[derive(Debug, Serialize)]
pub struct Upgrade {
    pub contract: String,
    pub ledger: u32,
    pub tx: String,
    pub old: String,
    pub new: String,
    /// Addresses whose authorization the transaction carried: each Address credential in
    /// its auth entries, plus the source account where the source account authorized.
    pub authorized_by: Vec<String>,
    /// Contracts the transaction called directly.
    pub called: Vec<String>,
    /// Who Lever's simulation of the contract's code functions asks for, read now.
    pub named: Vec<String>,
    /// Addresses holding roles inside the named contracts, as Lever follows them.
    pub behind_named: Vec<String>,
    pub verdict: Verdict,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// An address Lever names authorized the upgrade.
    NamedAuthorized,
    /// The contract authorized its own upgrade (a smart account), as Lever names it.
    SelfAuthorized,
    /// The upgrade was made through the contract Lever names: the transaction called it (a
    /// vote, a proposal execution, a manager call), or a role holder inside it authorized.
    ThroughNamed,
    /// Lever named someone, and nobody it named is among the transaction's authorizers.
    NotNamed,
    /// Lever could not name a signer for this contract.
    NotChecked,
}

/// Every upgrade event from `start_ledger` to the latest ledger, paging until the cursor
/// reaches it: an empty page only means that stretch had none.
pub fn events<T: Transport>(rpc: &Rpc<T>, start_ledger: u32) -> Result<(Vec<Event>, u32), Error> {
    let mut page = rpc.upgrade_events(Some(start_ledger), None, 200)?;
    let mut latest = page.latest_ledger;
    let mut out = std::mem::take(&mut page.events);
    let mut cursor = page.cursor.clone();
    for _ in 0..500 {
        let Some(c) = cursor.clone() else { break };
        if crate::watch::cursor_ledger(&c).is_some_and(|l| l >= latest) {
            break;
        }
        let next = rpc.upgrade_events(None, Some(&c), 200)?;
        latest = next.latest_ledger;
        out.extend(next.events);
        if next.cursor.as_deref() == Some(c.as_str()) {
            break;
        }
        cursor = next.cursor;
    }
    Ok((out, latest))
}

/// The addresses whose authorization a transaction envelope carried, and the contracts it
/// called directly (each operation's contract, and each auth entry's root call).
pub fn authorizers(
    envelope_b64: &str,
    tx_source: &str,
) -> Result<(Vec<String>, Vec<String>), Error> {
    let env = TransactionEnvelope::from_xdr_base64(envelope_b64, Limits::none())
        .map_err(|e| Error::Unexpected(format!("envelope: {e}")))?;
    let ops = match &env {
        TransactionEnvelope::Tx(t) => t.tx.operations.to_vec(),
        TransactionEnvelope::TxFeeBump(f) => match &f.tx.inner_tx {
            stellar_xdr::FeeBumpTransactionInnerTx::Tx(t) => t.tx.operations.to_vec(),
        },
        TransactionEnvelope::TxV0(t) => t.tx.operations.to_vec(),
    };
    let mut out = Vec::new();
    let mut called: Vec<String> = Vec::new();
    let mut call = |a: &stellar_xdr::ScAddress| {
        let s = Address::from(a).to_string();
        if !called.contains(&s) {
            called.push(s);
        }
    };
    for op in ops {
        let source = op
            .source_account
            .as_ref()
            .map(muxed_to_g)
            .unwrap_or_else(|| tx_source.to_string());
        if let OperationBody::InvokeHostFunction(f) = &op.body {
            if let stellar_xdr::HostFunction::InvokeContract(c) = &f.host_function {
                call(&c.contract_address);
            }
            for a in f.auth.iter() {
                if let stellar_xdr::SorobanAuthorizedFunction::ContractFn(c) =
                    &a.root_invocation.function
                {
                    call(&c.contract_address);
                }
                for who in credential_addresses(&a.credentials, &source) {
                    if !out.contains(&who) {
                        out.push(who);
                    }
                }
            }
        }
    }
    Ok((out, called))
}

/// Every address a credential stands for: the address itself, and for Protocol 30's
/// credentials with delegates, each delegate that signed on its behalf.
pub fn credential_addresses(c: &SorobanCredentials, source: &str) -> Vec<String> {
    fn delegates(list: &[stellar_xdr::SorobanDelegateSignature], out: &mut Vec<String>) {
        for d in list {
            out.push(Address::from(&d.address).to_string());
            delegates(&d.nested_delegates, out);
        }
    }
    let mut out = Vec::new();
    match c {
        SorobanCredentials::SourceAccount => out.push(source.to_string()),
        SorobanCredentials::Address(a) | SorobanCredentials::AddressV2(a) => {
            out.push(Address::from(&a.address).to_string())
        }
        SorobanCredentials::AddressWithDelegates(w) => {
            out.push(Address::from(&w.address_credentials.address).to_string());
            delegates(&w.delegates, &mut out);
        }
    }
    out
}

fn muxed_to_g(m: &stellar_xdr::MuxedAccount) -> String {
    let key = match m {
        stellar_xdr::MuxedAccount::Ed25519(k) => k.0,
        stellar_xdr::MuxedAccount::MuxedEd25519(k) => k.ed25519.0,
    };
    stellar_strkey::ed25519::PublicKey(key)
        .to_string()
        .as_str()
        .to_string()
}

pub fn verdict(
    contract: &str,
    authorized_by: &[String],
    named: &[String],
    behind_named: &[String],
    called: &[String],
) -> Verdict {
    if named.is_empty() {
        return Verdict::NotChecked;
    }
    if authorized_by.iter().any(|a| a == contract) && named.iter().any(|n| n == contract) {
        return Verdict::SelfAuthorized;
    }
    if authorized_by.iter().any(|a| named.contains(a)) {
        return Verdict::NamedAuthorized;
    }
    if authorized_by.iter().any(|a| behind_named.contains(a))
        || called.iter().any(|c| c != contract && named.contains(c))
    {
        return Verdict::ThroughNamed;
    }
    Verdict::NotNamed
}

/// One event, with its transaction's authorizers read from Horizon.
pub fn upgrade<T: Transport>(
    horizon: &Horizon<T>,
    e: &Event,
    named: Result<(Vec<String>, Vec<String>), String>,
) -> Upgrade {
    let topic = |i: usize| {
        e.topics
            .get(i)
            .map(|t| crate::watch::decode_executable(t))
            .unwrap_or_default()
    };
    let ((authorized_by, called), tx_note) = match horizon.transaction(&e.tx_hash) {
        Ok(Some(t)) => match (t["envelope_xdr"].as_str(), t["source_account"].as_str()) {
            (Some(env), Some(src)) => match authorizers(env, src) {
                Ok(a) => (a, None),
                Err(err) => ((vec![], vec![]), Some(err.to_string())),
            },
            _ => (
                (vec![], vec![]),
                Some("transaction without an envelope".into()),
            ),
        },
        Ok(None) => (
            (vec![], vec![]),
            Some("Horizon has no such transaction".into()),
        ),
        Err(err) => (
            (vec![], vec![]),
            Some(format!("transaction not read: {err}")),
        ),
    };
    let ((named, behind_named), named_note) = match named {
        Ok(n) => (n, None),
        Err(err) => ((vec![], vec![]), Some(err)),
    };
    let v = if tx_note.is_some() {
        Verdict::NotChecked
    } else {
        verdict(&e.contract, &authorized_by, &named, &behind_named, &called)
    };
    Upgrade {
        contract: e.contract.clone(),
        ledger: e.ledger,
        tx: e.tx_hash.clone(),
        old: topic(1),
        new: topic(2),
        authorized_by,
        called,
        named,
        behind_named,
        verdict: v,
        note: tx_note.or(named_note),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdicts() {
        let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let none: &[String] = &[];
        let v = |a: &[&str], nm: &[&str], b: &[&str], c: &[&str]| {
            verdict("C1", &n(a), &n(nm), &n(b), &n(c))
        };
        assert_eq!(v(&["GA"], &["GA"], &[], &[]), Verdict::NamedAuthorized);
        assert_eq!(v(&["C1"], &["C1"], &[], &[]), Verdict::SelfAuthorized);
        assert_eq!(v(&["GB"], &["CX"], &["GB"], &[]), Verdict::ThroughNamed);
        // a voter's transaction to the governance contract Lever names
        assert_eq!(v(&["GV"], &["CG"], &[], &["CG"]), Verdict::ThroughNamed);
        // calling the upgraded contract itself proves nothing about who stands behind it
        assert_eq!(v(&["GV"], &["C1"], &[], &["C1"]), Verdict::NotNamed);
        assert_eq!(v(&["GB"], &["GA"], &[], &[]), Verdict::NotNamed);
        assert_eq!(
            verdict("C1", &n(&["GB"]), none, none, none),
            Verdict::NotChecked
        );
    }
}
