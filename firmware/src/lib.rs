//! Host-testable protocol and policy shared by the embedded server and relay.
pub mod config;
pub mod log_buffer;
pub mod marauder;
pub mod mcp;
pub mod modules;
pub mod retry;
pub mod security;
pub mod uart;

#[cfg(target_os = "espidf")]
pub mod tunnel;
#[cfg(target_os = "espidf")]
pub mod wifi;

#[cfg(esp_idf_lwip_ipv6)]
compile_error!("IPv6 would expose the HTTP server; keep CONFIG_LWIP_IPV6=n in sdkconfig.defaults");

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PROTOCOL_VERSION: &str = "2026-07-28";
pub const MAX_REQUEST_BYTES: usize = 16 * 1024;
pub const MAX_RESPONSE_BYTES: usize = 64 * 1024;
