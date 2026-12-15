//! Local session inbox service used by the opt-in desktop pilot.

pub mod client;
pub mod wire;

#[cfg(feature = "service")]
mod bindings;
#[cfg(feature = "service")]
mod delivery;
#[cfg(feature = "service")]
pub mod http;
#[cfg(feature = "service")]
mod messages;
#[cfg(feature = "service")]
mod store;
#[cfg(feature = "service")]
pub use store::{Store, new_capability, sha256};
