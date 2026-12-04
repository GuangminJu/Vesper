use std::{
    sync::{Arc, Weak},
    time::Duration,
};

use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::OnceCell;
use zf_core::{Error, Result, RunOptions, RunStatus};
use zf_jobs::{Job, JobHandler, JobKind, JobScheduler, JobState, JobStore};
use zf_knowledge::MemoryStore;

use crate::{service::parse, Kernel};

pub(crate) struct Panels {
    kernel: Weak<Kernel>,
    automations: OnceCell<Automations>,
}

struct Automations {
    store: JobStore,
    scheduler: Arc<JobScheduler>,
}

impl Drop for Automations {
    fn drop(&mut self) {
        self.scheduler.cancel();
    }
}

impl Panels {
    pub(crate) fn new(kernel: &Arc<Kernel>) -> Self {
        Self {
            kernel: Arc::downgrade(kernel),
            automations: OnceCell::new(),
        }
    }

    async fn automations(&self) -> Result<&Automations> {
        self.automations
            .get_or_try_init(|| async {
                let kernel = self.kernel.upgrade().ok_or(Error::Cancelled)?;
                let store =
                    JobStore::open(kernel.config().storage.data_dir.join("automations.db"))?;
                let handler = ScheduledPrompt {
                    kernel: self.kernel.clone(),
                    store: store.clone(),
                };
                let scheduler = JobScheduler::spawn(store.clone(), Arc::new(handler));
                Ok(Automations { store, scheduler })
            })
            .await
    }

    pub(crate) async fn dispatch(&self, method: &str, params: Value) -> Result<Value> {
        let kernel = self.kernel.upgrade().ok_or(Error::Cancelled)?;
        let config = kernel.model_config();
        let data = &config.storage.data_dir;
        match method {
            "workspace.info" => Ok(json!({
                "workspace": config.policy.workspace_root,
                "allow_write": config.policy.allow_write,
                "allow_shell": config.policy.allow_shell,
                "providers": config.providers.iter().map(|provider| json!({
                    "id": provider.id,
                    "name": config.studio.profiles.iter().find(|profile| profile.id == provider.id).map(|profile|profile.name.as_str()).unwrap_or(&provider.id),
                    "model": provider.model,
                    "models": config.studio.profiles.iter().find(|profile| profile.id == provider.id)
                        .map(|profile| profile.models.iter().filter(|model| model.kind == "chat" && model.enabled)
                            .map(|model| json!({"id":model.id,"name":model.name,"reasoning":model.reasoning,"reasoning_levels":model.reasoning_levels})).collect::<Vec<_>>())
                        .unwrap_or_default(),
                })).collect::<Vec<_>>(),
            })),
            "automation.list" => {
                let jobs = self.automations().await?.store.list(100)?;
                Ok(json!(jobs))
            }
            "automation.add" => {
                let input: AutomationInput = parse(params)?;
                let kind = match input.interval_minutes {
                    Some(minutes) if (1..=43_200).contains(&minutes) => JobKind::Interval {
                        seconds: minutes * 60,
                    },
                    Some(_) => {
                        return Err(Error::InvalidRequest(
                            "Interval must be 1–43200 minutes".into(),
                        ))
                    }
                    None => JobKind::Once,
                };
                let name = input.name.trim().to_owned();
                zf_jobs::validate_job_name(&name)?;
                let prompt = input.prompt.trim().to_owned();
                if prompt.is_empty() || prompt.chars().count() > 16_000 {
                    return Err(Error::InvalidRequest(
                        "Enter a prompt of 1–16000 characters".into(),
                    ));
                }
                let store = &self.automations().await?.store;
                let session =
                    kernel.create_session(name.clone(), json!({"source":"automation"}))?;
                let added = store.add(
                    name,
                    kind,
                    json!({"session_id":session.id,"prompt":prompt}),
                    1,
                );
                if added.is_err() {
                    let _ = kernel.delete_session(&session.id);
                }
                Ok(json!(added?))
            }
            "automation.cancel" => {
                let item: IdParam = parse(params)?;
                let cancelled = self.automations().await?.store.cancel(&item.id)?;
                Ok(json!({"cancelled":cancelled}))
            }
            "memory.list" => Ok(json!(MemoryStore::open(data.join("memory.db"))?.list(50)?)),
            "memory.add" => {
                let item: MemoryInput = parse(params)?;
                let content = item.content.trim().to_owned();
                if content.is_empty() || content.chars().count() > 16_000 {
                    return Err(Error::InvalidRequest(
                        "Enter memory text of 1–16000 characters".into(),
                    ));
                }
                Ok(json!(MemoryStore::open(data.join("memory.db"))?.add(
                    content,
                    item.tags,
                    json!({"source":"workbench"})
                )?))
            }
            "memory.search" => {
                let item: QueryParam = parse(params)?;
                let query = format!("\"{}\"", item.query.trim().replace('"', "\"\""));
                Ok(json!(
                    MemoryStore::open(data.join("memory.db"))?.search(&query, 50)?
                ))
            }
            "memory.delete" => {
                let item: IdParam = parse(params)?;
                let deleted = MemoryStore::open(data.join("memory.db"))?.delete(&item.id)?;
                Ok(json!({"deleted":deleted}))
            }
            _ => Err(Error::MethodNotFound(method.into())),
        }
    }
}

#[derive(Deserialize)]
struct AutomationInput {
    name: String,
    prompt: String,
    interval_minutes: Option<u64>,
}

#[derive(Deserialize)]
struct IdParam {
    id: String,
}

#[derive(Deserialize)]
struct QueryParam {
    query: String,
}

#[derive(Deserialize)]
struct MemoryInput {
    content: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct ScheduledInput {
    session_id: String,
    prompt: String,
}

struct ScheduledPrompt {
    kernel: Weak<Kernel>,
    store: JobStore,
}

#[async_trait::async_trait]
impl JobHandler for ScheduledPrompt {
    async fn handle(&self, job: &Job) -> Result<()> {
        let kernel = self.kernel.upgrade().ok_or(Error::Cancelled)?;
        let input: ScheduledInput = parse(job.payload.clone())?;
        let run = kernel.start_run(&input.session_id, input.prompt, RunOptions::default())?;
        let mut checks = tokio::time::interval(Duration::from_millis(500));
        loop {
            checks.tick().await;
            if self.store.get(&job.id)?.state == JobState::Cancelled {
                kernel.cancel_run(&run.id)?;
                return Ok(());
            }
            let current = kernel.storage().get_run(&run.id)?;
            match current.status {
                RunStatus::Completed => return Ok(()),
                status if status.is_terminal() => {
                    let error = current.error.unwrap_or_else(|| format!("{status:?}"));
                    return Err(Error::Provider(error));
                }
                _ => {}
            }
        }
    }
}
