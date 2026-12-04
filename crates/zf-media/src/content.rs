use std::path::{Path, PathBuf};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use zf_core::{Error, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentItem {
    pub id: String,
    pub title: String,
    pub source_url: Option<String>,
    pub local_path: Option<PathBuf>,
    pub metadata: serde_json::Value,
}

#[async_trait]
pub trait ContentSource: Send + Sync {
    fn name(&self) -> &str;
    async fn search(&self, query: &str, limit: usize) -> Result<Vec<ContentItem>>;
    async fn resolve(&self, item: &ContentItem) -> Result<ContentItem>;
}

#[derive(Debug, Clone)]
pub struct LocalContentSource {
    root: PathBuf,
}

impl LocalContentSource {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }
}

#[async_trait]
impl ContentSource for LocalContentSource {
    fn name(&self) -> &str {
        "local"
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<ContentItem>> {
        let query = query.to_lowercase();
        let mut items = Vec::new();
        for entry in std::fs::read_dir(&self.root).map_err(Error::Io)? {
            let entry = entry.map_err(Error::Io)?;
            let name = entry.file_name().to_string_lossy().to_string();
            if name.to_lowercase().contains(&query) {
                items.push(ContentItem {
                    id: format!("local:{}", entry.path().display()),
                    title: name,
                    source_url: None,
                    local_path: Some(entry.path()),
                    metadata: serde_json::json!({}),
                });
            }
            if items.len() >= limit {
                break;
            }
        }
        Ok(items)
    }

    async fn resolve(&self, item: &ContentItem) -> Result<ContentItem> {
        Ok(item.clone())
    }
}

#[derive(Debug, Clone)]
pub struct HttpContentSource {
    endpoint: String,
    client: reqwest::Client,
}

impl HttpContentSource {
    pub fn new(endpoint: String) -> Self {
        Self {
            endpoint,
            client: reqwest::Client::new(),
        }
    }
}

#[async_trait]
impl ContentSource for HttpContentSource {
    fn name(&self) -> &str {
        "http"
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<ContentItem>> {
        let response = self
            .client
            .get(&self.endpoint)
            .query(&[("q", query), ("limit", &limit.to_string())])
            .send()
            .await
            .map_err(|error| Error::Tool(format!("content search failed: {error}")))?;
        if !response.status().is_success() {
            return Err(Error::Tool(format!(
                "content source returned HTTP {}",
                response.status()
            )));
        }
        response
            .json::<Vec<ContentItem>>()
            .await
            .map_err(|error| Error::Tool(format!("invalid content response: {error}")))
    }

    async fn resolve(&self, item: &ContentItem) -> Result<ContentItem> {
        Ok(item.clone())
    }
}

#[allow(dead_code)]
fn _path(_: &Path) {}
