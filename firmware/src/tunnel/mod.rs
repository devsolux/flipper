#[cfg(esp_idf_comp_espressif__esp_websocket_client_enabled)]
pub mod client;
#[cfg(any(esp_idf_comp_mdns_enabled, esp_idf_comp_espressif__mdns_enabled))]
pub mod mdns;
use crate::mcp::McpServer;
use std::{
    any::Any,
    sync::{atomic::AtomicBool, Arc},
};

pub fn start_mdns_if_available(hostname: &str) -> Option<Box<dyn Any + Send + 'static>> {
    #[cfg(any(esp_idf_comp_mdns_enabled, esp_idf_comp_espressif__mdns_enabled))]
    match mdns::start_mdns(hostname) {
        Ok(handle) => return Some(Box::new(handle)),
        Err(_) => log::warn!("mDNS unavailable"),
    }
    let _ = hostname;
    None
}
pub fn start_tunnel_if_available(
    url: &str,
    token: &str,
    device: &str,
    server: Arc<McpServer>,
    connected: Arc<AtomicBool>,
) {
    if url.is_empty() {
        return;
    }
    #[cfg(esp_idf_comp_espressif__esp_websocket_client_enabled)]
    {
        if client::start_tunnel(
            url.to_owned(),
            token.to_owned(),
            device.to_owned(),
            server.clone(),
            connected.clone(),
        )
        .is_err()
        {
            log::warn!("Tunnel thread could not start");
        }
    }
    #[cfg(not(esp_idf_comp_espressif__esp_websocket_client_enabled))]
    log::warn!("Relay configured but WebSocket component is not built");
    let _ = (token, device, server, connected);
}
