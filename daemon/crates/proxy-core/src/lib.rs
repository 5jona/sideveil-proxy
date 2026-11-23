//! Platform-agnostic ClashMeta (Mihomo) subscription parsing, runtime config synthesis,
//! persistent state management, and JSON-RPC 2.0 contracts for SideVeil Proxy.

pub mod config_gen;
pub mod generated;
pub mod groups;
pub mod rpc;
pub mod state;
pub mod subscription;
pub mod types;

pub use crate::generated::constants::defaults::{
    DEFAULT_AUTO_UPDATE_HOURS, DEFAULT_CONTROLLER_PORT, DEFAULT_DELAY_TEST_URL,
    DEFAULT_DELAY_TIMEOUT_MS, DEFAULT_MIXED_PORT, DEFAULT_OPENCLASH_PORT, PLUGIN_ID,
};
