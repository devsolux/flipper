use anyhow::Result;
use esp_idf_svc::mdns::EspMdns;

pub fn start_mdns(hostname: &str) -> Result<EspMdns> {
    let mut mdns = EspMdns::take()?;
    mdns.set_hostname(hostname)?;
    mdns.set_instance_name("Flipper MCP")?;
    mdns.add_service(
        None,
        "_http",
        "_tcp",
        8080,
        &[
            ("service", "flipper-mcp"),
            ("version", crate::VERSION),
            ("path", "/mcp"),
        ],
    )?;
    Ok(mdns)
}
