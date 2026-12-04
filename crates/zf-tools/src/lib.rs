mod builtins;
mod path;
mod registry;
mod web_search;

pub use builtins::{
    approval_preview, preview_patch, ApplyPatchTool, CompleteTaskTool, ListDirTool,
    PatchPreviewTool, ReadFileTool, ShellTool, WriteFileTool,
};
pub use path::resolve_workspace_path;
pub use registry::{ToolContext, ToolRegistry};
pub use web_search::WEB_SEARCH;

use async_trait::async_trait;
use serde_json::Value;
use zf_core::{Result, ToolDefinition};

#[async_trait]
pub trait Tool: Send + Sync {
    fn definition(&self) -> ToolDefinition;
    async fn execute(&self, context: &ToolContext, arguments: Value) -> Result<Value>;
}
