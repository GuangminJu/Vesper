use std::collections::BTreeMap;

use async_trait::async_trait;
use reqwest::Client;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::{json, Value};
use zf_core::{
    CompletionRequest, CompletionResponse, Error, FinishReason, Message, ProviderConfig,
    ProviderKind, Result, Role, ToolCall, ToolDefinition, Usage,
};

use crate::{sse, Provider, StreamDelta, StreamSink};

#[derive(Clone)]
pub struct AnthropicProvider {
    id: String,
    endpoint: String,
    model: String,
    api_key: Option<SecretString>,
    client: Client,
    temperature: Option<f32>,
    max_tokens: Option<u32>,
}

impl std::fmt::Debug for AnthropicProvider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AnthropicProvider")
            .field("id", &self.id)
            .field("endpoint", &self.endpoint)
            .field("model", &self.model)
            .field("api_key_configured", &self.api_key.is_some())
            .finish_non_exhaustive()
    }
}

impl AnthropicProvider {
    pub fn new(config: &ProviderConfig) -> Result<Self> {
        Self::with_key(config, config.resolve_api_key()?)
    }

    pub fn with_key(config: &ProviderConfig, api_key: Option<SecretString>) -> Result<Self> {
        let endpoint = join_messages_endpoint(&config.base_url);
        let client = Client::builder()
            .timeout(std::time::Duration::from_secs(config.timeout_secs))
            .build()
            .map_err(|error| Error::Provider(error.to_string()))?;
        Ok(Self {
            id: config.id.clone(),
            endpoint,
            model: config.model.clone(),
            api_key,
            client,
            temperature: config.temperature,
            max_tokens: config.max_tokens,
        })
    }
}

#[async_trait]
impl Provider for AnthropicProvider {
    fn id(&self) -> &str {
        &self.id
    }

    fn kind(&self) -> ProviderKind {
        ProviderKind::Anthropic
    }

    async fn complete(&self, request: CompletionRequest) -> Result<CompletionResponse> {
        self.request(request, None).await
    }

    async fn complete_streaming(
        &self,
        request: CompletionRequest,
        on_text: &mut StreamSink<'_>,
    ) -> Result<CompletionResponse> {
        self.request(request, Some(on_text)).await
    }
}

impl AnthropicProvider {
    async fn request(
        &self,
        request: CompletionRequest,
        on_text: Option<&mut StreamSink<'_>>,
    ) -> Result<CompletionResponse> {
        let mut body = json!({
            "model": if request.model.is_empty() { &self.model } else { &request.model },
            "messages": anthropic_messages(&request.messages),
            "max_tokens": request.max_tokens.or(self.max_tokens).unwrap_or(4096),
        });
        let system = request
            .messages
            .iter()
            .filter(|message| message.role == Role::System)
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
        if !system.is_empty() {
            body["system"] = json!(system);
        }
        if let Some(temperature) = request.temperature.or(self.temperature) {
            body["temperature"] = json!(temperature);
        }
        if !request.tools.is_empty() {
            body["tools"] = Value::Array(
                request
                    .tools
                    .iter()
                    .map(|tool| {
                        json!({
                            "name": tool.name.replace('.', "_"),
                            "description": tool.description,
                            "input_schema": tool.parameters,
                        })
                    })
                    .collect(),
            );
        }

        let model = body["model"].as_str().unwrap_or_default().to_owned();
        crate::adapters::anthropic(&mut body, &request, &model, &system);
        let streaming = on_text.is_some();
        if streaming {
            body["stream"] = json!(true);
        }

        let mut builder = self
            .client
            .post(&self.endpoint)
            .header("anthropic-version", "2023-06-01")
            .json(&body);
        if streaming {
            builder = builder.header(reqwest::header::ACCEPT, sse::STREAM_ACCEPT);
        }
        if let Some(api_key) = &self.api_key {
            builder = builder.header("x-api-key", api_key.expose_secret());
        }
        let response = builder
            .send()
            .await
            .map_err(|error| Error::Provider(format!("{} request failed: {error}", self.id)))?;
        let status = response.status();
        let network_error = format!("{} response stream failed", self.id);
        let body =
            sse::CompletionBody::open(response, streaming && status.is_success(), &network_error)
                .await?;
        if status.is_success() && body.is_stream() {
            let mut ignore = |_: StreamDelta<'_>| {};
            let parsed = read_stream(body, on_text.unwrap_or(&mut ignore)).await?;
            return finish(parsed, &request.tools);
        }
        let text = body.text(64 * 1024 * 1024, &network_error).await?;
        if !status.is_success() {
            return Err(Error::Provider(format!(
                "{} returned HTTP {}: {}",
                self.id,
                status.as_u16(),
                clip(&text, 2_000)
            )));
        }
        let parsed: AnthropicResponse = serde_json::from_str(&text)
            .map_err(|error| Error::Provider(format!("{} invalid JSON: {error}", self.id)))?;
        finish(parsed, &request.tools)
    }
}

#[derive(Default)]
struct StreamBlock {
    content: Value,
    input: String,
}

async fn read_stream(
    body: sse::CompletionBody,
    on_text: &mut StreamSink<'_>,
) -> Result<AnthropicResponse> {
    let mut message: Option<AnthropicResponse> = None;
    let mut done = false;
    let mut blocks = BTreeMap::<u64, StreamBlock>::new();
    sse::read(body, "Anthropic response stream failed", |kind, data| {
        if data.trim().is_empty() {
            return Ok(false);
        }
        let event: Value = serde_json::from_str(data)?;
        match event["type"].as_str().or(Some(kind)) {
            Some("message_start") => {
                message = Some(serde_json::from_value(event["message"].clone())?)
            }
            Some("content_block_start" | "content_block_delta") => {
                let index = event["index"].as_u64().ok_or_else(|| {
                    Error::Provider("Anthropic stream is missing a block index".into())
                })?;
                if event["type"] == "content_block_start" {
                    let content = event["content_block"].clone();
                    if matches!(
                        content["type"].as_str(),
                        Some("thinking" | "redacted_thinking")
                    ) {
                        on_text(StreamDelta::Thinking);
                    }
                    if content["type"] == "text" {
                        if let Some(text) = content["text"].as_str().filter(|text| !text.is_empty())
                        {
                            on_text(StreamDelta::Text(text));
                        }
                    }
                    blocks.insert(
                        index,
                        StreamBlock {
                            content,
                            input: String::new(),
                        },
                    );
                } else {
                    let block = blocks.get_mut(&index).ok_or_else(|| {
                        Error::Provider("Anthropic stream delta precedes its block".into())
                    })?;
                    let delta = &event["delta"];
                    let field = match delta["type"].as_str() {
                        Some("text_delta") => Some("text"),
                        Some("thinking_delta") => Some("thinking"),
                        Some("signature_delta") => Some("signature"),
                        Some("input_json_delta") => {
                            block
                                .input
                                .push_str(delta["partial_json"].as_str().unwrap_or_default());
                            None
                        }
                        _ => None,
                    };
                    if let Some(field) = field {
                        let text = delta[field].as_str().unwrap_or_default();
                        if field == "text" && !text.is_empty() {
                            on_text(StreamDelta::Text(text));
                        }
                        if let Value::String(previous) = &mut block.content[field] {
                            previous.push_str(text);
                        } else {
                            block.content[field] = json!(text);
                        }
                    }
                }
            }
            Some("message_delta") => {
                let message = message.as_mut().ok_or_else(|| {
                    Error::Provider("Anthropic stream delta precedes the message".into())
                })?;
                if let Some(reason) = event["delta"]["stop_reason"].as_str() {
                    message.stop_reason = Some(reason.to_owned());
                }
                if let Some(tokens) = event["usage"]["input_tokens"].as_u64() {
                    message.usage.input_tokens = tokens;
                }
                if let Some(tokens) = event["usage"]["output_tokens"].as_u64() {
                    message.usage.output_tokens = tokens;
                }
            }
            Some("message_stop") => {
                done = true;
                return Ok(true);
            }
            Some("error") => return Err(sse::provider_error("Anthropic", &event)),
            _ => {}
        }
        Ok(false)
    })
    .await?;
    let mut message = message.filter(|_| done).ok_or_else(|| {
        Error::Provider("Anthropic response stream ended before completion".into())
    })?;
    for mut block in blocks.into_values() {
        if !block.input.trim().is_empty() {
            block.content["input"] = serde_json::from_str(&block.input)?;
        }
        message.content.push(block.content);
    }
    Ok(message)
}

fn finish(parsed: AnthropicResponse, tools: &[ToolDefinition]) -> Result<CompletionResponse> {
    let mut content = String::new();
    let mut tool_calls = Vec::new();
    let mut reusable = false;
    for block in &parsed.content {
        match serde_json::from_value::<AnthropicContent>(block.clone()).ok() {
            Some(AnthropicContent::Text { text }) => content.push_str(&text),
            Some(AnthropicContent::ToolUse { id, name, input }) => {
                let name = tools
                    .iter()
                    .find(|tool| tool.name.replace('.', "_") == name)
                    .map(|tool| tool.name.clone())
                    .unwrap_or(name);
                tool_calls.push(ToolCall {
                    id,
                    name,
                    arguments: input,
                });
            }
            None if matches!(
                block["type"].as_str(),
                Some("thinking" | "redacted_thinking")
            ) =>
            {
                reusable = true
            }
            None => {}
        }
    }
    let mut message = Message::assistant(content, tool_calls);
    if reusable {
        message.provider_state = json!({"anthropic":parsed.content});
    }
    Ok(CompletionResponse {
        message,
        usage: Usage {
            input_tokens: parsed.usage.input_tokens,
            output_tokens: parsed.usage.output_tokens,
        },
        finish_reason: match parsed.stop_reason.as_deref() {
            Some("tool_use") => FinishReason::ToolCalls,
            Some("max_tokens") => FinishReason::Length,
            Some("end_turn") | None => FinishReason::Stop,
            Some(other) => FinishReason::Other(other.to_string()),
        },
    })
}

fn anthropic_messages(messages: &[Message]) -> Value {
    let mut output: Vec<Value> = Vec::new();
    for message in messages {
        if let Some(content) = message.provider_state.get("anthropic") {
            output.push(json!({"role":"assistant","content":content}));
            continue;
        }
        match message.role {
            Role::System => continue,
            Role::User => {
                if let Some(images) = message.provider_state["image_urls"].as_array() {
                    let mut blocks = vec![json!({"type":"text","text":message.content})];
                    blocks.extend(
                        images
                            .iter()
                            .filter_map(Value::as_str)
                            .filter_map(|url| url.strip_prefix("data:image/png;base64,"))
                            .map(|data| {
                                json!({"type":"image","source":{
                                    "type":"base64","media_type":"image/png","data":data
                                }})
                            }),
                    );
                    if let Some(previous) =
                        output.last_mut().filter(|value| value["role"] == "user")
                    {
                        if let Some(content) = previous["content"].as_array_mut() {
                            content.extend(blocks);
                            continue;
                        }
                    }
                    output.push(json!({"role":"user","content":blocks}));
                } else {
                    output.push(json!({"role":"user","content":message.content}));
                }
            }
            Role::Assistant if message.tool_calls.is_empty() => output.push(json!({
                "role": "assistant",
                "content": message.content,
            })),
            Role::Assistant => {
                let mut blocks = Vec::new();
                if !message.content.is_empty() {
                    blocks.push(json!({"type": "text", "text": message.content}));
                }
                for call in &message.tool_calls {
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": call.id,
                        "name": call.name.replace('.', "_"),
                        "input": call.arguments,
                    }));
                }
                output.push(json!({"role": "assistant", "content": blocks}));
            }
            Role::Tool => {
                let block = json!({
                    "type": "tool_result",
                    "tool_use_id": message.tool_call_id.clone().unwrap_or_default(),
                    "content": message.content,
                });
                if let Some(previous) = output.last_mut() {
                    if previous["role"] == "user" {
                        if let Some(blocks) = previous["content"].as_array_mut() {
                            blocks.push(block);
                            continue;
                        }
                    }
                }
                output.push(json!({"role": "user", "content": [block]}));
            }
        }
    }
    Value::Array(output)
}

fn join_messages_endpoint(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if base.ends_with("/messages") {
        base.to_string()
    } else if base.ends_with("/v1") {
        format!("{base}/messages")
    } else {
        format!("{base}/v1/messages")
    }
}

fn clip(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_string()
    } else {
        format!("{}...", text.chars().take(limit).collect::<String>())
    }
}

#[derive(Debug, Deserialize)]
struct AnthropicResponse {
    content: Vec<Value>,
    stop_reason: Option<String>,
    usage: AnthropicUsage,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum AnthropicContent {
    Text {
        text: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
}

#[derive(Debug, Deserialize)]
struct AnthropicUsage {
    input_tokens: u64,
    output_tokens: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_results_are_grouped_into_one_user_message() {
        let messages = vec![
            Message::assistant(
                "",
                vec![
                    ToolCall {
                        id: "a".into(),
                        name: "fs.read".into(),
                        arguments: serde_json::json!({}),
                    },
                    ToolCall {
                        id: "b".into(),
                        name: "fs.read".into(),
                        arguments: serde_json::json!({}),
                    },
                ],
            ),
            Message::tool("a", "one"),
            Message::tool("b", "two"),
        ];
        let converted = anthropic_messages(&messages);
        assert_eq!(converted.as_array().unwrap().len(), 2);
        assert_eq!(converted[1]["content"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn endpoint_join_is_idempotent() {
        assert_eq!(
            join_messages_endpoint("https://example.test/"),
            "https://example.test/v1/messages"
        );
        assert_eq!(
            join_messages_endpoint("https://example.test/v1/messages"),
            "https://example.test/v1/messages"
        );
    }
}
