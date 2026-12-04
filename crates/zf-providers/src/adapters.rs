//! AstraAgent model_adapters.py, anthropic_messages.py and openai_responses.py
//! request mapping. The provider implementations own the transport.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use zf_core::{CompletionRequest, ProviderKind, Role};

pub fn vendor<'a>(endpoint: &str, selected: &'a str) -> &'a str {
    if !matches!(selected, "" | "auto") {
        return selected;
    }
    let parsed = reqwest::Url::parse(endpoint).ok();
    match parsed.as_ref().and_then(reqwest::Url::host_str) {
        Some("api.openai.com") => "openai",
        Some("api.deepseek.com") => "deepseek",
        Some("api.anthropic.com" | "api.claude.com") => "anthropic",
        Some("open.bigmodel.cn" | "api.z.ai") => "glm",
        _ => "generic",
    }
}

pub fn effort(request: &CompletionRequest) -> &str {
    if request.model_supports_reasoning == Some(false) {
        return "default";
    }
    request.reasoning.as_deref().unwrap_or("default")
}

fn openai_effort<'a>(model: &str, effort: &'a str) -> &'a str {
    if starts(model, &["o1", "o3", "o4"]) {
        return match effort {
            "none" | "minimal" => "low",
            "xhigh" | "max" => "high",
            _ => effort,
        };
    }
    if model.starts_with("gpt-6") {
        return match effort {
            "none" if starts(model, &["gpt-6-sol", "gpt-6-luna"]) => "none",
            "none" | "minimal" => "low",
            other => other,
        };
    }
    if model.starts_with("gpt-5.1") {
        return match effort {
            "minimal" => "none",
            "xhigh" | "max" => "high",
            _ => effort,
        };
    }
    if model.starts_with("gpt-5.") {
        return match effort {
            "minimal" => "low",
            "max" => "xhigh",
            _ => effort,
        };
    }
    match effort {
        "none" => "minimal",
        "xhigh" | "max" => "high",
        _ => effort,
    }
}

fn starts(model: &str, families: &[&str]) -> bool {
    families.iter().any(|prefix| model.starts_with(prefix))
}

pub fn openai(
    body: &mut Value,
    request: &CompletionRequest,
    model: &str,
    id: &str,
    protocol: ProviderKind,
    vendor: &str,
) {
    let effort = effort(request);
    let family = model.to_ascii_lowercase();
    if vendor == "openai" {
        let supported = starts(&family, &["gpt-5", "gpt-6", "o1", "o3", "o4"]);
        if supported && effort != "default" {
            let mapped = openai_effort(&family, effort);
            if protocol == ProviderKind::Responses {
                body["reasoning"] = json!({"effort":mapped});
            } else {
                body["reasoning_effort"] = json!(mapped);
            }
        }
        if protocol == ProviderKind::Responses
            && supported
            && request.model_supports_reasoning != Some(false)
        {
            body["include"] = json!(["reasoning.encrypted_content"]);
        }
        if request.adapter.cache_mode != "off" {
            let prefix: Vec<_> = request
                .messages
                .iter()
                .filter(|message| message.role == Role::System)
                .map(|message| message.content.as_str())
                .collect();
            let data = json!({"provider":id,"model":family,"system":prefix});
            let digest = format!("{:x}", Sha256::digest(data.to_string().as_bytes()));
            body["prompt_cache_key"] = json!(format!("astra-{}", &digest[..48]));
        }
        if supported && protocol == ProviderKind::OpenAi {
            let fields = body.as_object_mut().expect("OpenAI body is an object");
            if let Some(limit) = fields.remove("max_tokens") {
                fields.insert("max_completion_tokens".into(), limit);
            }
            if effort != "none" {
                fields.remove("temperature");
            }
        }
    }
    if protocol == ProviderKind::Responses
        && matches!(
            request.adapter.verbosity.as_str(),
            "low" | "medium" | "high"
        )
    {
        body["text"] = json!({"verbosity":request.adapter.verbosity});
    }
    if !matches!(vendor, "deepseek" | "glm")
        || protocol != ProviderKind::OpenAi
        || request.model_supports_reasoning == Some(false)
    {
        return;
    }
    let mut enabled = effort != "none";
    let glm_52 = vendor == "glm" && family.starts_with("glm-5.2");
    let glm_53 = vendor == "glm" && family.starts_with("glm-5.3");
    if glm_52 && effort == "minimal" {
        enabled = false;
    }
    if glm_53 {
        enabled = true;
    }
    if vendor == "deepseek" || starts(&family, &["glm-4.5", "glm-4.6", "glm-4.7", "glm-5"]) {
        body["thinking"] = json!({"type":if enabled {"enabled"}else{"disabled"}});
    }
    if enabled
        && effort != "default"
        && (glm_52 || glm_53 || starts(&family, &["deepseek-flash", "deepseek-v4"]))
    {
        let mapped = match effort {
            "none" | "low" | "minimal" if !glm_52 => "low",
            "xhigh" if glm_52 || glm_53 => "max",
            "max" => "max",
            _ => "high",
        };
        body["reasoning_effort"] = json!(mapped);
    }
    if enabled {
        body.as_object_mut()
            .expect("Chat body is an object")
            .remove("temperature");
        if vendor == "deepseek" {
            if let Some(messages) = body["messages"].as_array_mut() {
                for (message, source) in messages.iter_mut().zip(&request.messages) {
                    if message["role"] == "assistant" {
                        if let Some(reasoning) = source.provider_state["deepseek"].as_str() {
                            message["reasoning_content"] = json!(reasoning);
                        }
                    }
                }
            }
        }
    }
}

pub fn anthropic(body: &mut Value, request: &CompletionRequest, model: &str, system: &str) {
    let settings = &request.adapter;
    // Anthropic setting defaults remain unchanged for existing raw provider configs.
    if matches!(settings.cache_mode.as_str(), "auto" | "5m" | "1h") {
        let mut marker = json!({"type":"ephemeral"});
        if settings.cache_mode == "1h" {
            marker["ttl"] = json!("1h");
        }
        if !system.is_empty() {
            body["system"] = json!([{"type":"text","text":system,"cache_control":marker}]);
        } else if let Some(last) = body["tools"]
            .as_array_mut()
            .and_then(|tools| tools.last_mut())
        {
            last["cache_control"] = marker;
        } else {
            body["cache_control"] = marker;
        }
    }
    let family = model.to_ascii_lowercase().replace('.', "-");
    let contains = |patterns: &[&str]| patterns.iter().any(|part| family.contains(part));
    let adaptive_required = contains(&[
        "opus-4-7", "opus-4-8", "opus-5", "sonnet-5", "haiku-5", "mythos", "fable",
    ]);
    let adaptive = adaptive_required
        || settings.thinking_mode == "adaptive"
        || (matches!(settings.thinking_mode.as_str(), "" | "auto")
            && contains(&["4-6", "4-7", "4-8", "-5", "mythos", "fable"]));
    let effort = effort(request);
    let effort = if effort == "none" && contains(&["opus-5-5", "sonnet-5-5", "mythos", "fable"]) {
        "low"
    } else {
        effort
    };
    let explicit = matches!(settings.thinking_mode.as_str(), "adaptive" | "budget");
    if request.model_supports_reasoning == Some(false) || (effort == "default" && !explicit) {
        return;
    }
    if effort == "none" {
        body["thinking"] = json!({"type":"disabled"});
        return;
    }
    if adaptive {
        body["thinking"] = json!({"type":"adaptive"});
        if effort != "default" {
            let level = match effort {
                "minimal" => "low",
                "xhigh" if !adaptive_required => "high",
                other => other,
            };
            body["output_config"] = json!({"effort":level});
        }
    } else {
        let budget = if settings.thinking_mode == "budget" {
            settings.thinking_budget.unwrap_or(4096)
        } else {
            match effort {
                "minimal" => 1024,
                "low" => 2048,
                "high" => 8192,
                "xhigh" => 12288,
                "max" => 16384,
                _ => 4096,
            }
        };
        let max = body["max_tokens"].as_u64().unwrap_or(4096);
        if max < 1025 {
            return;
        }
        body["thinking"] =
            json!({"type":"enabled","budget_tokens":u64::from(budget).clamp(1024,max-1)});
    }
    body.as_object_mut()
        .expect("Messages body is an object")
        .remove("temperature");
}

#[cfg(test)]
mod tests {
    use super::*;
    use zf_core::{AstraSettings, Message};

    #[test]
    fn chat_keeps_deepseek_reasoning_and_maps_explicit_effort() {
        let mut prior = Message::assistant("checking", Vec::new());
        prior.provider_state = json!({"deepseek":"prior reasoning"});
        let request = CompletionRequest {
            messages: vec![prior],
            reasoning: Some("max".into()),
            ..Default::default()
        };
        let mut payload = json!({"messages":[{"role":"assistant"}],"temperature":0.5});
        openai(
            &mut payload,
            &request,
            "deepseek-v4",
            "fixture",
            ProviderKind::OpenAi,
            "deepseek",
        );
        assert_eq!(payload["reasoning_effort"], "max");
        assert_eq!(
            payload["messages"][0]["reasoning_content"],
            "prior reasoning"
        );
        assert!(payload.get("temperature").is_none());
        assert!(serde_json::to_value(&request.messages[0])
            .unwrap()
            .get("provider_state")
            .is_none());
    }

    #[test]
    fn anthropic_cache_and_thinking_are_applied_to_the_wire_request() {
        let request = CompletionRequest {
            adapter: AstraSettings {
                cache_mode: "1h".into(),
                thinking_mode: "budget".into(),
                thinking_budget: Some(4096),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut payload = json!({"system":"stable prefix","max_tokens":3000,"temperature":0.5});
        anthropic(&mut payload, &request, "claude-sonnet-4-5", "stable prefix");
        assert_eq!(payload["thinking"]["budget_tokens"], 2999);
        assert_eq!(payload["system"][0]["cache_control"]["ttl"], "1h");
        assert!(payload.get("temperature").is_none());
    }
}
