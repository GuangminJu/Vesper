use std::collections::HashSet;

use serde_json::{json, Value};
use zf_core::{DangerLevel, Error, Result, ToolDefinition};

pub(crate) fn is_interaction(name: &str) -> bool {
    matches!(name, "user.question" | "plan.review")
}

pub(crate) fn definitions() -> [ToolDefinition; 2] {
    [
        ToolDefinition {
            name: "user.question".into(),
            description: "Ask the user to choose or enter answers before continuing.".into(),
            danger_level: DangerLevel::Read,
            requires_approval: true,
            parameters: json!({"type":"object", "required":["questions"], "properties":{
                "questions":{"type":"array","items":{"type":"object","required":["id","question"],"properties":{
                    "id":{"type":"string"}, "question":{"type":"string"}, "detail":{"type":"string"},
                    "multiSelect":{"type":"boolean"},
                    "options":{"type":"array","items":{"type":"object","required":["label"],"properties":{"label":{"type":"string"}}}}
                }}}
            }}),
        },
        ToolDefinition {
            name: "plan.review".into(),
            description:
                "Ask the user to review a plan. The reply does not grant tool permissions.".into(),
            danger_level: DangerLevel::Read,
            requires_approval: true,
            parameters: json!({"type":"object","required":["title","plan"],"properties":{
                "title":{"type":"string"}, "plan":{"type":"string"}
            }}),
        },
    ]
}

pub(crate) fn prompt(name: &str, args: &Value) -> Result<Value> {
    if name == "plan.review" {
        let title = field(args, "title", 240)?;
        let plan = field(args, "plan", 16_000)?;
        return Ok(json!({"questions":[{
            "id":"review", "question":title, "detail":plan,
            "options":[{"label":"Approve"},{"label":"Request changes"}]
        }]}));
    }
    let questions = args["questions"]
        .as_array()
        .filter(|items| (1..=8).contains(&items.len()))
        .ok_or_else(|| {
            Error::InvalidRequest("questions must contain between 1 and 8 entries".into())
        })?;
    let mut ids = HashSet::new();
    let mut result = Vec::new();
    for question in questions {
        let id = field(question, "id", 64)?;
        if !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            || matches!(id, "__proto__" | "prototype" | "constructor")
            || !ids.insert(id)
        {
            return Err(Error::InvalidRequest(
                "invalid or duplicate question ID".into(),
            ));
        }
        let title = field(question, "question", 600)?;
        let detail = question["detail"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(2_000)
            .collect::<String>();
        let mut labels = HashSet::new();
        let mut options = Vec::new();
        for option in question["options"]
            .as_array()
            .into_iter()
            .flatten()
            .take(12)
        {
            let label = field(option, "label", 200)?;
            if labels.insert(label) {
                options.push(json!({"label":label}));
            }
        }
        result.push(json!({"id":id,"question":title,"detail":detail,
            "options":options,"multiSelect":question["multiSelect"] == true}));
    }
    Ok(json!({"questions":result}))
}

pub(crate) fn validate_answer(prompt: &Value, answer: Value) -> Result<Value> {
    let questions = prompt["questions"].as_array().ok_or_else(invalid_answer)?;
    let answers = answer["answers"]
        .as_array()
        .filter(|answers| answers.len() == questions.len())
        .ok_or_else(invalid_answer)?;
    let mut clean = Vec::new();
    for question in questions {
        let id = &question["id"];
        let mut matching = answers.iter().filter(|entry| &entry["id"] == id);
        let entry = matching.next().ok_or_else(invalid_answer)?;
        if matching.next().is_some() {
            return Err(invalid_answer());
        }
        let selected = entry["selected"].as_array().ok_or_else(invalid_answer)?;
        let custom = entry["custom"].as_str().unwrap_or_default().trim();
        if (selected.is_empty() && custom.is_empty())
            || custom.chars().count() > 2_000
            || (question["multiSelect"] != true && selected.len() > 1)
        {
            return Err(invalid_answer());
        }
        let options = question["options"].as_array().ok_or_else(invalid_answer)?;
        let mut unique = HashSet::new();
        if selected.iter().any(|label| {
            !unique.insert(label.as_str())
                || !options.iter().any(|option| option["label"] == *label)
        }) {
            return Err(invalid_answer());
        }
        clean.push(json!({"id":id,"selected":selected,"custom":custom}));
    }
    Ok(json!({"answers":clean}))
}

fn field<'a>(value: &'a Value, field: &str, limit: usize) -> Result<&'a str> {
    value[field]
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty() && text.chars().count() <= limit)
        .ok_or_else(|| Error::InvalidRequest(format!("missing or oversized {field}")))
}

fn invalid_answer() -> Error {
    Error::InvalidRequest("Provide a valid answer to every question.".into())
}
