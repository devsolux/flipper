use super::jsonrpc::{
    self, INVALID_PARAMS, JsonRpcRequest, METHOD_NOT_FOUND, RpcError, SERVER_STOPPED,
};
use super::protocol::{self, CALL_TOOL, DISCOVER, LIST_TOOLS};
use super::tools::ToolRegistry;
use super::types::{ToolDefinition, ToolResult};
use crate::{
    log_buffer::LogBuffer, marauder::MarauderDevice, security::ToolPolicy, uart::FlipperProtocol,
};
use anyhow::Result;
use serde::Serialize;
use serde_json::{Value, json};
use std::io::{BufWriter, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// How long clients may reuse the tool list and the server description. The tools change only with
/// the board's configuration or a failing adapter, and every call is checked again.
const CACHE_TTL_MS: u32 = 60_000;

pub struct McpServer {
    tools: ToolRegistry,
    log_buffer: Arc<LogBuffer>,
    enabled: AtomicBool,
    marauder: Option<Mutex<Box<dyn MarauderDevice>>>,
    marauder_available: AtomicBool,
}
impl McpServer {
    pub fn new(
        protocol: Arc<Mutex<dyn FlipperProtocol>>,
        log_buffer: Arc<LogBuffer>,
        policy: ToolPolicy,
    ) -> Result<Self> {
        Ok(Self {
            tools: ToolRegistry::new(protocol, policy)?,
            log_buffer,
            enabled: AtomicBool::new(false),
            marauder: None,
            marauder_available: AtomicBool::new(false),
        })
    }
    pub fn attach_marauder(&mut self, mut device: Box<dyn MarauderDevice>) -> Result<()> {
        device.protocol_info()?; // Only advertise the adapter after a real protocol probe.
        self.marauder = Some(Mutex::new(device));
        self.marauder_available.store(true, Ordering::Release);
        Ok(())
    }
    pub fn set_enabled(&self, value: bool) {
        self.enabled.store(value, Ordering::Release);
    }
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }
    pub fn handle_request_streaming(
        &self,
        body: &str,
        writer: &mut impl Write,
    ) -> std::io::Result<bool> {
        match jsonrpc::parse_request(body) {
            Ok(request) => self.handle_parsed(request, writer),
            Err(error) => {
                write_error(writer, &error)?;
                Ok(true)
            }
        }
    }
    /// Answer a parsed request. Its body is checked here for every transport; HTTP transports have
    /// to call `protocol::check_http` first, because only they see the headers.
    pub fn handle_parsed(
        &self,
        request: JsonRpcRequest,
        writer: &mut impl Write,
    ) -> std::io::Result<bool> {
        let Some(id) = &request.id else {
            return Ok(false);
        }; // Notifications never execute tools.
        let outcome = protocol::check_request(&request).and_then(|()| {
            if self.is_enabled() {
                return Ok(());
            }
            let reason = "Server is stopped by the local operator";
            Err(RpcError::new(Some(id), SERVER_STOPPED, reason))
        });
        match outcome {
            Ok(()) => {
                let params = request.params.as_ref().unwrap_or(&Value::Null);
                self.dispatch(writer, id, &request.method, params)?
            }
            Err(error) => write_error(writer, &error)?,
        }
        Ok(true)
    }
    fn dispatch(
        &self,
        writer: &mut impl Write,
        id: &Value,
        method: &str,
        params: &Value,
    ) -> std::io::Result<()> {
        let invalid = |message: &str| RpcError::new(Some(id), INVALID_PARAMS, message);
        match method {
            DISCOVER => {
                let description = json!({
                    "supportedVersions": [crate::PROTOCOL_VERSION],
                    "capabilities": {"tools": {}},
                });
                write_result(writer, id, &Cacheable::new(description))
            }
            LIST_TOOLS => {
                if params.get("cursor").is_some() {
                    return write_error(writer, &invalid("Pagination is not supported"));
                }
                let tools = self.list_tool_definitions();
                write_result(writer, id, &Cacheable::new(ToolList { tools }))
            }
            CALL_TOOL => {
                let Some(name) = params["name"].as_str() else {
                    return write_error(writer, &invalid("Missing tool name"));
                };
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let marauder = name == "marauder_protocol_info"
                    && self.marauder_available.load(Ordering::Acquire);
                // MCP: an unknown or disabled tool or a malformed call is a protocol error. Bad
                // argument values are a tool error, so that a model can read and correct them.
                if !marauder && let Err(error) = self.tools.permitted(name) {
                    return write_error(writer, &invalid(&error.to_string()));
                }
                let Some(fields) = args.as_object() else {
                    return write_error(writer, &invalid("arguments must be an object"));
                };
                let result = if marauder && !fields.is_empty() {
                    ToolResult::error("marauder_protocol_info accepts no arguments")
                } else if marauder {
                    match self
                        .marauder
                        .as_ref()
                        .and_then(|device| device.try_lock().ok())
                    {
                        Some(mut device) => match device.protocol_info() {
                            Ok(value) => ToolResult::success(value.to_string()),
                            Err(error) => {
                                self.marauder_available.store(false, Ordering::Release);
                                ToolResult::error(error.to_string())
                            }
                        },
                        None => ToolResult::error("DEVICE_BUSY"),
                    }
                } else {
                    self.tools.call_tool(name, &args)
                };
                // Never log arguments, credentials, captures, or tool result contents.
                self.log_buffer.push(&format!(
                    "[tool] {} {}",
                    name,
                    if result.is_error { "ERR" } else { "OK" }
                ));
                write_result(writer, id, &result)
            }
            _ => write_error(
                writer,
                &RpcError::new(Some(id), METHOD_NOT_FOUND, "Method not found"),
            ),
        }
    }
    pub fn list_tool_definitions(&self) -> Vec<ToolDefinition> {
        let mut tools = self.tools.list_tool_definitions();
        if self.marauder_available.load(Ordering::Acquire) {
            tools.push(ToolDefinition { name: "marauder_protocol_info".into(),
                description: "Read firmware identity and maintenance-protocol capabilities from a separately wired Marauder MCU; not a complete radio feature inventory".into(),
                input_schema: json!({"type":"object", "properties":{}, "required":[], "additionalProperties":false}) });
        }
        // Names are unique, and a stable sort takes 4 KiB of the stack.
        tools.sort_unstable_by(|left, right| left.name.cmp(&right.name));
        tools
    }
    pub fn list_tool_names(&self) -> Vec<String> {
        self.list_tool_definitions()
            .into_iter()
            .map(|t| t.name)
            .collect()
    }
}
#[derive(Serialize)]
struct ToolList {
    tools: Vec<ToolDefinition>,
}
/// A result that clients may reuse. It depends on this board's configuration, so shared caches may
/// not hand it to other callers.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Cacheable<T> {
    #[serde(flatten)]
    result: T,
    ttl_ms: u32,
    cache_scope: &'static str,
}
impl<T> Cacheable<T> {
    fn new(result: T) -> Self {
        Self {
            result,
            ttl_ms: CACHE_TTL_MS,
            cache_scope: "private",
        }
    }
}
/// Serialize into the writer: neither the catalog nor a tool's output is built up as a
/// second JSON tree in the board's memory.
fn write_result(
    writer: &mut impl Write,
    id: &Value,
    result: &impl Serialize,
) -> std::io::Result<()> {
    #[derive(Serialize)]
    struct Complete<'a, T> {
        #[serde(rename = "resultType")]
        result_type: &'static str,
        #[serde(rename = "_meta")]
        meta: Value,
        #[serde(flatten)]
        result: &'a T,
    }
    #[derive(Serialize)]
    struct Response<'a, T> {
        jsonrpc: &'static str,
        id: &'a Value,
        result: Complete<'a, T>,
    }
    let server_info = json!({"name": "flipper-mcp", "version": crate::VERSION});
    let response = Response {
        jsonrpc: "2.0",
        id,
        result: Complete {
            result_type: "complete",
            meta: json!({"io.modelcontextprotocol/serverInfo": server_info}),
            result,
        },
    };
    write_json(writer, &response)
}
pub fn write_error(writer: &mut impl Write, error: &RpcError) -> std::io::Result<()> {
    write_json(writer, &error.to_json())
}
/// The serializer writes single characters, and the board's HTTP server sends each write as a chunk
/// of its own. The small buffer joins them.
fn write_json(writer: &mut impl Write, value: &impl Serialize) -> std::io::Result<()> {
    let mut buffer = BufWriter::with_capacity(1024, writer);
    serde_json::to_writer(&mut buffer, value)?;
    buffer.flush()
}
