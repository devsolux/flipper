use super::jsonrpc::{self, INVALID_PARAMS, JsonRpcRequest, METHOD_NOT_FOUND};
use super::tools::ToolRegistry;
use super::types::{ToolDefinition, ToolResult};
use crate::{
    log_buffer::LogBuffer, marauder::MarauderDevice, security::ToolPolicy, uart::FlipperProtocol,
};
use anyhow::Result;
use serde_json::{Value, json};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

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
                write_rpc_error(writer, &Value::Null, error.code, error.message)?;
                Ok(true)
            }
        }
    }
    pub fn handle_parsed(
        &self,
        request: JsonRpcRequest,
        writer: &mut impl Write,
    ) -> std::io::Result<bool> {
        let Some(id) = request.id else {
            return Ok(false);
        }; // Notifications never execute tools.
        if !self.is_enabled() {
            write_rpc_error(
                writer,
                &id,
                -32000,
                "Server is stopped by the local operator",
            )?;
            return Ok(true);
        }
        self.dispatch(
            writer,
            &id,
            &request.method,
            request.params.unwrap_or_else(|| json!({})),
        )?;
        Ok(true)
    }
    fn dispatch(
        &self,
        writer: &mut impl Write,
        id: &Value,
        method: &str,
        params: Value,
    ) -> std::io::Result<()> {
        match method {
            "initialize" => {
                if params["protocolVersion"].as_str().is_none()
                    || !params["capabilities"].is_object()
                    || params["clientInfo"]["name"].as_str().is_none()
                    || params["clientInfo"]["version"].as_str().is_none()
                {
                    return write_rpc_error(
                        writer,
                        id,
                        INVALID_PARAMS,
                        "initialize requires protocolVersion, capabilities and clientInfo",
                    );
                }
                write_result(
                    writer,
                    id,
                    &json!({"protocolVersion": crate::PROTOCOL_VERSION,
                    "capabilities": {"tools": {}}, "serverInfo": {"name": "flipper-mcp", "version": crate::VERSION}}),
                )
            }
            "ping" => write_result(writer, id, &json!({})),
            "tools/list" => {
                if params.get("cursor").is_some() {
                    return write_rpc_error(
                        writer,
                        id,
                        INVALID_PARAMS,
                        "Pagination is not supported",
                    );
                }
                // Serialize tool-by-tool rather than construct a second catalog Value tree.
                write!(writer, "{{\"jsonrpc\":\"2.0\",\"id\":")?;
                serde_json::to_writer(&mut *writer, id)?;
                writer.write_all(b",\"result\":{\"tools\":[")?;
                for (index, tool) in self.list_tool_definitions().iter().enumerate() {
                    if index != 0 {
                        writer.write_all(b",")?;
                    }
                    serde_json::to_writer(&mut *writer, tool)?;
                }
                writer.write_all(b"]}}")
            }
            "tools/call" => {
                let Some(name) = params["name"].as_str() else {
                    return write_rpc_error(writer, id, INVALID_PARAMS, "Missing tool name");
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
                    return write_rpc_error(writer, id, INVALID_PARAMS, &error.to_string());
                }
                let Some(fields) = args.as_object() else {
                    return write_rpc_error(
                        writer,
                        id,
                        INVALID_PARAMS,
                        "arguments must be an object",
                    );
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
            _ => write_rpc_error(writer, id, METHOD_NOT_FOUND, "Method not supported"),
        }
    }
    pub fn list_tool_definitions(&self) -> Vec<ToolDefinition> {
        let mut tools = self.tools.list_tool_definitions();
        if self.marauder_available.load(Ordering::Acquire) {
            tools.push(ToolDefinition { name: "marauder_protocol_info".into(),
                description: "Read firmware identity and maintenance-protocol capabilities from a separately wired Marauder MCU; not a complete radio feature inventory".into(),
                input_schema: json!({"type":"object", "properties":{}, "required":[], "additionalProperties":false}) });
        }
        tools.sort_by(|left, right| left.name.cmp(&right.name));
        tools
    }
    pub fn list_tool_names(&self) -> Vec<String> {
        self.list_tool_definitions()
            .into_iter()
            .map(|t| t.name)
            .collect()
    }
}
fn write_result(
    writer: &mut impl Write,
    id: &Value,
    result: &impl serde::Serialize,
) -> std::io::Result<()> {
    writer.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":")?;
    serde_json::to_writer(&mut *writer, id)?;
    writer.write_all(b",\"result\":")?;
    serde_json::to_writer(&mut *writer, result)?;
    writer.write_all(b"}")
}
pub fn write_rpc_error(
    writer: &mut impl Write,
    id: &Value,
    code: i32,
    message: &str,
) -> std::io::Result<()> {
    serde_json::to_writer(
        writer,
        &json!({"jsonrpc":"2.0", "id":id, "error":{"code":code,"message":message}}),
    )
    .map_err(std::io::Error::from)
}
