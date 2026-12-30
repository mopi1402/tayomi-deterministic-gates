// One gates file as it is written: its entries, and the settings of the check that the local file may give instead.
use super::values::{REPORT_CHARS_SHAPE, report_chars, whole};
use crate::js::Res;
use serde_json::{Map, Value};

// The time the gates of a check have, all together: they start at once, so each one stops at the latest when it ends.
const DEFAULT_MAX_TIMEOUT_SECONDS: f64 = 45.0;
// The times a turn sends the agent back: enough for a fix that breaks another gate, never a loop.
const DEFAULT_MAX_SEND_BACKS: f64 = 5.0;
// The characters of reports a send-back holds, all gates together: what one gate may send alone.
const DEFAULT_MAX_TOTAL_REPORT_CHARS: f64 = 4000.0;

const FILE_FIELDS: [&str; 7] =
    ["gates", "maxTimeoutSeconds", "showAllPasses", "maxSendBacks", "maxReportChars", "maxTotalReportChars", "prompts"];

pub(super) type Entry = Map<String, Value>;

#[derive(Default)]
pub(super) struct GatesFile {
    pub(super) entries: Vec<Entry>,
    max_timeout_seconds: Option<Value>,
    show_all_passes: Option<Value>,
    max_send_backs: Option<Value>,
    max_report_chars: Option<Value>,
    max_total_report_chars: Option<Value>,
    pub(super) prompts: Option<Value>,
}

pub(super) fn file_of(text: Option<&str>, file: &str) -> Res<GatesFile> {
    let Some(text) = text else { return Ok(GatesFile::default()) };
    let parsed: Value = serde_json::from_str(text).map_err(|error| format!("{file} is not valid JSON: {error}."))?;
    let shape = || {
        format!(
            "{file} holds \"gates\", a list of gates, \"maxTimeoutSeconds\", the most seconds a gate may take, \
             \"showAllPasses\", to name every green gate, \"maxSendBacks\", the most times a turn sends the agent back, \
             \"maxReportChars\", the most characters of a report the agent is sent, \"maxTotalReportChars\", the most of \
             all its reports together, and \"prompts\", what the agent is told."
        )
    };
    let Some(record) = parsed.as_object() else { return Err(shape()) };
    if record.keys().any(|key| !FILE_FIELDS.contains(&key.as_str())) {
        return Err(shape());
    }
    let gates = match record.get("gates") {
        None => Vec::new(),
        Some(Value::Array(gates)) => gates.clone(),
        Some(_) => return Err(shape()),
    };
    let mut entries = Vec::new();
    for entry in gates {
        match entry {
            Value::Object(entry) if entry.get("name").is_some_and(Value::is_string) => entries.push(entry),
            _ => return Err(format!("{file}: every gate has a name.")),
        }
    }
    let field = |name: &str| record.get(name).cloned();
    Ok(GatesFile {
        entries,
        max_timeout_seconds: field("maxTimeoutSeconds"),
        show_all_passes: field("showAllPasses"),
        max_send_backs: field("maxSendBacks"),
        max_report_chars: field("maxReportChars"),
        max_total_report_chars: field("maxTotalReportChars"),
        prompts: field("prompts"),
    })
}

// The local file's own value wins, as for the fields of a gate: a value that is absent or null gives way.
fn own<'a>(local: &'a Option<Value>, shared: &'a Option<Value>) -> Option<&'a Value> {
    match local {
        Some(value) if !value.is_null() => Some(value),
        _ => shared.as_ref(),
    }
}

fn set(value: Option<&Value>) -> Option<&Value> {
    value.filter(|value| !value.is_null())
}

pub(super) fn max_total_report_chars_of(shared: &GatesFile, local: &GatesFile) -> Res<f64> {
    match set(own(&local.max_total_report_chars, &shared.max_total_report_chars)) {
        None => Ok(DEFAULT_MAX_TOTAL_REPORT_CHARS),
        Some(max) => report_chars(max).ok_or_else(|| "maxTotalReportChars is a whole number, 1 or more.".to_string()),
    }
}

// Nothing unless a file says: the report then keeps the characters the engine gives every gate.
pub(super) fn max_report_chars_of(shared: &GatesFile, local: &GatesFile) -> Res<Option<f64>> {
    match own(&local.max_report_chars, &shared.max_report_chars) {
        None => Ok(None),
        Some(max) => report_chars(max).map(Some).ok_or_else(|| format!("{REPORT_CHARS_SHAPE}.")),
    }
}

pub(super) fn max_timeout_of(shared: &GatesFile, local: &GatesFile) -> Res<f64> {
    match set(own(&local.max_timeout_seconds, &shared.max_timeout_seconds)) {
        None => Ok(DEFAULT_MAX_TIMEOUT_SECONDS),
        Some(max) => {
            max.as_f64().filter(|max| *max > 0.0).ok_or_else(|| "maxTimeoutSeconds is a positive number.".to_string())
        }
    }
}

// Off by default: the summary names the slowest passes and counts the rest.
pub(super) fn show_all_passes_of(shared: &GatesFile, local: &GatesFile) -> Res<bool> {
    match set(own(&local.show_all_passes, &shared.show_all_passes)) {
        None => Ok(false),
        Some(show) => show.as_bool().ok_or_else(|| "showAllPasses is true or false.".to_string()),
    }
}

// 0 never sends the agent back: the owner only sees the summary.
pub(super) fn max_send_backs_of(shared: &GatesFile, local: &GatesFile) -> Res<f64> {
    match set(own(&local.max_send_backs, &shared.max_send_backs)) {
        None => Ok(DEFAULT_MAX_SEND_BACKS),
        Some(max) => {
            whole(max).filter(|max| *max >= 0.0).ok_or_else(|| "maxSendBacks is a whole number, 0 or more.".to_string())
        }
    }
}
