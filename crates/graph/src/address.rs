use std::fmt;

use stellar_xdr::{PublicKey, ScAddress};

/// An address as people read it: G... for accounts, C... for contracts.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Address {
    Account(String),
    Contract(String),
    /// Muxed accounts, claimable balances and liquidity pools can appear in
    /// ScAddress too; none of them can hold admin power, so we only label them.
    Other(String),
}

impl Address {
    pub fn as_str(&self) -> &str {
        match self {
            Address::Account(s) | Address::Contract(s) | Address::Other(s) => s,
        }
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<&ScAddress> for Address {
    fn from(a: &ScAddress) -> Self {
        match a {
            ScAddress::Account(acc) => {
                let PublicKey::PublicKeyTypeEd25519(k) = &acc.0;
                Address::Account(
                    stellar_strkey::ed25519::PublicKey(k.0)
                        .to_string()
                        .as_str()
                        .to_string(),
                )
            }
            ScAddress::Contract(c) => Address::Contract(
                stellar_strkey::Contract(c.0 .0)
                    .to_string()
                    .as_str()
                    .to_string(),
            ),
            other => Address::Other(format!("{other:?}")),
        }
    }
}
