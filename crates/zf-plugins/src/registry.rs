use std::{collections::BTreeMap, path::Path};

use serde::{Deserialize, Serialize};
use zf_core::{Error, Result};

use crate::PluginManifest;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginInfo {
    pub manifest: PluginManifest,
    pub directory: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PluginRegistry {
    plugins: BTreeMap<String, PluginInfo>,
}

impl PluginRegistry {
    pub fn scan(root: &Path, enabled: &[String]) -> Result<Self> {
        let mut plugins = BTreeMap::new();
        if root.is_dir() {
            for entry in std::fs::read_dir(root)? {
                let entry = entry?;
                if !entry.file_type()?.is_dir() {
                    continue;
                }
                let directory = entry.file_name().to_string_lossy().to_string();
                if directory.starts_with('.') || directory.starts_with('_') {
                    continue;
                }
                let manifest_path = entry.path().join("manifest.json");
                if !manifest_path.exists() {
                    continue;
                }
                let manifest: PluginManifest =
                    serde_json::from_slice(&std::fs::read(manifest_path)?)?;
                manifest.validate()?;
                if manifest.id != directory {
                    return Err(Error::InvalidRequest(format!(
                        "plugin id {} does not match directory {directory}",
                        manifest.id
                    )));
                }
                let is_enabled = enabled.iter().any(|id| id == &manifest.id);
                plugins.insert(
                    manifest.id.clone(),
                    PluginInfo {
                        manifest,
                        directory,
                        enabled: is_enabled,
                    },
                );
            }
        }
        Ok(Self { plugins })
    }

    pub fn get(&self, id: &str) -> Result<&PluginInfo> {
        self.plugins
            .get(id)
            .ok_or_else(|| Error::NotFound(format!("plugin {id}")))
    }

    pub fn list(&self) -> Vec<&PluginInfo> {
        self.plugins.values().collect()
    }

    pub fn enable(&mut self, root: &Path, id: &str, state: &mut PluginStateStore) -> Result<()> {
        let dependencies = self
            .plugins
            .get(id)
            .ok_or_else(|| Error::NotFound(format!("plugin {id}")))?
            .manifest
            .depends
            .clone();
        for dependency in &dependencies {
            let dependency = dependency.trim_start_matches('?');
            if !self
                .plugins
                .get(dependency)
                .is_some_and(|plugin| plugin.enabled)
            {
                return Err(Error::InvalidRequest(format!(
                    "dependency {dependency} is not enabled"
                )));
            }
        }
        let plugin = self
            .plugins
            .get_mut(id)
            .ok_or_else(|| Error::NotFound(format!("plugin {id}")))?;
        plugin.enabled = true;
        state.enable(root, id)
    }

    pub fn disable(&mut self, id: &str, state: &mut PluginStateStore) -> Result<()> {
        let plugin = self
            .plugins
            .get_mut(id)
            .ok_or_else(|| Error::NotFound(format!("plugin {id}")))?;
        plugin.enabled = false;
        state.disable(id)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginStateStore {
    pub enabled: Vec<String>,
}

impl PluginStateStore {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        Ok(serde_json::from_slice(&std::fs::read(path)?)?)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }

    pub fn enable(&mut self, root: &Path, id: &str) -> Result<()> {
        crate::plugin_dir(root, id)?;
        if !self.enabled.iter().any(|item| item == id) {
            self.enabled.push(id.to_string());
        }
        self.enabled.sort();
        Ok(())
    }

    pub fn disable(&mut self, id: &str) -> Result<()> {
        self.enabled.retain(|item| item != id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifests_are_scanned_and_validated() {
        let directory = tempfile::tempdir().unwrap();
        let plugin = directory.path().join("demo");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(
            plugin.join("manifest.json"),
            serde_json::to_vec(&serde_json::json!({
                "id": "demo",
                "name": "Demo",
                "type": "tool",
                "version": "1.0.0"
            }))
            .unwrap(),
        )
        .unwrap();
        let registry = PluginRegistry::scan(directory.path(), &["demo".into()]).unwrap();
        assert!(registry.get("demo").unwrap().enabled);
    }
}
