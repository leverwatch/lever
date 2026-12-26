use serde::Deserialize;

use crate::{Error, Transport};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Thresholds {
    #[serde(rename = "low_threshold")]
    pub low: u8,
    #[serde(rename = "med_threshold")]
    pub med: u8,
    #[serde(rename = "high_threshold")]
    pub high: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Signer {
    pub key: String,
    pub weight: u8,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AccountFlags {
    pub auth_required: bool,
    pub auth_revocable: bool,
    pub auth_immutable: bool,
    pub auth_clawback_enabled: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Account {
    #[serde(rename = "account_id")]
    pub id: String,
    pub thresholds: Thresholds,
    pub signers: Vec<Signer>,
    pub flags: AccountFlags,
    pub home_domain: Option<String>,
    pub last_modified_ledger: u32,
}

pub struct Horizon<T> {
    url: String,
    transport: T,
}

impl<T: Transport> Horizon<T> {
    pub fn new(url: impl Into<String>, transport: T) -> Self {
        Self {
            url: url.into().trim_end_matches('/').to_string(),
            transport,
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// Close time of the newest ledger Horizon has ingested (RFC 3339), and the oldest
    /// ledger it still keeps history for: public Horizon drops older history.
    pub fn history_range(&self) -> Result<(String, u32), Error> {
        let url = format!("{}/", self.url);
        let v = self.transport.get(&url)?.unwrap_or_default();
        match (
            v["history_latest_ledger_closed_at"].as_str(),
            v["history_elder_ledger"].as_u64(),
        ) {
            (Some(t), Some(l)) => Ok((t.to_string(), l as u32)),
            _ => Err(Error::Json {
                url,
                message: "no history_latest_ledger_closed_at or history_elder_ledger".into(),
            }),
        }
    }

    /// One page of an account's operations, newest first, starting after `cursor`.
    /// Horizon lists operations the account took part in, not only those it sent.
    pub fn operations(
        &self,
        id: &str,
        cursor: Option<&str>,
        limit: u32,
    ) -> Result<Vec<serde_json::Value>, Error> {
        stellar_strkey::ed25519::PublicKey::from_string(id)
            .map_err(|_| Error::Address(id.to_string()))?;
        let mut url = format!(
            "{}/accounts/{id}/operations?order=desc&limit={limit}",
            self.url
        );
        if let Some(c) = cursor {
            url.push_str(&format!("&cursor={c}"));
        }
        let Some(v) = self.transport.get(&url)? else {
            return Ok(Vec::new());
        };
        v["_embedded"]["records"]
            .as_array()
            .cloned()
            .ok_or(Error::Json {
                url,
                message: "no _embedded.records".into(),
            })
    }

    /// One transaction as Horizon returns it, including `envelope_xdr`.
    pub fn transaction(&self, hash: &str) -> Result<Option<serde_json::Value>, Error> {
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::Address(hash.to_string()));
        }
        self.transport
            .get(&format!("{}/transactions/{hash}", self.url))
    }

    /// `Ok(None)` when the account does not exist (never funded, or merged).
    pub fn account(&self, id: &str) -> Result<Option<Account>, Error> {
        stellar_strkey::ed25519::PublicKey::from_string(id)
            .map_err(|_| Error::Address(id.to_string()))?;
        let url = format!("{}/accounts/{id}", self.url);
        match self.transport.get(&url)? {
            None => Ok(None),
            Some(v) => serde_json::from_value(v)
                .map(Some)
                .map_err(|e| Error::Json {
                    url,
                    message: e.to_string(),
                }),
        }
    }
}
