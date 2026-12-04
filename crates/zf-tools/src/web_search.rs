use async_trait::async_trait;
use dom_query::Document;
use reqwest::{Client, StatusCode, Url};
use serde::Deserialize;
use serde_json::{json, Value};
use zf_core::{DangerLevel, Error, Result, ToolDefinition};

use crate::{Tool, ToolContext};

pub const WEB_SEARCH: &str = "web.search";
const DEFAULT_ENDPOINT: &str = "https://lite.duckduckgo.com/lite/";
const MAX_RESPONSE: usize = 512 * 1024;

pub(crate) struct WebSearch;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    query: String,
}

#[async_trait]
impl Tool for WebSearch {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: WEB_SEARCH.into(),
            description: "Search the public web for the user's request. Returns page titles, links and untrusted excerpts. Cite the links. Send only public search terms, never private messages, credentials or file contents.".into(),
            danger_level: DangerLevel::Read,
            requires_approval: false,
            parameters: json!({"type":"object","properties":{"query":{"type":"string","maxLength":300}},"required":["query"],"additionalProperties":false}),
        }
    }

    async fn execute(&self, context: &ToolContext, arguments: Value) -> Result<Value> {
        let args: Query = serde_json::from_value(arguments)?;
        let query = args.query.trim();
        if query.is_empty() || query.chars().count() > 300 || query.chars().any(char::is_control) {
            return Err(Error::InvalidRequest(
                "Enter a search query of 1–300 characters".into(),
            ));
        }
        // Only the operator can override the search endpoint. The model supplies a query, never a URL.
        let endpoint =
            std::env::var("ZF_WEB_SEARCH_ENDPOINT").unwrap_or_else(|_| DEFAULT_ENDPOINT.into());
        let mut url = Url::parse(&endpoint)
            .map_err(|_| Error::Config("invalid web search endpoint".into()))?;
        let loopback = matches!(url.host_str(), Some("127.0.0.1" | "[::1]"));
        if (url.scheme() != "https" && !(url.scheme() == "http" && loopback))
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(Error::Config("invalid web search endpoint".into()));
        }
        url.query_pairs_mut().append_pair("q", query);
        let client = Client::builder()
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Vesper/0.1")
            .redirect(reqwest::redirect::Policy::none())
            .timeout(context.timeout)
            .build()
            .map_err(|_| Error::Provider("Could not open web search".into()))?;
        let mut response = client
            .get(url)
            .send()
            .await
            .map_err(|_| Error::Provider("Could not connect to web search".into()))?;
        if response.status() != StatusCode::OK {
            return Err(Error::Provider(format!(
                "Web search returned HTTP {}",
                response.status().as_u16()
            )));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| Error::Provider("Web search response was interrupted".into()))?
        {
            if bytes.len() + chunk.len() > MAX_RESPONSE {
                return Err(Error::Provider("Web search response was too large".into()));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(json!({"query":query,"results": results(&String::from_utf8_lossy(&bytes))?}))
    }
}

fn results(html: &str) -> Result<Vec<Value>> {
    let document = Document::from(html);
    let mut results = Vec::new();
    let mut current: Option<Value> = None;
    for node in document.select(".result-link, .result-snippet").iter() {
        if let Some(href) = node.attr("href") {
            results.extend(current.take());
            if results.len() >= 6 {
                break;
            }
            if let Some(url) = result_url(&href) {
                current =
                    Some(json!({"title":short_text(&node.text(), 140),"url":url,"snippet":""}));
            }
        } else if let Some(result) = current.as_mut() {
            result["snippet"] = json!(short_text(&node.text(), 250));
        }
    }
    results.extend(current);
    if results.is_empty() && !document.select(".no-results").exists() {
        return Err(Error::Provider(
            "Web search did not return a readable results page".into(),
        ));
    }
    Ok(results)
}

fn short_text(text: &str, length: usize) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(length)
        .collect()
}

fn result_url(href: &str) -> Option<String> {
    let base = Url::parse(DEFAULT_ENDPOINT).ok()?;
    let mut url = base.join(href).ok()?;
    if matches!(
        url.host_str(),
        Some("duckduckgo.com" | "lite.duckduckgo.com")
    ) && url.path() == "/l/"
    {
        let target = url.query_pairs().find(|(name, _)| name == "uddg")?.1;
        url = Url::parse(&target).ok()?;
    }
    (matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.as_str().len() <= 512
        && !href.starts_with('#'))
    .then(|| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_public_links_and_snippets_and_rejects_challenge() {
        let html = r#"<a class='result-link' href='//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.org%2Fa&amp;rut=abc'>Example</a>
          <div class='result-snippet'>Hello <b>world</b></div>
          <a class='result-link' href='javascript:alert(1)'>Bad link</a>
          <div class='result-snippet'>Unrelated</div>"#;
        assert_eq!(
            results(html).unwrap(),
            vec![json!({"title":"Example","url":"https://example.org/a","snippet":"Hello world"})]
        );
        assert!(results("<form id='challenge-form'></form>").is_err());
        assert!(results("<p class='no-results'>No results</p>")
            .unwrap()
            .is_empty());
    }
}
