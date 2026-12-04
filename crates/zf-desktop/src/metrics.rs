use anyhow::{anyhow, ensure, Result};
use dom_query::Document;
use reqwest::{Client, Url};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Deserialize)]
pub(crate) struct Metric {
    url: String,
    selector: String,
    attr: String,
}

pub(crate) async fn read(metric: Metric) -> Result<Value> {
    let url = Url::parse(&metric.url).map_err(|_| anyhow!("metricUrl"))?;
    ensure!(
        url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && (url.scheme() == "https"
                || url.scheme() == "http"
                    && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))),
        "metricUrl"
    );
    ensure!(
        !metric.selector.is_empty() && metric.selector.len() <= 500 && metric.attr.len() <= 64,
        "metricSelector"
    );
    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|_| anyhow!("metricNetwork"))?;
    ensure!(
        response.status().is_success(),
        "HTTP {}",
        response.status().as_u16()
    );
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow!("metricNetwork"))?
    {
        ensure!(bytes.len() + chunk.len() <= 2 * 1024 * 1024, "metricSize");
        bytes.extend_from_slice(&chunk);
    }
    let html = String::from_utf8_lossy(&bytes);
    let document = Document::from(html.as_ref());
    let nodes = document
        .try_select(&metric.selector)
        .ok_or_else(|| anyhow!("metricSelector"))?;
    let node = nodes.first();
    ensure!(node.exists(), "metricSelector");
    let value = match metric.attr.as_str() {
        "text" | "" => node.text(),
        "html" => node.inner_html(),
        attr => node.attr(attr).ok_or_else(|| anyhow!("metricSelector"))?,
    };
    Ok(json!({"value":value.trim().chars().take(4000).collect::<String>()}))
}
