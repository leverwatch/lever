//! The map of who can change, pause or drain a contract.

pub mod account;
pub mod activity;
mod adapters;
mod address;
pub mod assets;
pub mod behind;
pub mod callers;
pub mod census;
pub mod declarations;
pub mod freeze;
pub mod holder;
pub mod instance;
pub mod manifest;
pub mod pending;
pub mod report;
pub mod skip;
pub mod upgrades;
pub mod value;
pub mod watch;

pub use account::{AccountControl, Control};
pub use address::Address;
pub use holder::{CodeSource, ContractKind, DirCode, Holder, Resolver, RpcCode};
pub use instance::{fetch_instance, Executable, Instance, Leaf, LeafValue};
pub use lever_wasm::Category;
pub use report::{ContractReport, SCHEMA_VERSION};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Rpc(#[from] lever_rpc::Error),
    #[error("{0} has no contract instance on the ledger (wrong network, or archived)")]
    NoInstance(String),
    #[error("unexpected ledger data for {0}")]
    Unexpected(String),
}
