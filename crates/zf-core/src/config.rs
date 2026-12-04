use std::{env, path::PathBuf};

use secrecy::SecretString;
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub server: ServerConfig,
    pub storage: StorageConfig,
    pub runtime: RuntimeConfig,
    pub policy: PolicyConfig,
    pub providers: Vec<ProviderConfig>,
    pub studio: crate::StudioConfig,
}

impl Config {
    pub fn load(path: impl AsRef<std::path::Path>) -> Result<Self> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|source| {
            Error::Config(format!("failed to read {}: {source}", path.display()))
        })?;
        let config: Self = toml::from_str(&text)
            .map_err(|source| Error::Config(format!("invalid {}: {source}", path.display())))?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        if self.server.port == 0 {
            return Err(Error::Config("server.port must be greater than 0".into()));
        }
        if self.storage.data_dir.as_os_str().is_empty() {
            return Err(Error::Config("storage.data_dir cannot be empty".into()));
        }
        if self.policy.workspace_root.as_os_str().is_empty() {
            return Err(Error::Config(
                "policy.workspace_root cannot be empty".into(),
            ));
        }
        if self.runtime.max_turns == 0 {
            return Err(Error::Config(
                "runtime.max_turns must be greater than 0".into(),
            ));
        }
        if self.runtime.max_tool_calls_per_turn == 0 {
            return Err(Error::Config(
                "runtime.max_tool_calls_per_turn must be greater than 0".into(),
            ));
        }
        if self.runtime.tool_timeout_secs == 0 || self.runtime.run_timeout_secs == 0 {
            return Err(Error::Config(
                "runtime timeouts must be greater than 0".into(),
            ));
        }
        if self.runtime.max_tool_output_chars == 0 {
            return Err(Error::Config(
                "runtime.max_tool_output_chars must be greater than 0".into(),
            ));
        }

        let mut ids = std::collections::HashSet::new();
        let mut defaults = 0;
        for provider in &self.providers {
            if !ids.insert(provider.id.as_str()) {
                return Err(Error::Config(format!(
                    "duplicate provider id: {}",
                    provider.id
                )));
            }
            if provider.id.trim().is_empty() || provider.model.trim().is_empty() {
                return Err(Error::Config(
                    "provider id and model cannot be empty".into(),
                ));
            }
            if provider.timeout_secs == 0 {
                return Err(Error::Config(format!(
                    "provider {} timeout must be greater than 0",
                    provider.id
                )));
            }
            let url = url::Url::parse(&provider.base_url)
                .map_err(|_| Error::Config(format!("invalid URL for provider {}", provider.id)))?;
            if !matches!(url.scheme(), "https" | "http") {
                return Err(Error::Config(format!(
                    "provider {} must use http or https",
                    provider.id
                )));
            }
            if url.scheme() == "http"
                && !matches!(
                    url.host_str(),
                    Some("localhost") | Some("127.0.0.1") | Some("::1")
                )
            {
                return Err(Error::Config(format!(
                    "provider {} uses insecure HTTP for a non-loopback host",
                    provider.id
                )));
            }
            if provider.default {
                defaults += 1;
            }
        }
        if defaults > 1 {
            return Err(Error::Config(
                "only one provider can be marked default".into(),
            ));
        }
        self.studio.validate()
    }

    pub fn default_provider(&self) -> Option<&ProviderConfig> {
        self.providers
            .iter()
            .find(|provider| provider.default)
            .or_else(|| self.providers.first())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub admin_token_env: Option<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 18641,
            admin_token_env: Some("ZF_ADMIN_TOKEN".into()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StorageConfig {
    pub data_dir: PathBuf,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::from("data"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuntimeConfig {
    pub max_turns: u32,
    pub max_tool_calls_per_turn: u32,
    pub tool_timeout_secs: u64,
    pub run_timeout_secs: u64,
    pub max_tool_output_chars: usize,
    pub token_budget: Option<u64>,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            max_turns: 32,
            max_tool_calls_per_turn: 8,
            tool_timeout_secs: 60,
            run_timeout_secs: 900,
            max_tool_output_chars: 24_000,
            token_budget: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PolicyConfig {
    pub workspace_root: PathBuf,
    pub allow_write: bool,
    pub allow_shell: bool,
    pub denied_paths: Vec<String>,
}

impl Default for PolicyConfig {
    fn default() -> Self {
        Self {
            workspace_root: PathBuf::from("."),
            allow_write: false,
            allow_shell: false,
            denied_paths: vec![
                "private".into(),
                ".git".into(),
                "node_modules".into(),
                "target".into(),
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProviderConfig {
    pub id: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    pub api_key_env: Option<String>,
    pub default: bool,
    pub timeout_secs: u64,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            kind: ProviderKind::OpenAi,
            base_url: String::new(),
            model: String::new(),
            api_key_env: None,
            default: false,
            timeout_secs: 120,
            temperature: None,
            max_tokens: None,
        }
    }
}

impl ProviderConfig {
    pub fn resolve_api_key(&self) -> Result<Option<SecretString>> {
        match self.api_key_env.as_deref() {
            Some(name) if !name.trim().is_empty() => env::var(name)
                .map(|value| {
                    if value.trim().is_empty() {
                        None
                    } else {
                        Some(SecretString::from(value))
                    }
                })
                .map_err(|_| {
                    Error::Config(format!(
                        "provider {} requires environment variable {name}",
                        self.id
                    ))
                }),
            _ => Ok(None),
        }
    }

    pub fn redacted(&self) -> RedactedProviderConfig {
        RedactedProviderConfig {
            id: self.id.clone(),
            kind: self.kind,
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            api_key_env: self.api_key_env.clone(),
            default: self.default,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    #[serde(rename = "openai")]
    OpenAi,
    Responses,
    Anthropic,
}

#[derive(Debug, Clone, Serialize)]
pub struct RedactedProviderConfig {
    pub id: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    pub api_key_env: Option<String>,
    pub default: bool,
}
