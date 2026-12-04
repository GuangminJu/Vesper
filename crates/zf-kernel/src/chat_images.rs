use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};
use zf_core::{DangerLevel, Result, ToolDefinition};

pub const LIST: &str = "list_image_models";
pub const GENERATE: &str = "image_gen";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatImageRequest {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub size: Option<String>,
    pub quality: Option<String>,
    pub background: Option<String>,
    pub prompt: String,
}

pub struct ChatImageOutput {
    pub attachment: Value,
    pub preview: Option<String>,
}

#[async_trait]
pub trait ChatImageTools: Send + Sync {
    fn models(&self) -> Result<Value>;
    async fn generate(
        self: Arc<Self>,
        request: ChatImageRequest,
        preview: bool,
    ) -> Result<ChatImageOutput>;
}

pub(crate) fn requested(input: &str) -> bool {
    let input = input.to_lowercase();
    [
        "/image",
        "生图",
        "出图",
        "画一张",
        "画一幅",
        "画个",
        "帮我画",
        "给我画",
        "绘制",
        "生成图片",
        "生成一张",
        "重新生成",
        "再生成",
        "插画",
        "generate an image",
        "create an image",
        "draw an image",
        "draw a picture",
        "regenerate the image",
    ]
    .iter()
    .any(|phrase| input.contains(phrase))
}

pub(crate) fn definitions() -> [ToolDefinition; 2] {
    [
        ToolDefinition {
            name: LIST.into(),
            description: "List enabled image models and their saved provider IDs. Choose a configured model before rendering.".into(),
            danger_level: DangerLevel::Read,
            requires_approval: false,
            parameters: json!({"type":"object","properties":{},"additionalProperties":false}),
        },
        ToolDefinition {
            name: GENERATE.into(),
            description: "Generate one image from a refined prompt, preserving the user's requested content. If actual visual feedback shows problems, refine the prompt and retry once. Never claim to have inspected pixels you did not receive.".into(),
            danger_level: DangerLevel::Write,
            requires_approval: true,
            parameters: json!({"type":"object","required":["prompt"],"additionalProperties":false,"properties":{
                "provider":{"type":"string","description":"Configured provider ID from list_image_models"},
                "model":{"type":"string","description":"Configured image model ID"},
                "prompt":{"type":"string","description":"Complete revised image prompt"},
                "size":{"type":"string","description":"auto or width x height"},
                "quality":{"type":"string","enum":["auto","low","medium","high","xhigh","max","standard","hd"]},
                "background":{"type":"string","enum":["auto","opaque","transparent"]}
            }}),
        },
    ]
}
