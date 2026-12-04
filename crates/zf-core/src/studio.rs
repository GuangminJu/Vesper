use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StudioConfig {
    pub profiles: Vec<StudioProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudioProfile {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub api_protocol: String,
    #[serde(default)]
    pub api_key_env: String,
    #[serde(default)]
    pub registry_vendor: String,
    #[serde(default)]
    pub system_prompt: String,
    #[serde(default)]
    pub astra: AstraSettings,
    pub timeout_secs: u64,
    pub model: String,
    pub models: Vec<StudioModel>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AstraSettings {
    pub vendor: String,
    pub cache_mode: String,
    pub thinking_mode: String,
    pub verbosity: String,
    pub thinking_budget: Option<u32>,
    pub max_output_tokens: Option<u32>,
    pub request_usage: Option<bool>,
    pub allow_private_network: Option<bool>,
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudioModel {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub tier: String,
    pub context_window: u64,
    pub currency: String,
    pub input_price: Option<f64>,
    pub output_price: Option<f64>,
    #[serde(default)]
    pub cached_input_price: Option<f64>,
    #[serde(default)]
    pub reasoning: Option<bool>,
    #[serde(default)]
    pub reasoning_levels: Vec<String>,
    #[serde(default)]
    pub max_output: Option<u32>,
    pub multimodal: bool,
    pub tool_calling: bool,
    pub enabled: bool,
}

impl StudioModel {
    pub fn basic(id: String) -> Self {
        Self {
            name: id.clone(),
            id,
            kind: "chat".into(),
            tier: "advanced".into(),
            context_window: 0,
            currency: "USD".into(),
            input_price: None,
            output_price: None,
            cached_input_price: None,
            reasoning: None,
            reasoning_levels: Vec::new(),
            max_output: None,
            multimodal: false,
            tool_calling: true,
            enabled: true,
        }
    }
}

impl StudioConfig {
    pub fn validate(&self) -> Result<()> {
        if self.profiles.len() > 100 {
            return Err(Error::Config("too many Studio profiles".into()));
        }
        let mut ids = HashSet::new();
        for profile in &self.profiles {
            let valid_text = |text: &str, max: usize| {
                !text.trim().is_empty()
                    && text.chars().count() <= max
                    && !text.chars().any(char::is_control)
            };
            let url = url::Url::parse(&profile.base_url)
                .map_err(|_| Error::Config("invalid Studio endpoint".into()))?;
            let private_http = url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
            if !(url.scheme() == "https" || private_http)
                || url.host().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
            {
                return Err(Error::Config(
                    "Studio endpoints require HTTPS or loopback HTTP and a plain URL".into(),
                ));
            }
            let env = &profile.api_key_env;
            if !env.is_empty()
                && (env.len() > 128
                    || !env
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                    || env.as_bytes()[0].is_ascii_digit())
            {
                return Err(Error::Config(
                    "invalid Studio credential environment variable".into(),
                ));
            }
            if !valid_text(&profile.id, 80)
                || !valid_text(&profile.name, 120)
                || !profile
                    .id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
                || !ids.insert(&profile.id)
                || !matches!(
                    profile.api_protocol.as_str(),
                    "chat" | "messages" | "responses"
                )
                || !(1..=3600).contains(&profile.timeout_secs)
                || profile.system_prompt.chars().count() > 12000
                || profile.registry_vendor.len() > 80
                || profile.models.is_empty()
                || profile.models.len() > 500
                || !profile
                    .models
                    .iter()
                    .any(|model| model.enabled && model.id == profile.model)
            {
                return Err(Error::Config(
                    "invalid Studio profile or default model".into(),
                ));
            }
            let mut models = HashSet::new();
            for model in &profile.models {
                let prices = [
                    model.input_price,
                    model.output_price,
                    model.cached_input_price,
                ];
                if !valid_text(&model.id, 200)
                    || !valid_text(&model.name, 120)
                    || !models.insert(&model.id)
                    || !matches!(model.kind.as_str(), "chat" | "image" | "video" | "other")
                    || !matches!(model.tier.as_str(), "standard" | "advanced" | "flagship")
                    || !matches!(model.currency.as_str(), "USD" | "CNY" | "EUR" | "JPY")
                    || model.context_window > 10_000_000
                    || model
                        .max_output
                        .is_some_and(|value| !(1..=10_000_000).contains(&value))
                    || model.reasoning_levels.len() > 8
                    || model.reasoning_levels.iter().any(|level| {
                        !matches!(
                            level.as_str(),
                            "none"
                                | "minimal"
                                | "low"
                                | "medium"
                                | "high"
                                | "xhigh"
                                | "max"
                                | "ultra"
                        )
                    })
                    || prices
                        .into_iter()
                        .flatten()
                        .any(|price| !(0.0..=1_000_000.0).contains(&price))
                {
                    return Err(Error::Config("invalid or duplicate Studio model".into()));
                }
            }
        }
        Ok(())
    }
}
