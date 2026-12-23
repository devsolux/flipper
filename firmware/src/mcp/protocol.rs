//! Request rules of MCP 2026-07-28, shared by the board and the relay. There is no handshake:
//! every request names its protocol version and client capabilities, and HTTP repeats the version,
//! method and tool name in headers that must match the body.
use super::jsonrpc::{
    HEADER_MISMATCH, INVALID_PARAMS, JsonRpcRequest, METHOD_NOT_FOUND, RpcError,
    UNSUPPORTED_PROTOCOL_VERSION,
};
use crate::PROTOCOL_VERSION;
use serde_json::{Value, json};
use std::borrow::Cow;

pub const DISCOVER: &str = "server/discover";
pub const LIST_TOOLS: &str = "tools/list";
pub const CALL_TOOL: &str = "tools/call";
const METHODS: [&str; 3] = [DISCOVER, LIST_TOOLS, CALL_TOOL];

/// The MCP headers of one HTTP request.
pub struct Headers {
    version: Option<String>,
    method: Option<String>,
    name: Option<String>,
}
impl Headers {
    /// `get` must return `None` for a header that is absent, repeated or not plain text.
    pub fn read<'a>(get: impl Fn(&str) -> Option<&'a str>) -> Self {
        let read = |name| get(name).map(str::to_owned);
        Self {
            version: read("MCP-Protocol-Version"),
            method: read("Mcp-Method"),
            name: read("Mcp-Name"),
        }
    }
}

/// Check a request that arrived over HTTP, including its headers.
pub fn check_http(request: &JsonRpcRequest, headers: &Headers) -> Result<(), RpcError> {
    let mismatch = |reason| Err(reject(request, HEADER_MISMATCH, reason));
    let Some(version) = headers.version.as_deref() else {
        return mismatch("MCP-Protocol-Version header is missing or malformed");
    };
    if meta(request, "protocolVersion").is_some_and(|value| value != version) {
        return mismatch("MCP-Protocol-Version header does not match the body");
    }
    // Before the other headers: older versions do not have them.
    check_version(request, version)?;
    if headers.method.as_deref() != Some(request.method.as_str()) {
        return mismatch("Mcp-Method header is missing or does not match the body");
    }
    if request.method == CALL_TOOL
        && let Some(name) = request.params.as_ref().and_then(|p| p["name"].as_str())
        && headers.name.as_deref().and_then(decode_value).as_deref() != Some(name)
    {
        return mismatch("Mcp-Name header is missing or does not match the body");
    }
    check_request(request)
}

/// Check what every transport requires of a request body.
pub fn check_request(request: &JsonRpcRequest) -> Result<(), RpcError> {
    let Some(version) = meta(request, "protocolVersion").and_then(Value::as_str) else {
        let reason = "_meta must contain io.modelcontextprotocol/protocolVersion";
        return Err(reject(request, INVALID_PARAMS, reason));
    };
    check_version(request, version)?;
    if !meta(request, "clientCapabilities").is_some_and(Value::is_object) {
        let reason = "_meta must contain io.modelcontextprotocol/clientCapabilities";
        return Err(reject(request, INVALID_PARAMS, reason));
    }
    if !METHODS.contains(&request.method.as_str()) {
        return Err(reject(request, METHOD_NOT_FOUND, "Method not found"));
    }
    Ok(())
}

fn check_version(request: &JsonRpcRequest, version: &str) -> Result<(), RpcError> {
    if version == PROTOCOL_VERSION {
        return Ok(());
    }
    let reason = "Unsupported protocol version";
    let mut error = reject(request, UNSUPPORTED_PROTOCOL_VERSION, reason);
    error.data = Some(json!({"supported": [PROTOCOL_VERSION], "requested": version}));
    Err(error)
}

/// Every message names the supported version: it may be all that an older client can show.
fn reject(request: &JsonRpcRequest, code: i32, reason: &str) -> RpcError {
    let message = format!("{reason}; this server supports MCP {PROTOCOL_VERSION}");
    RpcError::new(request.id.as_ref(), code, message)
}

fn meta<'a>(request: &'a JsonRpcRequest, key: &str) -> Option<&'a Value> {
    let meta = request.params.as_ref()?.get("_meta")?;
    meta.get(format!("io.modelcontextprotocol/{key}"))
}

/// A header value is plain text, or the Base64 of its UTF-8 bytes between `=?base64?` and `?=`.
fn decode_value(value: &str) -> Option<Cow<'_, str>> {
    let encoded = value
        .strip_prefix("=?base64?")
        .and_then(|rest| rest.strip_suffix("?="));
    match encoded {
        Some(encoded) => String::from_utf8(decode_base64(encoded)?)
            .ok()
            .map(Cow::Owned),
        None => Some(Cow::Borrowed(value)),
    }
}

fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let digits = text.trim_end_matches('=');
    if !text.len().is_multiple_of(4) || text.len() - digits.len() > 2 {
        return None;
    }
    let (mut bits, mut pending, mut bytes) = (0u32, 0, Vec::new());
    for digit in digits.bytes() {
        let value = match digit {
            b'A'..=b'Z' => digit - b'A',
            b'a'..=b'z' => digit - b'a' + 26,
            b'0'..=b'9' => digit - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        pending += 6;
        if pending >= 8 {
            pending -= 8;
            bytes.push((bits >> pending) as u8);
        }
    }
    (bits & ((1 << pending) - 1) == 0).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::decode_value;

    #[test]
    fn header_values_decode_as_in_the_specification() {
        for (header, value) in [
            ("us-west1", "us-west1"),
            ("=?base64?SGVsbG8sIOS4lueVjA==?=", "Hello, 世界"),
            ("=?base64?IHBhZGRlZCA=?=", " padded "),
            ("=?base64?bGluZTEKbGluZTI=?=", "line1\nline2"),
            ("=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?=", "=?base64?literal?="),
            ("=?BASE64?eA==?=", "=?BASE64?eA==?="), // The markers are case-sensitive.
        ] {
            assert_eq!(decode_value(header).as_deref(), Some(value));
        }
        for invalid in ["eA", "eA=", "e===", "eB==", "e A=", "_w==", "/w=="] {
            assert!(decode_value(&format!("=?base64?{invalid}?=")).is_none());
        }
    }
}
