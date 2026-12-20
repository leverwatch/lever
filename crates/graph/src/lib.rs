//! The map of who can change, pause or drain a contract.

pub mod account;
mod address;
pub mod holder;
pub mod instance;

pub use account::{AccountControl, Control};
pub use address::Address;
pub use holder::{CodeSource, ContractKind, Holder, Resolver};
pub use instance::{fetch_instance, Executable, Instance, Leaf, LeafValue};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Rpc(#[from] lever_rpc::Error),
    #[error("{0} has no contract instance on the ledger (wrong network, or archived)")]
    NoInstance(String),
    #[error("unexpected ledger data for {0}")]
    Unexpected(String),
}
