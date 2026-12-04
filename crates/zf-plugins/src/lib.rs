mod host;
mod manifest;
pub mod packages;
mod registry;

pub use host::{PluginHost, PythonAdapter};
pub use manifest::{Capability, PluginEntry, PluginManifest, PluginType};
pub use registry::{PluginInfo, PluginRegistry, PluginStateStore};

use std::path::{Path, PathBuf};
use zf_core::{Error, Result};

pub fn safe_plugin_id(id: &str) -> Result<&str> {
    if id.is_empty()
        || id == "."
        || id == ".."
        || id
            .chars()
            .any(|ch| !(ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_')))
    {
        return Err(Error::InvalidRequest(
            "plugin id may contain only ASCII letters, digits, '.', '-' and '_'".into(),
        ));
    }
    Ok(id)
}

pub fn plugin_dir(root: &Path, id: &str) -> Result<PathBuf> {
    Ok(root.join(safe_plugin_id(id)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_ids_cannot_escape() {
        assert!(safe_plugin_id("tool.file-tools").is_ok());
        assert!(safe_plugin_id("../private").is_err());
    }
}
