use anyhow::{Context, Result};
use flipper_mcp_relay::{AppState, Config, router};
use std::net::SocketAddr;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter("flipper_mcp_relay=info")
        .init();
    let required = |key: &str| {
        std::env::var(key)
            .with_context(|| format!("Required environment variable {key} is missing"))
    };
    let state = AppState::new(Config {
        client_token: required("FLIPPER_MCP_CLIENT_TOKEN")?,
        device_token: required("FLIPPER_MCP_DEVICE_TOKEN")?,
        device_id: std::env::var("FLIPPER_MCP_DEVICE_ID").unwrap_or_else(|_| "flipper-mcp".into()),
    })?;
    let bind: SocketAddr = std::env::var("FLIPPER_MCP_BIND")
        .unwrap_or_else(|_| "127.0.0.1:9090".into())
        .parse()
        .context("Invalid bind address")?;
    anyhow::ensure!(
        bind.ip().is_loopback()
            || std::env::var("FLIPPER_MCP_ALLOW_NETWORK_BIND").as_deref() == Ok("true"),
        "Non-loopback binding requires explicit FLIPPER_MCP_ALLOW_NETWORK_BIND=true and an isolated TLS reverse proxy"
    );
    let listener = tokio::net::TcpListener::bind(bind).await?;
    tracing::info!(%bind, "Flipper MCP relay 1.0.0; single-device mode");
    axum::serve(listener, router(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
