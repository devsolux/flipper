use super::{builtin, traits::FlipperModule};
use crate::mcp::types::{ToolDefinition, ToolResult};
use crate::security::{ToolPolicy, harden_definition, validate_arguments};
use crate::uart::FlipperProtocol;
use anyhow::Result;
use serde_json::Value;
use std::sync::{Arc, Mutex};

pub struct ModuleRegistry {
    modules: Vec<Box<dyn FlipperModule>>,
    definitions: Vec<ToolDefinition>,
    policy: ToolPolicy,
    protocol: Arc<Mutex<dyn FlipperProtocol>>,
}
impl ModuleRegistry {
    pub fn new(protocol: Arc<Mutex<dyn FlipperProtocol>>, policy: ToolPolicy) -> Result<Self> {
        let modules = builtin::register_all();
        let mut definitions: Vec<_> = modules.iter().flat_map(|m| m.tools()).collect();
        definitions.iter_mut().for_each(harden_definition);
        definitions.sort_by(|a, b| a.name.cmp(&b.name));
        anyhow::ensure!(
            !definitions.windows(2).any(|p| p[0].name == p[1].name),
            "duplicate tool definitions"
        );
        policy.validate_names(&definitions)?;
        Ok(Self {
            modules,
            definitions,
            policy,
            protocol,
        })
    }
    pub fn list_all_tools(&self) -> Vec<ToolDefinition> {
        self.definitions
            .iter()
            .filter(|t| self.policy.permits(&t.name))
            .cloned()
            .collect()
    }
    /// The definition of a known tool that the local operator allows.
    pub fn permitted(&self, name: &str) -> Result<&ToolDefinition> {
        let tool = self
            .definitions
            .iter()
            .find(|d| d.name == name)
            .ok_or_else(|| anyhow::anyhow!("unknown tool"))?;
        anyhow::ensure!(
            self.policy.permits(name),
            "tool disabled by local operator policy"
        );
        Ok(tool)
    }
    pub fn call_tool(&self, name: &str, args: &Value) -> ToolResult {
        if let Err(error) = self
            .permitted(name)
            .and_then(|tool| validate_arguments(tool, args))
        {
            return ToolResult::error(error.to_string());
        }
        // Never queue a second operation behind a long-running device action.
        let mut protocol = match self.protocol.try_lock() {
            Ok(protocol) => protocol,
            Err(_) => {
                return ToolResult::error(
                    "DEVICE_BUSY: another operation is in progress or the adapter is unavailable",
                );
            }
        };
        for module in &self.modules {
            if module.tools().iter().any(|t| t.name == name) {
                return module.execute(name, args, &mut *protocol);
            }
        }
        ToolResult::error("unknown tool")
    }
}
