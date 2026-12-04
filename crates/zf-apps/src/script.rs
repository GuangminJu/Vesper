use serde::{Deserialize, Serialize};
use serde_json::Value;
use zf_core::{Error, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptStep {
    pub id: String,
    pub action: String,
    pub arguments: Value,
    pub condition: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptBook {
    pub id: String,
    pub name: String,
    pub steps: Vec<ScriptStep>,
}

#[derive(Debug, Clone, Default)]
pub struct ScriptContext {
    pub variables: std::collections::HashMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepResult {
    pub step_id: String,
    pub skipped: bool,
    pub output: Value,
}

impl ScriptBook {
    pub fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty() || self.steps.is_empty() {
            return Err(Error::InvalidRequest(
                "script id and steps are required".into(),
            ));
        }
        let mut ids = std::collections::HashSet::new();
        for step in &self.steps {
            if !ids.insert(&step.id) || step.action.trim().is_empty() {
                return Err(Error::InvalidRequest(
                    "script step ids must be unique and actions non-empty".into(),
                ));
            }
        }
        Ok(())
    }

    pub fn run<F>(&self, context: &mut ScriptContext, mut executor: F) -> Result<Vec<StepResult>>
    where
        F: FnMut(&ScriptStep, &mut ScriptContext) -> Result<Value>,
    {
        self.validate()?;
        let mut results = Vec::new();
        for step in &self.steps {
            let skipped = match &step.condition {
                Some(condition) => !context
                    .variables
                    .get(condition)
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                None => false,
            };
            let output = if skipped {
                Value::Null
            } else {
                executor(step, context)?
            };
            results.push(StepResult {
                step_id: step.id.clone(),
                skipped,
                output,
            });
        }
        Ok(results)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions_skip_steps() {
        let book = ScriptBook {
            id: "demo".into(),
            name: "demo".into(),
            steps: vec![ScriptStep {
                id: "one".into(),
                action: "noop".into(),
                arguments: serde_json::json!({}),
                condition: Some("enabled".into()),
            }],
        };
        let mut context = ScriptContext::default();
        let results = book
            .run(&mut context, |_, _| Ok(serde_json::json!({})))
            .unwrap();
        assert!(results[0].skipped);
    }
}
