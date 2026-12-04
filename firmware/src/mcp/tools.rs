use super::types::{ToolDefinition, ToolResult};
use crate::modules::ModuleRegistry;
use crate::security::ToolPolicy;
use crate::uart::FlipperProtocol;
use anyhow::Result;
use serde_json::Value;
use std::sync::{Arc, Mutex};

pub struct ToolRegistry {
    modules: ModuleRegistry,
}
impl ToolRegistry {
    pub fn new(protocol: Arc<Mutex<dyn FlipperProtocol>>, policy: ToolPolicy) -> Result<Self> {
        Ok(Self {
            modules: ModuleRegistry::new(protocol, policy)?,
        })
    }
    pub fn validate_call(&self, name: &str, args: &Value) -> Result<()> {
        self.modules.validate_call(name, args)
    }
    pub fn call_tool(&self, name: &str, args: &Value) -> ToolResult {
        self.modules.call_tool(name, args)
    }
    pub fn list_tool_definitions(&self) -> Vec<ToolDefinition> {
        self.modules.list_all_tools()
    }
    pub fn list_tool_names(&self) -> Vec<String> {
        self.modules
            .list_all_tools()
            .into_iter()
            .map(|t| t.name)
            .collect()
    }
}
