use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{bail, ensure, Context, Result};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::Mutex;
use uuid::Uuid;
use zf_core::{Config, ProviderConfig, ProviderKind, StudioConfig, StudioModel, StudioProfile};

const MAX_IMAGES: usize = 400;

#[derive(Deserialize)]
struct ProfileEdit {
    profile: StudioProfile,
    #[serde(default)]
    key: String,
    #[serde(default)]
    clear_key: bool,
    #[serde(default)]
    create: bool,
    #[serde(default)]
    make_default: bool,
}

pub(crate) struct Studio {
    config_path: PathBuf,
    images: PathBuf,
    records: Mutex<Option<Vec<ImageJob>>>,
}

#[derive(Clone, Serialize, Deserialize)]
struct ImageJob {
    id: Uuid,
    provider: String,
    model: String,
    prompt: String,
    size: String,
    quality: Option<String>,
    background: Option<String>,
    status: String,
    error: Option<String>,
}

#[derive(Deserialize)]
struct CreateImage {
    provider: String,
    model: String,
    prompt: String,
    size: String,
    key: Option<String>,
    quality: Option<String>,
    background: Option<String>,
}

impl Studio {
    pub(crate) fn new(config_path: PathBuf, data: &Path) -> Arc<Self> {
        Arc::new(Self {
            config_path,
            images: data.join("images"),
            records: Mutex::new(None),
        })
    }

    pub(crate) async fn dispatch(self: &Arc<Self>, method: &str, params: Value) -> Result<Value> {
        match method {
            "studio.discover" => self.discover(serde_json::from_value(params)?, "").await,
            "studio.discoverDraft" => {
                let draft: ProfileEdit = serde_json::from_value(params)?;
                self.discover(draft.profile, &draft.key).await
            }
            "studio.modelList" => {
                let id: String = serde_json::from_value(params)?;
                let profile = self
                    .profiles()?
                    .into_iter()
                    .find(|profile| profile.id == id)
                    .context("Provider not found")?;
                self.discover(profile, "").await
            }
            "studio.providerList" => self.provider_status(),
            "studio.saveProvider" => self.save_provider(serde_json::from_value(params)?).await,
            "studio.deleteProvider" => self.delete_provider(serde_json::from_value(params)?).await,
            "studio.readMetric" => crate::metrics::read(serde_json::from_value(params)?).await,
            "studio.workspace" => Ok(json!(Config::load(&self.config_path)?.policy)),
            "studio.saveWorkspace" => {
                let _lock = self.records.lock().await;
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Workspace {
                    workspace_root: PathBuf,
                    allow_write: bool,
                    allow_shell: bool,
                }
                let value: Workspace = serde_json::from_value(params)?;
                ensure!(
                    !value.workspace_root.as_os_str().is_empty() && value.workspace_root.is_dir(),
                    "workspaceFolderMissing"
                );
                let mut document =
                    fs::read_to_string(&self.config_path)?.parse::<toml_edit::DocumentMut>()?;
                if !document.contains_key("policy") {
                    document["policy"] = toml_edit::Item::Table(toml_edit::Table::new());
                }
                document["policy"]["workspace_root"] =
                    toml_edit::value(value.workspace_root.to_string_lossy().as_ref());
                document["policy"]["allow_write"] = toml_edit::value(value.allow_write);
                document["policy"]["allow_shell"] = toml_edit::value(value.allow_shell);
                let proposed = document.to_string();
                toml::from_str::<Config>(&proposed)?.validate()?;
                atomic(&self.config_path, proposed.as_bytes())?;
                Ok(json!({"restart_required":true}))
            }
            "studio.profiles" => Ok(json!(self.profiles()?)),
            "studio.save" => {
                let profiles = serde_json::from_value(params)
                    .map_err(|_| anyhow::anyhow!("Invalid model profiles"))?;
                self.save_profiles(profiles).await?;
                Ok(json!({"restart_required":true}))
            }
            "image.profiles" => self.image_profiles(),
            "image.list" => {
                let mut records = self.records.lock().await;
                self.load_records(&mut records)?;
                Ok(json!(records.as_ref().unwrap()))
            }
            "image.create" => {
                let request = serde_json::from_value(params)
                    .map_err(|_| anyhow::anyhow!("Invalid image request"))?;
                self.create(request).await
            }
            "image.delete" => {
                let id = serde_json::from_value::<Uuid>(params)?;
                let mut guard = self.records.lock().await;
                self.load_records(&mut guard)?;
                let records = guard.as_mut().unwrap();
                let index = records
                    .iter()
                    .position(|job| job.id == id)
                    .ok_or_else(|| anyhow::anyhow!("Image record not found"))?;
                ensure!(
                    records[index].status != "running",
                    "Wait for this image task to finish"
                );
                let removed = records.remove(index);
                if let Err(error) = self.write_records(records) {
                    records.insert(index, removed);
                    return Err(error);
                }
                match fs::remove_file(self.images.join(format!("{id}.png"))) {
                    Ok(()) => {}
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
                Ok(json!({"deleted":true}))
            }
            _ => bail!("Unknown Studio method"),
        }
    }

    async fn discover(&self, mut profile: StudioProfile, supplied: &str) -> Result<Value> {
        if profile.models.is_empty() {
            profile.model = "discovery".into();
            profile
                .models
                .push(StudioModel::basic(profile.model.clone()));
        }
        StudioConfig {
            profiles: vec![profile.clone()],
        }
        .validate()?;
        let config = Config::load(&self.config_path)?;
        let provider = provider_config(&profile, &profile.model);
        let keys = crate::astra::load_keys(&config.storage.data_dir);
        let key = provider.resolve_api_key().ok().flatten().or_else(|| {
            keys.get(&profile.api_key_env)
                .and_then(|key| key(&provider))
        });
        let key = if supplied.is_empty() {
            key
        } else {
            ensure!(
                supplied.len() <= 4096 && !supplied.chars().any(char::is_control),
                "Invalid API key"
            );
            Some(SecretString::from(supplied.to_owned()))
        };
        ensure!(
            profile.api_key_env.is_empty() || key.is_some(),
            "Provider key required"
        );
        let base = profile.base_url.trim_end_matches('/');
        let suffix = if provider.kind == ProviderKind::Anthropic && !base.ends_with("/v1") {
            "/v1/models"
        } else {
            "/models"
        };
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let mut request = client.get(format!("{base}{suffix}"));
        if provider.kind == ProviderKind::Anthropic {
            request = request.header("anthropic-version", "2023-06-01");
        }
        if let Some(key) = &key {
            use secrecy::ExposeSecret;
            request = if provider.kind == ProviderKind::Anthropic {
                request.header("x-api-key", key.expose_secret())
            } else {
                request.bearer_auth(key.expose_secret())
            };
        }
        let mut response = request
            .send()
            .await
            .map_err(|_| anyhow::anyhow!("Could not reach provider"))?;
        ensure!(
            response.status().is_success(),
            "Model discovery returned HTTP {}",
            response.status().as_u16()
        );
        let mut data = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                data.len() + chunk.len() <= 4 * 1024 * 1024,
                "Model catalog exceeds 4 MiB"
            );
            data.extend_from_slice(&chunk);
        }
        let body: Value = serde_json::from_slice(&data)?;
        let items = body["data"]
            .as_array()
            .context("Provider did not return a model list")?;
        Ok(json!(items
            .iter()
            .filter_map(|item| item["id"].as_str())
            .take(500)
            .collect::<Vec<_>>()))
    }

    pub(crate) fn profiles(&self) -> Result<Vec<StudioProfile>> {
        let config = Config::load(&self.config_path)?;
        let mut profiles = config.studio.profiles;
        let mut chat = config.providers;
        chat.sort_by_key(|provider| !provider.default);
        for provider in chat {
            if profiles.iter().any(|profile| profile.id == provider.id) {
                continue;
            }
            profiles.push(StudioProfile {
                id: provider.id.clone(),
                name: provider.id,
                api_protocol: match provider.kind {
                    ProviderKind::Anthropic => "messages",
                    ProviderKind::Responses => "responses",
                    ProviderKind::OpenAi => "chat",
                }
                .into(),
                base_url: provider.base_url,
                api_key_env: provider.api_key_env.unwrap_or_default(),
                registry_vendor: String::new(),
                system_prompt: String::new(),
                astra: Default::default(),
                timeout_secs: provider.timeout_secs,
                models: vec![StudioModel::basic(provider.model.clone())],
                model: provider.model,
            });
        }
        Ok(profiles)
    }

    fn provider_status(&self) -> Result<Value> {
        let cfg = Config::load(&self.config_path)?;
        let imported = crate::astra::load_keys(&cfg.storage.data_dir);
        let records: Vec<_> = self
            .profiles()?
            .into_iter()
            .map(|profile| {
                let provider = provider_config(&profile, &profile.model);
                let has_key = imported
                    .get(&profile.api_key_env)
                    .and_then(|key| key(&provider))
                    .is_some()
                    || provider.resolve_api_key().ok().flatten().is_some();
                json!({"profile":profile,"has_key":has_key})
            })
            .collect();
        Ok(json!({"profiles":records,"default":cfg.default_provider().map(|item|&item.id)}))
    }

    async fn save_provider(&self, edit: ProfileEdit) -> Result<Value> {
        let _lock = self.records.lock().await;
        let cfg = Config::load(&self.config_path)?;
        let mut profiles = self.profiles()?;
        let mut profile = edit.profile;
        if edit.create {
            ensure!(profile.id.is_empty(), "New provider must have an empty ID");
            profile.id = format!("provider-{}", Uuid::new_v4().simple());
        }
        let id = profile.id.clone();
        ensure!(
            id != crate::community_models::PROVIDER,
            "Reserved provider ID"
        );
        let old_index = profiles.iter().position(|p| p.id == id);
        ensure!(
            edit.create || old_index.is_some(),
            "Provider no longer exists"
        );
        let old_slot = old_index.map(|index| profiles[index].api_key_env.clone());
        let mut keys = crate::astra::read_vault(&cfg.storage.data_dir)?;
        let previous = keys.clone();
        if !edit.key.is_empty() {
            let slot = format!(
                "ZF_LOCAL_{}",
                Uuid::new_v4().simple().to_string().to_uppercase()
            );
            keys.insert(
                slot.clone(),
                crate::astra::protect_key(&profile.base_url, &edit.key)?,
            );
            profile.api_key_env = slot;
        } else if edit.clear_key {
            profile.api_key_env.clear();
        }
        if let Some(index) = old_index {
            profiles[index] = profile;
        } else {
            profiles.push(profile);
        }
        if edit.make_default {
            let index = profiles
                .iter()
                .position(|p| p.id == id)
                .expect("saved provider");
            ensure!(
                pick_chat(&profiles[index]).is_some(),
                "Default provider needs an enabled chat model"
            );
            let first = profiles.remove(index);
            profiles.insert(0, first);
        } else if let Some(default) = cfg.default_provider() {
            if let Some(index) = profiles.iter().position(|p| p.id == default.id) {
                let first = profiles.remove(index);
                profiles.insert(0, first);
            }
        }
        let vault_changed = old_slot.is_some_and(|slot| {
            !profiles.iter().any(|p| p.api_key_env == slot) && keys.remove(&slot).is_some()
        });
        let vault_changed = vault_changed || !edit.key.is_empty();
        if vault_changed {
            crate::astra::write_vault(&cfg.storage.data_dir, &keys)?;
        }
        if let Err(error) = self.write_profiles(profiles) {
            if vault_changed {
                crate::astra::write_vault(&cfg.storage.data_dir, &previous)?;
            }
            return Err(error);
        }
        Ok(json!({"id":id}))
    }

    async fn delete_provider(&self, id: String) -> Result<Value> {
        let _lock = self.records.lock().await;
        let mut profiles = self.profiles()?;
        let index = profiles
            .iter()
            .position(|p| p.id == id)
            .context("Provider not found")?;
        let removed = profiles.remove(index);
        let cfg = Config::load(&self.config_path)?;
        let mut keys = crate::astra::read_vault(&cfg.storage.data_dir)?;
        let previous = keys.clone();
        let changed = !profiles
            .iter()
            .any(|p| p.api_key_env == removed.api_key_env)
            && keys.remove(&removed.api_key_env).is_some();
        if changed {
            crate::astra::write_vault(&cfg.storage.data_dir, &keys)?;
        }
        if let Err(error) = self.write_profiles(profiles) {
            if changed {
                crate::astra::write_vault(&cfg.storage.data_dir, &previous)?;
            }
            return Err(error);
        }
        Ok(json!({"deleted":true}))
    }

    pub(crate) async fn save_profiles(&self, profiles: Vec<StudioProfile>) -> Result<()> {
        let _lock = self.records.lock().await;
        self.write_profiles(profiles)
    }

    fn write_profiles(&self, profiles: Vec<StudioProfile>) -> Result<()> {
        let mut config = Config::load(&self.config_path)?;
        config.studio = StudioConfig { profiles };
        config.studio.validate()?;

        let mut chat = Vec::new();
        for profile in &config.studio.profiles {
            if let Some(model) = pick_chat(profile) {
                let mut provider = provider_config(profile, &model.id);
                provider.default = chat.is_empty();
                if let Some(previous) = config.providers.iter().find(|item| item.id == profile.id) {
                    provider.temperature = previous.temperature;
                    provider.max_tokens = previous.max_tokens;
                }
                chat.push(provider);
            }
        }
        config.providers = chat;
        config.validate()?;
        // Replace only the model sections; preserve unrelated settings and comments.
        let original = fs::read_to_string(&self.config_path)?;
        let mut document = original.parse::<toml_edit::DocumentMut>()?;
        let generated = toml::to_string_pretty(&config)?.parse::<toml_edit::DocumentMut>()?;
        for key in ["providers", "studio"] {
            if let Some(section) = generated.get(key) {
                document[key] = section.clone();
            } else {
                document.remove(key);
            }
        }
        atomic(&self.config_path, document.to_string().as_bytes())
    }

    fn image_profiles(&self) -> Result<Value> {
        let config = Config::load(&self.config_path)?;
        let imported = crate::astra::load_keys(&config.storage.data_dir);
        let mut entries = Vec::new();
        for profile in config
            .studio
            .profiles
            .iter()
            .filter(|profile| profile.api_protocol == "chat")
        {
            for model in profile
                .models
                .iter()
                .filter(|model| model.enabled && model.kind == "image")
            {
                let missing_key = !profile.api_key_env.is_empty()
                    && std::env::var(&profile.api_key_env)
                        .map_or(true, |key| key.trim().is_empty())
                    && imported
                        .get(&profile.api_key_env)
                        .and_then(|key| key(&provider_config(profile, &model.id)))
                        .is_none();
                entries.push(json!({"provider":profile.id,"name":profile.name,"model":model.id,"label":model.name,"missing_key":missing_key}));
            }
        }
        Ok(json!(entries))
    }

    async fn create(self: &Arc<Self>, mut request: CreateImage) -> Result<Value> {
        request.prompt = request.prompt.trim().to_owned();
        ensure!(
            !request.prompt.is_empty() && request.prompt.chars().count() <= 8000,
            "Enter a prompt of 1–8000 characters"
        );
        request.size = request.size.trim().to_ascii_lowercase().replace('*', "x");
        ensure!(valid_image_size(&request.size), "Unsupported image size");
        ensure!(
            request.quality.as_deref().is_none_or(|quality| matches!(
                quality,
                "auto" | "low" | "medium" | "high" | "xhigh" | "max" | "standard" | "hd"
            )),
            "Unsupported image quality"
        );
        ensure!(
            request
                .background
                .as_deref()
                .is_none_or(|background| matches!(background, "auto" | "opaque" | "transparent")),
            "Unsupported image background"
        );
        let config = Config::load(&self.config_path)?;
        let profile = config
            .studio
            .profiles
            .iter()
            .find(|profile| {
                profile.id == request.provider
                    && profile.api_protocol == "chat"
                    && profile.models.iter().any(|model| {
                        model.enabled && model.kind == "image" && model.id == request.model
                    })
            })
            .ok_or_else(|| anyhow::anyhow!("Configure an enabled image model first"))?;
        let provider = provider_config(profile, &request.model);
        let key = match request.key {
            Some(value) if !value.trim().is_empty() => {
                ensure!(
                    value.len() <= 4096 && !value.contains(['\r', '\n', '\0']),
                    "Invalid image API key"
                );
                Some(SecretString::from(value.trim().to_string()))
            }
            _ => {
                let imported = crate::astra::load_keys(&config.storage.data_dir);
                let key = provider.resolve_api_key().ok().flatten().or_else(|| {
                    imported
                        .get(&profile.api_key_env)
                        .and_then(|key| key(&provider))
                });
                ensure!(
                    provider.api_key_env.is_none() || key.is_some(),
                    "Enter the image provider API key"
                );
                key
            }
        };
        let job = ImageJob {
            id: Uuid::new_v4(),
            provider: request.provider,
            model: request.model,
            prompt: request.prompt,
            size: request.size,
            quality: request.quality,
            background: request.background,
            status: "running".into(),
            error: None,
        };
        {
            let mut guard = self.records.lock().await;
            self.load_records(&mut guard)?;
            let records = guard.as_mut().unwrap();
            ensure!(
                records.iter().filter(|job| job.status == "running").count() < 2,
                "Two image tasks are already running"
            );
            ensure!(records.len() < MAX_IMAGES, "Image history is full");
            records.insert(0, job.clone());
            if let Err(error) = self.write_records(records) {
                records.remove(0);
                return Err(error);
            }
        }
        let studio = Arc::clone(self);
        let work = job.clone();
        tokio::spawn(async move {
            let generated = zf_media::generate_png(
                &provider,
                &work.prompt,
                &work.size,
                work.quality.as_deref(),
                work.background.as_deref(),
                key,
            )
            .await;
            let result = match generated {
                Ok(bytes) => atomic(&studio.images.join(format!("{}.png", work.id)), &bytes),
                Err(error) => Err(error.into()),
            };
            let mut guard = studio.records.lock().await;
            if let Some(records) = guard.as_mut() {
                if let Some(record) = records.iter_mut().find(|record| record.id == work.id) {
                    let (status, error) = match result {
                        Ok(()) => ("ready", None),
                        Err(error) => ("failed", Some(error.to_string())),
                    };
                    record.status = status.into();
                    record.error = error;
                }
                let _ = studio.write_records(records);
            }
        });
        Ok(json!(job))
    }

    fn load_records(&self, guard: &mut Option<Vec<ImageJob>>) -> Result<()> {
        if guard.is_some() {
            return Ok(());
        }
        let mut records: Vec<ImageJob> = match fs::read(self.images.join("jobs.json")) {
            Ok(data) => serde_json::from_slice(&data)?,
            Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        let mut changed = false;
        for record in &mut records {
            if record.status == "running" {
                if self.images.join(format!("{}.png", record.id)).is_file() {
                    record.status = "ready".into();
                } else {
                    record.status = "failed".into();
                    record.error =
                        Some("The desktop window closed before rendering finished".into());
                }
                changed = true;
            }
        }
        if changed {
            self.write_records(&records)?;
        }
        *guard = Some(records);
        Ok(())
    }

    fn write_records(&self, records: &[ImageJob]) -> Result<()> {
        fs::create_dir_all(&self.images)?;
        atomic(
            &self.images.join("jobs.json"),
            &serde_json::to_vec(records)?,
        )
    }

    pub(crate) async fn image(&self, path: &str) -> Option<Vec<u8>> {
        let id = path
            .strip_prefix("/generated/")?
            .strip_suffix(".png")?
            .parse::<Uuid>()
            .ok()?;
        tokio::fs::read(self.images.join(format!("{id}.png")))
            .await
            .ok()
    }
}

fn valid_image_size(size: &str) -> bool {
    if size == "auto" {
        return true;
    }
    let Some((width, height)) = size.split_once('x') else {
        return false;
    };
    let (Ok(width), Ok(height)) = (width.parse::<u32>(), height.parse::<u32>()) else {
        return false;
    };
    (256..=4096).contains(&width) && (256..=4096).contains(&height)
}

#[async_trait::async_trait]
impl zf_kernel::chat_images::ChatImageTools for Studio {
    fn models(&self) -> zf_core::Result<Value> {
        let profiles = self.image_profiles().map_err(image_tool_error)?;
        let models: Vec<_> = profiles
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| item["missing_key"] == false)
            .cloned()
            .collect();
        Ok(json!({"models":models}))
    }

    async fn generate(
        self: Arc<Self>,
        request: zf_kernel::chat_images::ChatImageRequest,
        visual: bool,
    ) -> zf_core::Result<zf_kernel::chat_images::ChatImageOutput> {
        let models = self.models()?;
        let selected = models["models"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|item| {
                request
                    .provider
                    .as_deref()
                    .is_none_or(|provider| item["provider"] == provider)
                    && request
                        .model
                        .as_deref()
                        .is_none_or(|model| item["model"] == model)
            })
            .ok_or_else(|| {
                zf_core::Error::Tool("Choose an enabled image model with valid credentials.".into())
            })?;
        let job = self
            .create(CreateImage {
                provider: selected["provider"].as_str().unwrap_or_default().into(),
                model: selected["model"].as_str().unwrap_or_default().into(),
                prompt: request.prompt,
                size: request.size.unwrap_or_else(|| "1024x1024".into()),
                quality: request.quality,
                background: request.background,
                key: None,
            })
            .await
            .map_err(image_tool_error)?;
        let submitted: ImageJob = serde_json::from_value(job)?;
        let completed = loop {
            let record = {
                let records = self.records.lock().await;
                records
                    .as_ref()
                    .and_then(|records| records.iter().find(|job| job.id == submitted.id))
                    .cloned()
            }
            .ok_or_else(|| zf_core::Error::Tool("Image record is unavailable.".into()))?;
            match record.status.as_str() {
                "ready" => break record,
                "running" => tokio::time::sleep(std::time::Duration::from_millis(160)).await,
                _ => {
                    return Err(zf_core::Error::Tool(
                        record
                            .error
                            .unwrap_or_else(|| "Image generation failed.".into()),
                    ))
                }
            }
        };
        let src = format!("/generated/{}.png", completed.id);
        let preview = if visual {
            if let Some(bytes) = self.image(&src).await {
                tokio::task::spawn_blocking(move || zf_media::image_preview(&bytes))
                    .await
                    .ok()
                    .and_then(std::result::Result::ok)
            } else {
                None
            }
        } else {
            None
        };
        Ok(zf_kernel::chat_images::ChatImageOutput {
            attachment: json!({"kind":"image","id":completed.id,"src":src,"provider":completed.provider,
                "model":completed.model,"size":completed.size,"quality":completed.quality,
                "background":completed.background,"visual_feedback":preview.is_some()}),
            preview,
        })
    }
}

fn image_tool_error(error: anyhow::Error) -> zf_core::Error {
    zf_core::Error::Tool(error.to_string())
}

fn pick_chat(profile: &StudioProfile) -> Option<&StudioModel> {
    let mut enabled = profile
        .models
        .iter()
        .filter(|model| model.enabled && model.kind == "chat");
    enabled
        .clone()
        .find(|model| model.id == profile.model)
        .or_else(|| enabled.next())
}

fn provider_config(profile: &StudioProfile, model: &str) -> ProviderConfig {
    ProviderConfig {
        id: profile.id.clone(),
        kind: match profile.api_protocol.as_str() {
            "messages" => ProviderKind::Anthropic,
            "responses" => ProviderKind::Responses,
            _ => ProviderKind::OpenAi,
        },
        base_url: profile.base_url.clone(),
        model: model.into(),
        api_key_env: (!profile.api_key_env.is_empty()).then(|| profile.api_key_env.clone()),
        timeout_secs: profile.timeout_secs,
        ..Default::default()
    }
}

pub(crate) fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let directory = path.parent().unwrap_or(Path::new("."));
    let mut output = tempfile::NamedTempFile::new_in(directory)?;
    output.write_all(bytes)?;
    output.as_file().sync_all()?;
    output.persist(path)?;
    Ok(())
}
