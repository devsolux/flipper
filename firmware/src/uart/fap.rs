use super::framing::{MAX_LINE_BYTES, encode_payload, parse_reply};
use super::{protocol::FlipperProtocol, transport::UartTransport};
use anyhow::{Result, ensure};
use std::time::{Duration, Instant};

pub enum FapMessage {
    Cmd(String),
    Config(String),
    Ping,
}
pub struct FapProtocol {
    transport: UartTransport,
    pending: Vec<String>,
    sequence: u32,
    quarantined: bool,
}
impl FapProtocol {
    pub fn new(transport: UartTransport) -> Self {
        Self {
            transport,
            pending: Vec::new(),
            sequence: 0,
            quarantined: false,
        }
    }
    fn push(&self, line: &str) {
        if line.len() <= MAX_LINE_BYTES && !line.contains(['\r', '\n']) {
            if self
                .transport
                .write_raw(format!("{line}\n").as_bytes())
                .is_err()
            {
                log::warn!("UART status delivery failed");
            }
        }
    }
    pub fn push_status(&self, pairs: &str) {
        self.push(&format!("STATUS|{pairs}"));
    }
    pub fn push_log(&self, message: &str) {
        self.push(&format!("LOG|{}", encode_payload(message)));
    }
    pub fn push_tools(&self, names: &[String]) {
        self.push(&format!("TOOLS|{}", names.join(",")));
    }
    pub fn push_ack(&self, command: &str, result: &str) {
        self.push(&format!(
            "ACK|cmd={}|result={}",
            encode_payload(command),
            encode_payload(result)
        ));
    }
    pub fn push_pong(&self) {
        self.push("PONG|1.0.0");
    }
    pub fn poll_messages(&mut self) -> Vec<FapMessage> {
        let mut lines: Vec<_> = self.pending.drain(..).collect();
        for _ in 0..16 {
            match self.transport.read_line(10) {
                Ok(Some(line)) => lines.push(line),
                Ok(None) => break,
                Err(_) => {
                    log::warn!("Invalid UART control frame discarded");
                    break;
                }
            }
        }
        lines
            .into_iter()
            .filter_map(|line| {
                if let Some(value) = line.strip_prefix("CMD|") {
                    if value.len() <= 32
                        && value.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                    {
                        return Some(FapMessage::Cmd(value.to_string()));
                    }
                } else if let Some(value) = line.strip_prefix("CONFIG|") {
                    return Some(FapMessage::Config(value.to_string()));
                } else if line == "PING|1.0.0" {
                    return Some(FapMessage::Ping);
                }
                None
            })
            .collect()
    }
    fn exchange(&mut self, kind: &str, payload: &str, timeout: Duration) -> Result<String> {
        ensure!(
            !self.quarantined,
            "ADAPTER_DESYNCHRONIZED: restart board and companion app; execution outcome was uncertain"
        );
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("UART sequence exhausted"))?;
        let id = self.sequence;
        let frame = format!("{kind}|{id}|{payload}");
        ensure!(
            frame.len() <= MAX_LINE_BYTES && !frame.contains(['\r', '\n', '\0']),
            "UART command exceeds framing limits"
        );
        if let Err(error) = self.transport.write_raw(format!("{frame}\n").as_bytes()) {
            self.quarantined = true;
            return Err(error);
        }
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let millis = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .clamp(1, 100) as u32;
            let line = match self.transport.read_line(millis) {
                Ok(Some(line)) => line,
                Ok(None) => continue,
                Err(error) => {
                    self.quarantined = true;
                    return Err(error);
                }
            };
            match parse_reply(&line, id) {
                Ok(Some((true, value))) => return Ok(value),
                Ok(Some((false, error))) => anyhow::bail!("Device rejected operation: {error}"),
                Err(error) => {
                    self.quarantined = true;
                    return Err(error);
                }
                Ok(None) => {
                    if (line.starts_with("CMD|")
                        || line.starts_with("CONFIG|")
                        || line == "PING|1.0.0")
                        && self.pending.len() < 4
                    {
                        self.pending.push(line);
                    }
                }
            }
        }
        self.quarantined = true;
        anyhow::bail!("DEVICE_TIMEOUT: operation outcome unknown; no retry performed")
    }
}
impl FlipperProtocol for FapProtocol {
    fn execute_command(&mut self, command: &str) -> Result<String> {
        self.execute_command_with_timeout(command, 12_000)
    }
    fn execute_command_with_timeout(&mut self, command: &str, timeout_ms: u32) -> Result<String> {
        ensure!(
            !command.contains(['|', '\r', '\n', '\0']),
            "invalid command framing"
        );
        self.exchange(
            "CLI",
            command,
            Duration::from_millis(u64::from(timeout_ms.clamp(100, 35_000))),
        )
    }
    fn write_file(&mut self, path: &str, content: &str) -> Result<()> {
        crate::security::validate_path(path, false)?;
        ensure!(
            content.len() <= 256 && !content.contains('\0'),
            "text content exceeds limits"
        );
        self.exchange(
            "WRITE_FILE",
            &format!("{}|{}", path, encode_payload(content)),
            Duration::from_secs(5),
        )?;
        Ok(())
    }
}
