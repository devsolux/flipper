use super::streamable::start_http_server;
use crate::mcp::McpServer;
use anyhow::Result;
use esp_idf_svc::http::server::EspHttpServer;
use std::sync::Arc;

pub struct HttpServerManager {
    server: Option<EspHttpServer<'static>>,
    mcp_server: Arc<McpServer>,
    token: String,
}
impl HttpServerManager {
    pub fn new(mcp_server: Arc<McpServer>, token: String) -> Self {
        Self {
            server: None,
            mcp_server,
            token,
        }
    }
    pub fn start(&mut self) -> Result<()> {
        if self.server.is_none() {
            self.server = Some(start_http_server(
                self.mcp_server.clone(),
                self.token.clone(),
            )?);
        }
        self.mcp_server.set_enabled(true);
        Ok(())
    }
    pub fn stop(&mut self) {
        self.mcp_server.set_enabled(false); // Also denies new operations received via relay.
        self.server.take();
    }
    pub fn restart(&mut self) -> Result<()> {
        self.stop();
        self.start()
    }
    pub fn is_running(&self) -> bool {
        self.server.is_some()
    }
}
