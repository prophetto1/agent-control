//! Local session inbox service used by the opt-in desktop pilot.

mod bindings;
pub mod client;
mod delivery;
pub mod http;
mod messages;
mod store;
pub mod wire;

pub use store::{Store, new_capability, sha256};
