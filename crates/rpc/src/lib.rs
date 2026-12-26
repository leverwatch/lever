//! Reads from Stellar RPC and Horizon.
//!
//! Every network call goes through a [`Transport`], so the same code runs live,
//! records fixtures, or replays them offline for tests and the judge demo.

mod error;
mod horizon;
pub mod keys;
mod rpc;
mod transport;

pub use error::Error;
pub use horizon::{Account, AccountFlags, Horizon, Signer, Thresholds};
pub use rpc::{Entry, Event, EventPage, Rpc, Simulation, StateChange, MAX_KEYS_PER_REQUEST};
pub use transport::{FixtureTransport, HttpTransport, Transport};

pub const MAINNET_PASSPHRASE: &str = "Public Global Stellar Network ; September 2015";
pub const TESTNET_PASSPHRASE: &str = "Test SDF Network ; September 2015";
