use serde_json::{json, Value};
use zf_core::{
    validate_assistant_name, AssistantProfile, AssistantRename, DangerLevel, Error, Result,
    ToolDefinition,
};
use zf_storage::Storage;

pub(crate) const EDIT_TOOL: &str = "agent.name.ed";

pub fn assistant_profile_rpc(storage: &Storage, method: &str, params: Value) -> Result<Value> {
    let read_name = || match params.get("name") {
        Some(Value::Null) => Ok(None),
        Some(Value::String(name)) => Ok(Some(name.as_str())),
        _ => Err(Error::InvalidRequest("invalidAssistantName".into())),
    };
    let profile = match method {
        "assistant.profile" => storage.assistant_profile()?,
        "assistant.onboard" => storage.finish_assistant_onboarding(read_name()?)?,
        "assistant.onboard.dismiss" => storage.dismiss_assistant_onboarding()?,
        "assistant.name.set" => storage.set_assistant_name(read_name()?, None)?,
        _ => return Err(Error::MethodNotFound(method.into())),
    };
    Ok(serde_json::to_value(profile)?)
}

pub(crate) struct RenameGrant {
    name: String,
    revision: i64,
}

impl RenameGrant {
    pub(crate) fn from_input(
        input: &str,
        mode: AssistantRename,
        profile: &AssistantProfile,
    ) -> Option<Self> {
        let input = input.trim();
        let requested = match mode {
            AssistantRename::Setup if profile.pending => input,
            AssistantRename::Setup => return None,
            AssistantRename::Request => explicit_name(input)?,
        };
        Some(Self {
            name: validate_assistant_name(requested).ok()?.to_owned(),
            revision: profile.revision,
        })
    }

    pub(crate) fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: EDIT_TOOL.into(),
            description: "Set your display name to the exact name the user authorized in this turn. Call before confirming the change.".into(),
            danger_level: DangerLevel::Write,
            requires_approval: true,
            parameters: json!({"type":"object","additionalProperties":false,"required":["name"],"properties":{
                "name":{"type":"string","enum":[self.name]}
            }}),
        }
    }

    pub(crate) fn execute(&self, storage: &Storage, args: &Value) -> Result<(Value, bool)> {
        if !args.as_object().is_some_and(|fields| fields.len() == 1)
            || args["name"].as_str() != Some(self.name.as_str())
        {
            return Err(denied());
        }
        let profile = storage.set_assistant_name(Some(&self.name), Some(self.revision))?;
        Ok((json!({"success":true,"name":profile.name}), true))
    }
}

pub(crate) fn denied() -> Error {
    Error::PolicyDenied("assistantRenameNotAuthorized".into())
}

fn explicit_name(input: &str) -> Option<&str> {
    const PREFIXES: &[&str] = &[
        "/rename ",
        "请把你的名字改成",
        "请把你的名字改为",
        "把你的名字改成",
        "把你的名字改为",
        "你的名字改成",
        "给你改名为",
        "给你起名叫",
        "以后就叫你",
        "以后叫你",
        "Change your name to ",
        "change your name to ",
        "Call yourself ",
        "call yourself ",
    ];
    let name = PREFIXES
        .iter()
        .find_map(|prefix| input.strip_prefix(prefix))?;
    let name = name.trim().trim_end_matches(['。', '！']).trim();
    for (start, end) in [('「', '」'), ('“', '”'), ('"', '"')] {
        if let Some(content) = name
            .strip_prefix(start)
            .and_then(|value| value.strip_suffix(end))
        {
            return Some(content);
        }
    }
    Some(name)
}
