use serde_json::{Value, json};

use crate::mcp::types::{ToolDefinition, ToolResult};
use crate::modules::traits::FlipperModule;
use crate::uart::FlipperProtocol;

pub struct SubGhzModule;

impl FlipperModule for SubGhzModule {
    fn name(&self) -> &str {
        "subghz"
    }

    fn description(&self) -> &str {
        "Sub-GHz radio transmit, receive, and replay (315/433/868 MHz, CC1101)"
    }

    fn tools(&self) -> Vec<ToolDefinition> {
        vec![
            ToolDefinition {
                name: "subghz_tx".to_string(),
                description: "Transmit a Sub-GHz signal with the specified protocol, key, and frequency. Supports static protocols such as Princeton and CAME. Each hex digit of the key counts as 4 bits, so key lengths that are not a multiple of 4 bits (for example 10-bit Linear) are rejected."
                    .to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "protocol": { "type": "string", "description": "Protocol name (e.g. 'Princeton', 'CAME')" },
                        "key": { "type": "string", "description": "Key/data to transmit (hex string, e.g. '000001' for 24 bits)" },
                        "frequency": { "type": "integer", "description": "Frequency in Hz (e.g. 433920000 for 433.92 MHz)" }
                    },
                    "required": ["protocol", "key", "frequency"]
                }),
            },
            ToolDefinition {
                name: "subghz_rx".to_string(),
                description: "Listen for Sub-GHz signals at the specified frequency and decode any recognized protocols. Returns the first decoded signal or times out."
                    .to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "frequency": { "type": "integer", "description": "Frequency in Hz (e.g. 433920000)" },
                        "duration": { "type": "integer", "description": "Listen duration in ms (100-10000, default 5000)", "minimum": 100, "maximum": 10000, "default": 5000 }
                    },
                    "required": ["frequency"]
                }),
            },
        ]
    }

    fn execute(&self, tool: &str, args: &Value, protocol: &mut dyn FlipperProtocol) -> ToolResult {
        let command = match tool {
            "subghz_tx" => {
                let protocol_name = args.get("protocol").and_then(|v| v.as_str());
                let key = args.get("key").and_then(|v| v.as_str());
                let frequency = args.get("frequency").and_then(|v| v.as_i64());
                match (protocol_name, key, frequency) {
                    (Some(p), Some(k), Some(f)) => {
                        format!("subghz tx {} {} {}", p, k.trim_prefix("0x"), f)
                    }
                    _ => {
                        return ToolResult::error(
                            "Missing required parameters: protocol, key, frequency",
                        );
                    }
                }
            }
            "subghz_rx" => {
                let freq = match args.get("frequency").and_then(|v| v.as_i64()) {
                    Some(f) => f,
                    None => return ToolResult::error("Missing required parameter: frequency"),
                };
                let duration = args
                    .get("duration")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(5000);
                format!("subghz rx {} {}", freq, duration)
            }
            _ => return ToolResult::error(format!("Unknown subghz tool: {}", tool)),
        };

        // RX is bounded to 10s; quick TX has a 5s device deadline
        let timeout_ms: u32 = match tool {
            "subghz_rx" => 12_000,
            _ => 7_000,
        };

        match protocol.execute_command_with_timeout(&command, timeout_ms) {
            Ok(output) => ToolResult::success(output),
            Err(e) => ToolResult::error(format!("{} failed: {}", tool, e)),
        }
    }
}
