//! Separate-MCU diagnostics. No raw command passthrough or RF job execution.
use anyhow::{ensure, Result};
use serde_json::Value;
use std::time::{Duration, Instant};

pub trait LineIo: Send {
    fn write(&mut self, bytes: &[u8]) -> Result<()>;
    fn read_line(&mut self, timeout_ms: u32) -> Result<Option<String>>;
}
pub trait MarauderDevice: Send {
    fn protocol_info(&mut self) -> Result<Value>;
}
pub struct MarauderAdapter<T> {
    io: T,
    sequence: u32,
}
impl<T: LineIo> MarauderAdapter<T> {
    pub fn new(io: T) -> Self {
        Self { io, sequence: 0 }
    }
}
/// protocolinfo reports maintenance capabilities, NOT the complete radio feature set.
pub fn parse_protocol_info(line: &str, transaction: &str) -> Result<Option<Value>> {
    // Serial.print("> ") has no newline and may prefix the next machine response.
    let line = line.strip_prefix("> ").unwrap_or(line);
    let Some(payload) = line.strip_prefix("@MARAUDER:") else {
        return Ok(None);
    };
    ensure!(payload.len() <= 4096, "Marauder response exceeds bounds");
    let value: Value = serde_json::from_str(payload)?;
    if value["tx"].as_str() != Some(transaction) {
        return Ok(None);
    }
    ensure!(
        value["protocol"] == 1 && value["command"] == "protocolinfo",
        "unsupported machine protocol"
    );
    ensure!(
        value["status"] == "success" && value["code"] == "OK",
        "Marauder reported failure"
    );
    ensure!(
        value["firmware"].as_str().is_some()
            && value["capabilities"]
                .as_array()
                .is_some_and(|a| a.iter().all(Value::is_string)),
        "incomplete protocolinfo response"
    );
    Ok(Some(value))
}
impl<T: LineIo> MarauderDevice for MarauderAdapter<T> {
    fn protocol_info(&mut self) -> Result<Value> {
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("transaction counter exhausted; restart adapter"))?;
        let transaction = format!("fmcp-{}", self.sequence);
        self.io
            .write(format!("protocolinfo --machine {transaction}\n").as_bytes())?;
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut received = 0;
        while Instant::now() < deadline {
            if let Some(line) = self.io.read_line(100)? {
                received += line.len();
                ensure!(received <= 16 * 1024, "Marauder output exceeds bounds");
                if let Some(value) = parse_protocol_info(&line, &transaction)? {
                    return Ok(value);
                }
            }
        }
        anyhow::bail!("Marauder protocol probe timed out; no command fallback was executed")
    }
}
