use crate::security::{validate_token, ToolPolicy};
use anyhow::{ensure, Result};

// Deliberately no Debug: this structure owns credentials.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    pub wifi_ssid: String,
    pub wifi_password: String,
    pub uart_baud_rate: u32,
    pub device_name: String,
    pub relay_url: String,
    pub wifi_auth: String,
    pub api_token: String,
    pub allowed_tools: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            wifi_ssid: String::new(),
            wifi_password: String::new(),
            uart_baud_rate: 115_200,
            device_name: "flipper-mcp".to_string(),
            relay_url: String::new(),
            wifi_auth: String::new(),
            api_token: String::new(),
            allowed_tools: String::new(),
        }
    }
}
impl Settings {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.uart_baud_rate == 115_200,
            "UART baud rate must match companion protocol"
        );
        ensure!(self.wifi_ssid.len() <= 32, "SSID exceeds 32 bytes");
        ensure!(
            self.wifi_password.is_empty()
                || (8..=63).contains(&self.wifi_password.len())
                || self.wifi_password.len() == 64
                    && self.wifi_password.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid WiFi password length"
        );
        ensure!(
            !self.device_name.is_empty()
                && self.device_name.len() <= 63
                && self
                    .device_name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !self.device_name.starts_with('-')
                && !self.device_name.ends_with('-'),
            "invalid device name"
        );
        ensure!(
            ["", "wpa2", "wpa3", "wpa2wpa3", "open"].contains(&self.wifi_auth.as_str()),
            "invalid WiFi authentication mode"
        );
        ensure!(
            self.wifi_auth.is_empty() || self.wifi_auth == "open" || !self.wifi_password.is_empty(),
            "secured WiFi requires a password"
        );
        ensure!(
            self.wifi_auth != "open" || self.wifi_password.is_empty(),
            "open WiFi cannot have a password"
        );
        ensure!(
            self.relay_url.is_empty()
                || (self.relay_url.starts_with("wss://")
                    && self.relay_url.ends_with("/tunnel")
                    && self.relay_url.len() <= 128
                    && self.relay_url.is_ascii()
                    && !self
                        .relay_url
                        .bytes()
                        .any(|b| b.is_ascii_whitespace() || b"@?#|\\".contains(&b))),
            "relay must be a wss:// URL ending in /tunnel, without credentials, query or fragment"
        );
        if !self.api_token.is_empty() {
            validate_token(&self.api_token)?;
        }
        let policy = ToolPolicy::from_csv(&self.allowed_tools)?;
        let definitions: Vec<_> = crate::modules::builtin::register_all()
            .iter()
            .flat_map(|m| m.tools())
            .collect();
        policy.validate_names(&definitions)?;
        Ok(())
    }
    pub fn ready(&self) -> bool {
        !self.wifi_ssid.is_empty()
            && validate_token(&self.api_token).is_ok()
            && self.validate().is_ok()
    }
    /// Apply atomically. Values are wire-decoded and passwords keep whitespace.
    pub fn merge_from_pipe_pairs(&mut self, payload: &str) -> Result<()> {
        let mut next = self.clone();
        let mut seen = std::collections::BTreeSet::new();
        for pair in payload.split('|') {
            let (key, value) = pair
                .split_once('=')
                .ok_or_else(|| anyhow::anyhow!("malformed config field"))?;
            ensure!(seen.insert(key), "duplicate config key");
            let value = crate::uart::framing::decode_payload(value)?;
            ensure!(
                !value.bytes().any(|b| b.is_ascii_control()),
                "control character in config"
            );
            match key {
                "ssid" => next.wifi_ssid = value,
                "password" => next.wifi_password = value,
                "device" => next.device_name = value,
                "relay" => next.relay_url = value,
                "wifi_auth" => next.wifi_auth = value,
                "token" => next.api_token = value,
                "allowed_tools" => next.allowed_tools = value,
                _ => anyhow::bail!("unknown config key"),
            }
        }
        next.validate()?;
        *self = next;
        Ok(())
    }
}
