use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use zf_core::{Error, Result};

use crate::safe_plugin_id;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    EventUse,
    HttpRoute,
    ToolRegister,
    StoreRead,
    StoreWrite,
    Schedule,
    ProcessExec,
    Network,
    UiMount,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PluginType {
    Tool,
    Engine,
    Gateway,
    Ui,
    Schedule,
    Store,
    Prompt,
    Brain,
    Infra,
    Bundle,
    Mode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub plugin_type: PluginType,
    pub version: String,
    #[serde(default)]
    pub capabilities: BTreeSet<Capability>,
    #[serde(default)]
    pub depends: Vec<String>,
    pub entry: Option<PluginEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginEntry {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

impl PluginManifest {
    pub fn validate(&self) -> Result<()> {
        safe_plugin_id(&self.id)?;
        if self.name.trim().is_empty() || self.version.trim().is_empty() {
            return Err(Error::InvalidRequest(
                "plugin name and version are required".into(),
            ));
        }
        for dependency in &self.depends {
            safe_plugin_id(dependency.trim_start_matches('?'))?;
        }
        Ok(())
    }
}
