//! Transport-neutral management API for ProxyCrab.

mod agents;
pub mod bundle;
pub mod changes;
pub mod clash_subscription;
pub mod dto;
pub mod http;
pub mod manager;
pub mod permission;
pub mod session_page;
pub mod session_share;
pub mod skill_install;

pub use manager::{MitmManager, ProxyCrabManager, validate_filter_dsl};
pub use proxy_crab_mitm::asset;
