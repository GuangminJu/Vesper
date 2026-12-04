use std::collections::BTreeMap;

use async_trait::async_trait;
use serde_json::{json, Value};
use zf_core::{Error, Result};

#[async_trait]
pub trait McpTool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn schema(&self) -> Value;
    async fn call(&self, arguments: Value) -> Result<Value>;
}

#[derive(Default)]
pub struct McpServer {
    tools: BTreeMap<String, std::sync::Arc<dyn McpTool>>,
}

impl McpServer {
    pub fn register(&mut self, tool: std::sync::Arc<dyn McpTool>) {
        self.tools.insert(tool.name().to_string(), tool);
    }

    pub fn list_tools(&self) -> Value {
        json!({"tools": self.tools.values().map(|tool| json!({
            "name": tool.name(),
            "description": tool.description(),
            "inputSchema": tool.schema()
        })).collect::<Vec<_>>()})
    }

    pub async fn call(&self, request: &Value) -> Result<Value> {
        let name = request
            .get("params")
            .and_then(|params| params.get("name"))
            .and_then(Value::as_str)
            .ok_or_else(|| Error::InvalidRequest("tools/call requires name".into()))?;
        let arguments = request
            .get("params")
            .and_then(|params| params.get("arguments"))
            .cloned()
            .unwrap_or_else(|| json!({}));
        let tool = self
            .tools
            .get(name)
            .ok_or_else(|| Error::NotFound(format!("MCP tool {name}")))?;
        let result = tool.call(arguments).await?;
        Ok(json!({"content": [{"type": "text", "text": result.to_string()}]}))
    }
}
