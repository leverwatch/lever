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
