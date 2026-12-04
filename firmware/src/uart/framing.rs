use anyhow::{Result, ensure};
pub const MAX_LINE_BYTES: usize = 2047;

/// Keeps partial lines across read timeouts; overflows discard through the next LF.
#[derive(Default)]
pub struct LineDecoder {
    bytes: Vec<u8>,
    dropping: bool,
}
impl LineDecoder {
    pub fn push(&mut self, byte: u8) -> Option<Result<String>> {
        if byte == b'\n' {
            if self.dropping {
                self.dropping = false;
                self.bytes.clear();
                return Some(Err(anyhow::anyhow!("Invalid or oversized UART line")));
            }
            if self.bytes.last() == Some(&b'\r') {
                self.bytes.pop();
            }
            let bytes = std::mem::take(&mut self.bytes);
            return Some(String::from_utf8(bytes).map_err(Into::into));
        }
        if self.dropping {
            return None;
        }
        if byte == 0 || self.bytes.len() == MAX_LINE_BYTES {
            self.bytes.clear();
            self.dropping = true;
        } else {
            self.bytes.push(byte);
        }
        None
    }
}
pub fn encode_payload(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '%' => encoded.push_str("%25"),
            '\n' => encoded.push_str("%0A"),
            '\r' => encoded.push_str("%0D"),
            '|' => encoded.push_str("%7C"),
            _ => encoded.push(c),
        }
    }
    encoded
}
pub fn decode_payload(value: &str) -> Result<String> {
    let mut output = Vec::with_capacity(value.len());
    let mut input = value.bytes();
    while let Some(byte) = input.next() {
        if byte == b'%' {
            let high = input.next().and_then(|b| (b as char).to_digit(16));
            let low = input.next().and_then(|b| (b as char).to_digit(16));
            let (Some(high), Some(low)) = (high, low) else {
                anyhow::bail!("invalid escape");
            };
            let decoded = ((high << 4) | low) as u8;
            ensure!(decoded != 0, "NUL is unsupported");
            output.push(decoded);
        } else {
            ensure!(
                byte != 0 && byte != b'\n' && byte != b'\r',
                "invalid payload framing"
            );
            output.push(byte);
        }
    }
    Ok(String::from_utf8(output)?)
}

pub fn parse_reply(line: &str, expected_id: u32) -> Result<Option<(bool, String)>> {
    let mut fields = line.splitn(3, '|');
    let kind = fields.next().unwrap_or("");
    if kind != "CLI_OK" && kind != "CLI_ERR" {
        return Ok(None);
    }
    let id_text = fields
        .next()
        .ok_or_else(|| anyhow::anyhow!("missing response id"))?;
    ensure!(
        !id_text.is_empty() && id_text.len() <= 10 && id_text.bytes().all(|b| b.is_ascii_digit()),
        "invalid response id"
    );
    let id: u32 = id_text.parse()?;
    ensure!(id != 0, "response id must be positive");
    let payload = fields
        .next()
        .ok_or_else(|| anyhow::anyhow!("missing response payload"))?;
    if id != expected_id {
        return Ok(None);
    }
    Ok(Some((kind == "CLI_OK", decode_payload(payload)?)))
}
