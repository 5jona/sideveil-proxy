//! Platform-agnostic ClashMeta (Mihomo) subscription parsing, runtime config synthesis,
//! persistent state management, and JSON-RPC 2.0 contracts for SideVeil Proxy.

pub mod config_gen;
pub mod groups;
pub mod rpc;
pub mod state;
pub mod subscription;
pub mod types;

pub const PLUGIN_ID: &str = "sideveil.proxy";
pub const DEFAULT_MIXED_PORT: u16 = 7890;
pub const DEFAULT_CONTROLLER_PORT: u16 = 19090;
pub const DEFAULT_DELAY_TEST_URL: &str = "http://www.gstatic.com/generate_204";
pub const DEFAULT_DELAY_TIMEOUT_MS: u32 = 3000;
