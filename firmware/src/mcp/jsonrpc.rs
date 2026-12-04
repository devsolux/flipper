use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PARSE_ERROR: i32 = -32700;
pub const INVALID_REQUEST: i32 = -32600;
pub const METHOD_NOT_FOUND: i32 = -32601;
pub const INVALID_PARAMS: i32 = -32602;
pub const INTERNAL_ERROR: i32 = -32603;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}
#[derive(Debug)]
pub struct RpcError {
    pub code: i32,
    pub message: &'static str,
}

/// MCP requests have a non-null string/integer ID; only an absent ID is a notification.
pub fn parse_request(body: &str) -> Result<JsonRpcRequest, RpcError> {
    let invalid = || RpcError {
        code: INVALID_REQUEST,
        message: "Invalid JSON-RPC request",
    };
    if body.len() > crate::MAX_REQUEST_BYTES {
        return Err(invalid());
    }
    let value: Value = serde_json::from_str(body).map_err(|_| RpcError {
        code: PARSE_ERROR,
        message: "Invalid JSON",
    })?;
    let object = value.as_object().ok_or_else(invalid)?;
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(invalid());
    }
    let method = object
        .get("method")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    if method.is_empty() || method.len() > 128 || !method.is_ascii() {
        return Err(invalid());
    }
    if let Some(id) = object.get("id") {
        if !(id.is_string() || id.as_i64().is_some() || id.as_u64().is_some()) {
            return Err(invalid());
        }
        if id.as_str().is_some_and(|s| s.len() > 128) {
            return Err(invalid());
        }
    }
    if object
        .get("params")
        .is_some_and(|params| !params.is_object())
    {
        return Err(invalid());
    }
    if object.contains_key("result") || object.contains_key("error") {
        return Err(invalid());
    }
    serde_json::from_value(value).map_err(|_| invalid())
}
