use std::{collections::BTreeMap, fs, path::Path};

use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zf_core::{ProviderConfig, StudioModel, StudioProfile};

use crate::{
    community::crypt,
    studio::{atomic, Studio},
};

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Credential {
    endpoint: String,
    protected: String,
}

#[derive(Default, Serialize)]
pub(crate) struct Report {
    added: usize,
    skipped: usize,
    protected_keys: usize,
}

fn vault(data: &Path) -> std::path::PathBuf {
    data.join("astra-provider-keys.json")
}

pub(crate) fn read_vault(data: &Path) -> Result<BTreeMap<String, Credential>> {
    match fs::read(vault(data)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn write_vault(data: &Path, keys: &BTreeMap<String, Credential>) -> Result<()> {
    atomic(&vault(data), &serde_json::to_vec(keys)?)
}

pub(crate) fn protect_key(endpoint: &str, secret: &str) -> Result<Credential> {
    ensure!(
        !secret.is_empty() && secret.len() <= 4096 && !secret.chars().any(char::is_control),
        "Invalid API key"
    );
    Ok(Credential {
        endpoint: endpoint.to_owned(),
        protected: STANDARD.encode(crypt(secret.as_bytes(), true).map_err(anyhow::Error::msg)?),
    })
}

pub(crate) fn load_keys(
    data: &Path,
) -> BTreeMap<String, impl Fn(&ProviderConfig) -> Option<SecretString>> {
    let values = read_vault(data).unwrap_or_default();
    values
        .into_iter()
        .map(|(name, item)| {
            (name, move |provider: &ProviderConfig| {
                if item.endpoint != provider.base_url {
                    return None;
                }
                decode(&item.protected)
            })
        })
        .collect()
}

fn decode(value: &str) -> Option<SecretString> {
    let bytes = STANDARD.decode(value).ok()?;
    let text = String::from_utf8(crypt(&bytes, false).ok()?).ok()?;
    (!text.is_empty() && !text.contains(['\r', '\n', '\0'])).then(|| SecretString::from(text))
}

pub(crate) async fn import(studio: &Studio, data: &Path, path: &Path) -> Result<Report> {
    ensure!(
        fs::metadata(path)?.len() <= 4 * 1024 * 1024,
        "Astra provider file exceeds 4 MiB"
    );
    let rows: Vec<Value> =
        serde_json::from_slice(&fs::read(path)?).context("Invalid Astra provider file")?;
    let mut profiles = studio.profiles()?;
    let file = vault(data);
    let mut keys: BTreeMap<String, Credential> = match fs::read(&file) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(error) => return Err(error.into()),
    };
    let mut report = Report::default();
    for row in rows {
        let Some(profile) = convert(&row) else {
            report.skipped += 1;
            continue;
        };
        if profiles.iter().any(|entry| entry.id == profile.id) {
            report.skipped += 1;
            continue;
        }
        if let Some(protected) = row["api_key_dpapi"]
            .as_str()
            .filter(|value| decode(value).is_some())
        {
            keys.insert(
                profile.api_key_env.clone(),
                Credential {
                    endpoint: profile.base_url.clone(),
                    protected: protected.into(),
                },
            );
            report.protected_keys += 1;
        }
        profiles.push(profile);
        report.added += 1;
    }
    if report.added > 0 {
        atomic(&file, &serde_json::to_vec(&keys)?)?;
        studio.save_profiles(profiles).await?;
    }
    Ok(report)
}

fn convert(input: &Value) -> Option<StudioProfile> {
    let id = input["id"].as_str()?;
    let generated_id = format!("astra-{id}");
    let env = generated_id.replace(['-', '.'], "_").to_uppercase();
    let base_url = input["base_url"].as_str()?.trim_end_matches('/').to_owned();
    let protocol = match input["api_protocol"].as_str() {
        Some(protocol @ ("messages" | "responses")) => protocol,
        _ if input["vendor"] == "anthropic" => "messages",
        _ => "chat",
    };
    let mut models = Vec::new();
    for model in input["models"].as_array().into_iter().flatten() {
        let Some(id) = model["id"].as_str() else {
            continue;
        };
        let mut item = StudioModel::basic(id.into());
        item.name = model["name"]
            .as_str()
            .unwrap_or(id)
            .chars()
            .take(120)
            .collect();
        if let Some(kind @ ("chat" | "image" | "video" | "other")) = model["kind"].as_str() {
            item.kind = kind.into();
        } else {
            item.kind = match input["type"].as_str() {
                Some("image_api") => "image",
                Some("video_api") => "video",
                _ => "chat",
            }
            .into();
        }
        item.enabled = model["enabled"].as_bool().unwrap_or(true);
        item.multimodal = model["multimodal"].as_bool().unwrap_or(false);
        item.tool_calling = model["tool_calling"].as_bool().unwrap_or(true);
        item.reasoning = model["reasoning"].as_bool();
        item.reasoning_levels =
            serde_json::from_value(model["reasoning_levels"].clone()).unwrap_or_default();
        item.tier = model["tier"].as_str().unwrap_or("advanced").into();
        item.currency = model["currency"].as_str().unwrap_or("USD").into();
        item.input_price = model["input_price"].as_f64();
        item.output_price = model["output_price"].as_f64();
        item.cached_input_price = model["cached_input_price"].as_f64();
        item.context_window = model["context_window"].as_u64().unwrap_or_default();
        item.max_output = model["max_output"]
            .as_u64()
            .or_else(|| input["max_output_tokens"].as_u64())
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| *value > 0);
        models.push(item);
    }
    let model = input["model"].as_str().unwrap_or_default();
    if models.is_empty() && !model.is_empty() {
        models.push(StudioModel::basic(model.into()));
    }
    let model = models
        .iter()
        .find(|entry| entry.id == model && entry.enabled)
        .or_else(|| models.iter().find(|entry| entry.enabled))?
        .id
        .clone();
    let protected = !input["api_key_dpapi"].is_null()
        || input["api_key"].as_str().is_some_and(|key| !key.is_empty())
        || input["auth_type"] == "openai_oauth";
    let profile = StudioProfile {
        id: generated_id,
        name: input["name"]
            .as_str()
            .unwrap_or(id)
            .chars()
            .take(120)
            .collect(),
        base_url,
        api_protocol: protocol.into(),
        api_key_env: if protected { env } else { String::new() },
        registry_vendor: input["registry_vendor"].as_str().unwrap_or_default().into(),
        system_prompt: input["system_prompt"].as_str().unwrap_or_default().into(),
        astra: serde_json::from_value(serde_json::json!({
            "vendor":input["vendor"].as_str().unwrap_or("auto"),
            "cache_mode":input["cache_mode"].as_str().unwrap_or("auto"),
            "thinking_mode":input["thinking_mode"].as_str().unwrap_or("auto"),
            "verbosity":input["verbosity"].as_str().unwrap_or("default"),
            "thinking_budget":input["thinking_budget"].as_u64(),
            "max_output_tokens":input["max_output_tokens"].as_u64(),
            "request_usage":input["request_usage"].as_bool(),
            "allow_private_network":input["allow_private_network"].as_bool(),
            "capabilities":input["capabilities"].as_array().cloned().unwrap_or_default()
        }))
        .ok()?,
        timeout_secs: input["timeout"].as_u64().unwrap_or(120),
        model,
        models,
    };
    let check = zf_core::StudioConfig {
        profiles: vec![profile.clone()],
    };
    check.validate().ok()?;
    Some(profile)
}
