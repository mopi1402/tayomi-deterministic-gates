// The texts of the repo for the agent, where the engine has one of its own.
use crate::js::Res;
use serde_json::{Map, Value};

/** A text of the repo for the agent, where the engine has one of its own: added after it, or in its place. */
#[derive(Clone, Debug)]
pub struct Prompt {
    pub text: String,
    pub replace: bool,
}

const PROMPTS: [&str; 3] = ["sendBack", "missingTools", "brokenGate"];

#[derive(Clone, Debug, Default)]
pub struct Prompts {
    pub send_back: Option<Prompt>,
    pub missing_tools: Option<Prompt>,
    pub broken_gate: Option<Prompt>,
}

pub(super) fn to_prompt(value: &Value) -> Option<Prompt> {
    if let Value::String(text) = value
        && !text.is_empty()
    {
        return Some(Prompt { text: text.clone(), replace: false });
    }
    let record = value.as_object()?;
    if record.len() != 1 {
        return None;
    }
    match record.get("replace") {
        Some(Value::String(text)) if !text.is_empty() => Some(Prompt { text: text.clone(), replace: true }),
        _ => None,
    }
}

pub(super) const PROMPT_SHAPE: &str =
    "a text to add to what the agent is told, or {\"replace\": \"a text\"} to say it instead";

pub(super) fn prompts_of(prompts: Option<&Value>) -> Res<Prompts> {
    let known = PROMPTS.map(|key| format!("\"{key}\"")).join(", ");
    let empty = Value::Object(Map::new());
    let record = prompts.unwrap_or(&empty).as_object();
    let Some(record) = record.filter(|record| record.keys().all(|key| PROMPTS.contains(&key.as_str()))) else {
        return Err(format!("prompts holds {known}."));
    };
    let mut prompts = Prompts::default();
    for (key, value) in record {
        let prompt = to_prompt(value).ok_or_else(|| format!("prompts.{key} is {PROMPT_SHAPE}."))?;
        match key.as_str() {
            "sendBack" => prompts.send_back = Some(prompt),
            "missingTools" => prompts.missing_tools = Some(prompt),
            _ => prompts.broken_gate = Some(prompt),
        }
    }
    Ok(prompts)
}
