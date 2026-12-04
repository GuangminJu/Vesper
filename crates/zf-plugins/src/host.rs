use std::{
    collections::BTreeMap,
    process::Stdio,
    sync::{Arc, Mutex},
};

use serde_json::{json, Value};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{ChildStdin, Command},
};
use zf_core::{Error, Result};

use crate::PluginEntry;

#[derive(Debug, Clone)]
pub struct PluginHost {
    inner: Arc<tokio::sync::Mutex<HostInner>>,
}

#[derive(Debug)]
struct HostInner {
    stdin: Option<ChildStdin>,
    child: Option<tokio::process::Child>,
    next_id: u64,
    pending: Arc<Mutex<BTreeMap<u64, tokio::sync::oneshot::Sender<Value>>>>,
}

impl PluginHost {
    pub async fn start(entry: &PluginEntry) -> Result<Self> {
        if entry.command.trim().is_empty() {
            return Err(Error::InvalidRequest(
                "plugin command cannot be empty".into(),
            ));
        }
        let mut child = Command::new(&entry.command)
            .args(&entry.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| Error::Tool(format!("failed to start plugin: {error}")))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::Tool("plugin stdin unavailable".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::Tool("plugin stdout unavailable".into()))?;
        let pending = Arc::new(Mutex::new(BTreeMap::<
            u64,
            tokio::sync::oneshot::Sender<Value>,
        >::new()));
        let reader_pending = Arc::clone(&pending);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(value) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if let Some(id) = value.get("id").and_then(Value::as_u64) {
                    if let Some(sender) = reader_pending.lock().unwrap().remove(&id) {
                        let _ = sender.send(value);
                    }
                }
            }
            reader_pending.lock().unwrap().clear();
        });
        Ok(Self {
            inner: Arc::new(tokio::sync::Mutex::new(HostInner {
                stdin: Some(stdin),
                child: Some(child),
                next_id: 1,
                pending,
            })),
        })
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        let (id, receiver) = {
            let mut inner = self.inner.lock().await;
            let id = inner.next_id;
            inner.next_id += 1;
            let (sender, receiver) = tokio::sync::oneshot::channel();
            inner.pending.lock().unwrap().insert(id, sender);
            (id, receiver)
        };
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        {
            let mut inner = self.inner.lock().await;
            let stdin = inner
                .stdin
                .as_mut()
                .ok_or_else(|| Error::Tool("plugin stdin is closed".into()))?;
            stdin.write_all(format!("{request}\n").as_bytes()).await?;
            stdin.flush().await?;
        }
        let response = receiver
            .await
            .map_err(|_| Error::Tool("plugin response channel closed".into()))?;
        if let Some(error) = response.get("error") {
            return Err(Error::Tool(error.to_string()));
        }
        response
            .get("result")
            .cloned()
            .ok_or_else(|| Error::Tool("plugin response has no result".into()))
    }

    pub async fn shutdown(&self) -> Result<()> {
        let mut inner = self.inner.lock().await;
        inner.stdin.take();
        if let Some(mut child) = inner.child.take() {
            let _ = child.kill().await;
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct PythonAdapter {
    pub executable: String,
    pub script: String,
}

impl PythonAdapter {
    pub fn entry(&self) -> PluginEntry {
        PluginEntry {
            command: self.executable.clone(),
            args: vec![self.script.clone()],
        }
    }
}
