//! The map of who can change, pause or drain a contract.

mod address;
pub mod instance;

pub use address::Address;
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
