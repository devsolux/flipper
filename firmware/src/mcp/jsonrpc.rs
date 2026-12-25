use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const PARSE_ERROR: i32 = -32700;
pub const INVALID_REQUEST: i32 = -32600;
pub const METHOD_NOT_FOUND: i32 = -32601;
pub const INVALID_PARAMS: i32 = -32602;
pub const INTERNAL_ERROR: i32 = -32603;
/// Defined by the MCP specification.
pub const HEADER_MISMATCH: i32 = -32020;
pub const UNSUPPORTED_PROTOCOL_VERSION: i32 = -32022;
/// This project's own codes. MCP reserves or retires everything from -32768 to -32000.
pub const SERVER_STOPPED: i32 = -31000;
pub const DEVICE_UNAVAILABLE: i32 = -31001;
pub const DEVICE_BUSY: i32 = -31002;
pub const OUTCOME_UNKNOWN: i32 = -31003;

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
    /// The request's ID; `None` if it could not be read.
    pub id: Option<Value>,
    pub code: i32,
    pub message: String,
    pub data: Option<Value>,
}
impl RpcError {
    pub fn new(id: Option<&Value>, code: i32, message: impl Into<String>) -> Self {
        Self {
            id: id.cloned(),
            code,
            message: message.into(),
            data: None,
        }
    }
    /// HTTP status for a request that is rejected before it reaches a tool.
    pub fn http_status(&self) -> u16 {
        if self.code == METHOD_NOT_FOUND {
            404
        } else {
            400
        }
    }
    pub fn to_json(&self) -> Value {
        let mut error = json!({"code": self.code, "message": self.message});
        if let Some(data) = &self.data {
            error["data"] = data.clone();
        }
        let mut response = json!({"jsonrpc": "2.0", "error": error});
        if let Some(id) = &self.id {
            response["id"] = id.clone();
        }
        response
    }
}

/// MCP requests have a non-null string/integer ID; only an absent ID is a notification.
pub fn parse_request(body: &str) -> Result<JsonRpcRequest, RpcError> {
    fn reject(id: Option<&Value>) -> RpcError {
        RpcError::new(id, INVALID_REQUEST, "Invalid JSON-RPC request")
    }
    if body.len() > crate::MAX_REQUEST_BYTES {
        return Err(reject(None));
    }
    let value: Value =
        serde_json::from_str(body).map_err(|_| RpcError::new(None, PARSE_ERROR, "Invalid JSON"))?;
    let object = value.as_object().ok_or_else(|| reject(None))?;
    let id = object.get("id");
    if id.is_some_and(|id| match id.as_str() {
        Some(text) => text.len() > 128,
        None => id.as_i64().is_none() && id.as_u64().is_none(),
    }) {
        return Err(reject(None));
    }
    let invalid = || reject(id);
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
    if object
        .get("params")
        .is_some_and(|params| !params.is_object())
    {
        return Err(invalid());
    }
    if object.contains_key("result") || object.contains_key("error") {
        return Err(invalid());
    }
    let id = id.cloned();
    serde_json::from_value(value).map_err(|_| reject(id.as_ref())) // Moves the parameters.
}
