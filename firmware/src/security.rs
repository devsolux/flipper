//! Deterministic trust boundary. Model output is never authorization.
use crate::mcp::types::ToolDefinition;
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use subtle::ConstantTimeEq;

pub const FILE_ROOT: &str = "/ext/apps_data/flipper_mcp/files";
pub const READ_ONLY_TOOLS: &[&str] = &[
    "system_device_info",
    "system_power_info",
    "system_free",
    "system_uptime",
    "ble_info",
    "gpio_read",
    "storage_list",
    "storage_read",
    "storage_stat",
];

/// Token provisioning is local only; there is no network configuration endpoint.
pub fn validate_token(token: &str) -> Result<()> {
    ensure!(
        token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()),
        "token must contain exactly 64 hexadecimal characters (32 random bytes)"
    );
    Ok(())
}

pub fn authorized(header: Option<&str>, token: &str) -> bool {
    if validate_token(token).is_err() {
        return false;
    }
    let Some(actual) = header.and_then(|h| h.strip_prefix("Bearer ")) else {
        return false;
    };
    actual.as_bytes().ct_eq(token.as_bytes()).into()
}

/// Browser origins are unsupported, rather than implicitly trusted via wildcard CORS.
pub fn allowed_origin(origin: Option<&str>) -> bool {
    origin.is_none()
}

/// Turns a redirect into a failed connection. `status` is what ESP-IDF's WebSocket transport
/// returns: 0 when connected, negative for an error, or the HTTP status of a redirect.
pub fn refuse_redirect(status: i32) -> i32 {
    if (300..400).contains(&status) {
        -1
    } else {
        status
    }
}

#[derive(Clone, Default)]
pub struct ToolPolicy {
    allowed: BTreeSet<String>,
}

impl ToolPolicy {
    pub fn from_csv(value: &str) -> Result<Self> {
        ensure!(value.len() <= 1024, "allowed_tools is too long");
        let mut allowed = BTreeSet::new();
        for name in value.split(',').filter(|_| !value.is_empty()) {
            ensure!(
                !name.is_empty()
                    && name.len() <= 64
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "invalid tool name in allowlist"
            );
            ensure!(
                allowed.insert(name.to_string()),
                "duplicate tool in allowlist"
            );
        }
        Ok(Self { allowed })
    }
    pub fn permits(&self, name: &str) -> bool {
        READ_ONLY_TOOLS.contains(&name) || self.allowed.contains(name)
    }
    pub fn validate_names(&self, definitions: &[ToolDefinition]) -> Result<()> {
        for name in &self.allowed {
            ensure!(
                definitions.iter().any(|d| &d.name == name),
                "unknown or removed tool in allowlist: {name}"
            );
        }
        Ok(())
    }
}

pub fn validate_path(path: &str, allow_root: bool) -> Result<()> {
    ensure!(
        path.len() <= 200 && path.is_ascii(),
        "path must be ASCII and at most 200 bytes"
    );
    ensure!(
        path == FILE_ROOT && allow_root || path.starts_with(&format!("{FILE_ROOT}/")),
        "path must stay inside the MCP files directory"
    );
    ensure!(
        !path.ends_with('/') && !path.contains("//"),
        "path must be canonical"
    );
    ensure!(
        path.split('/').skip(1).all(|part| !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))),
        "invalid path component"
    );
    Ok(())
}

/// Normalize the schema once; the registry publishes and enforces the same contract.
pub fn harden_definition(tool: &mut ToolDefinition) {
    tool.input_schema["additionalProperties"] = json!(false);
    if let Some(props) = tool
        .input_schema
        .get_mut("properties")
        .and_then(Value::as_object_mut)
    {
        for (name, field) in props {
            if field["type"] == "string" {
                field["maxLength"] = json!(if name == "data" { 256 } else { 200 });
                field["minLength"] = json!(if name == "data" { 0 } else { 1 });
            }
            match name.as_str() {
                "pin" => {
                    field["enum"] = json!(["PA7", "PA6", "PA4", "PB3", "PB2", "PC3", "PC1", "PC0"])
                }
                "duration" => {
                    field["minimum"] = json!(100);
                    field["maximum"] = json!(10000);
                }
                "mode" if tool.name == "gpio_mode" => field["enum"] = json!(["0", "1"]),
                "frequency" if tool.name.starts_with("subghz_") => {
                    field["minimum"] = json!(300_000_000);
                    field["maximum"] = json!(928_000_000);
                }
                "frequency" if tool.name == "ir_tx_raw" => {
                    field["minimum"] = json!(10000);
                    field["maximum"] = json!(56000);
                }
                "duty_cycle" => {
                    field["minimum"] = json!(0.01);
                    field["maximum"] = json!(0.99);
                }
                "text" => field["maxLength"] = json!(200),
                "name" if tool.name == "ble_hid_start" => {
                    field["maxLength"] = json!(8);
                    field["default"] = json!("FlpMCP");
                }
                "protocol" => field["maxLength"] = json!(31),
                _ => {}
            }
            if name == "path" || name == "file" {
                field["description"] = json!(format!(
                    "Canonical ASCII path under {FILE_ROOT}; no spaces or traversal"
                ));
            }
        }
    }
}

/// This intentionally implements only the schema keywords used by our fixed built-ins.
/// New schema keywords require validator support and regression tests, not silent bypass.
pub fn validate_arguments(tool: &ToolDefinition, args: &Value) -> Result<()> {
    let obj = args
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("arguments must be an object"))?;
    let props = tool.input_schema["properties"]
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("invalid tool schema"))?;
    if let Some(required) = tool.input_schema["required"].as_array() {
        for key in required {
            let key = key
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("invalid required key"))?;
            ensure!(obj.contains_key(key), "missing required parameter: {key}");
        }
    }
    for (key, value) in obj {
        let schema = props
            .get(key)
            .ok_or_else(|| anyhow::anyhow!("unknown parameter: {key}"))?;
        let valid = match schema["type"].as_str() {
            Some("string") => value.is_string(),
            Some("integer") => value.as_i64().is_some() || value.as_u64().is_some(),
            Some("number") => value.as_f64().map(|n| n.is_finite()).unwrap_or(false),
            Some("boolean") => value.is_boolean(),
            _ => false,
        };
        ensure!(valid, "wrong type for parameter: {key}");
        if let Some(choices) = schema["enum"].as_array() {
            ensure!(
                choices.contains(value),
                "invalid value for parameter: {key}"
            );
        }
        if let Some(number) = value.as_f64() {
            if let Some(min) = schema["minimum"].as_f64() {
                ensure!(number >= min, "{key} below minimum");
            }
            if let Some(max) = schema["maximum"].as_f64() {
                ensure!(number <= max, "{key} above maximum");
            }
        }
        if let Some(text) = value.as_str() {
            let min = schema["minLength"].as_u64().unwrap_or(0) as usize;
            let max = schema["maxLength"].as_u64().unwrap_or(200) as usize;
            ensure!(
                text.len() >= min && text.len() <= max,
                "{key} exceeds byte length bounds"
            );
            if tool.name == "storage_write" && key == "data" {
                ensure!(!text.contains('\0'), "NUL is unsupported in text files");
            } else {
                ensure!(
                    text.is_ascii() && !text.bytes().any(|b| b.is_ascii_control() || b == b'|'),
                    "{key} contains unsupported characters"
                );
                // No argument/flag smuggling through unquoted command fields.
                let permits_spaces = (tool.name == "ir_tx_raw" && key == "timings")
                    || (tool.name == "ble_hid_type" && key == "text");
                ensure!(
                    permits_spaces || !text.contains(' '),
                    "spaces are unsupported in {key}"
                );
                ensure!(
                    !text.starts_with('-') && !text.contains(" --"),
                    "option injection in {key}"
                );
                ensure!(
                    !text.contains(['\'', '"', ';', '`']),
                    "unsupported delimiter in {key}"
                );
            }
            if key == "path" || key == "file" {
                validate_path(
                    text,
                    tool.name == "storage_list" || tool.name == "storage_stat",
                )?;
            }
        }
    }
    if let Some(frequency) = args.get("frequency").and_then(Value::as_u64)
        && tool.name.starts_with("subghz_")
    {
        ensure!(
            (300_000_000..=348_000_000).contains(&frequency)
                || (387_000_000..=464_000_000).contains(&frequency)
                || (779_000_000..=928_000_000).contains(&frequency),
            "frequency outside hardware range"
        );
    }
    if tool.name == "ir_tx_raw" {
        let timings = args["timings"].as_str().unwrap_or("");
        let mut count = 0;
        let mut total: u64 = 0;
        for item in timings.split(' ') {
            let n: u32 = item
                .parse()
                .map_err(|_| anyhow::anyhow!("invalid IR timing"))?;
            ensure!((1..=100_000).contains(&n), "IR timing out of range");
            total += u64::from(n);
            count += 1;
        }
        ensure!(
            count > 0 && count <= 128 && total <= 1_000_000,
            "IR frame exceeds bounds"
        );
    }
    if tool.name == "ble_beacon" {
        let data = args["data"].as_str().unwrap_or("");
        ensure!(
            data.len() <= 62
                && data.len().is_multiple_of(2)
                && data.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid BLE payload"
        );
        if let Some(mac) = args.get("mac").and_then(Value::as_str) {
            ensure!(
                mac.len() == 17
                    && mac.split(':').count() == 6
                    && mac
                        .split(':')
                        .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_hexdigit())),
                "invalid BLE address"
            );
        }
    }
    if tool.name == "ble_hid_type" {
        let text = args["text"].as_str().unwrap_or("");
        let delay = args.get("delay").and_then(Value::as_u64).unwrap_or(30);
        ensure!(
            text.len() as u64 * (2 * delay + 5) <= 10_000,
            "typing duration exceeds 10 seconds"
        );
    }
    if tool.name == "ble_hid_mouse" {
        ensure!(
            args.get("action").is_none() || args.get("button").is_some(),
            "action requires button"
        );
    }
    for key in ["address", "command", "key"] {
        if (tool.name == "ir_tx" || tool.name == "subghz_tx") && args.get(key).is_some() {
            let text = args[key].as_str().unwrap_or("");
            let hex = text.trim_prefix("0x");
            let max_digits = if tool.name == "ir_tx" { 8 } else { 16 };
            if hex.is_empty()
                || hex.len() > max_digits
                || !hex.bytes().all(|b| b.is_ascii_hexdigit())
            {
                bail!("invalid hex value: {key}");
            }
        }
    }
    Ok(())
}
