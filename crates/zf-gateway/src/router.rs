use std::collections::BTreeMap;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use url::Url;
use zf_core::{Error, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteRule {
    pub prefix: String,
    pub upstream: String,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct ExternalRouter {
    rules: BTreeMap<String, RouteRule>,
    client: Client,
}

impl ExternalRouter {
    pub fn new(rules: Vec<RouteRule>) -> Result<Self> {
        for rule in &rules {
            let url = Url::parse(&rule.upstream)
                .map_err(|error| Error::Config(format!("invalid upstream: {error}")))?;
            if !matches!(url.scheme(), "http" | "https") {
                return Err(Error::Config("upstream must use http or https".into()));
            }
            if rule.prefix.is_empty() {
                return Err(Error::Config("route prefix cannot be empty".into()));
            }
        }
        Ok(Self {
            rules: rules
                .into_iter()
                .map(|rule| (rule.prefix.clone(), rule))
                .collect(),
            client: Client::new(),
        })
    }

    pub async fn proxy(&self, path: &str, body: Vec<u8>) -> Result<reqwest::Response> {
        let rule = self
            .rules
            .iter()
            .filter(|(prefix, _)| path.starts_with(prefix.as_str()))
            .max_by_key(|(prefix, _)| prefix.len())
            .map(|(_, rule)| rule)
            .filter(|rule| rule.enabled)
            .ok_or_else(|| Error::NotFound(format!("no route for {path}")))?;
        let upstream = format!("{}/{}", rule.upstream.trim_end_matches('/'), path);
        self.client
            .post(upstream)
            .header("content-type", "application/json")
            .body(body)
            .send()
            .await
            .map_err(|error| Error::Provider(format!("upstream request failed: {error}")))
    }
}
