// One gate, as its entry of the gates file gives it, or why that entry is refused.
use super::file::Entry;
use super::prompt::{PROMPT_SHAPE, Prompt, to_prompt};
use super::values::{REPORT_CHARS_SHAPE, is_pattern, report_chars, whole};
use super::watch::{Watch, to_watch};
use crate::js::{Res, string_array};
use serde_json::Value;

/** In the arguments of a gate: the changed files it looks at, and the commit of the turn start. */
pub const FILES: &str = "{files}";
pub const DIRS: &str = "{dirs}";
pub const TURN: &str = "{turn}";
/** Before the first word of a command: a script of this engine, where another word names one of the repo. */
pub const ENGINE_PREFIX: &str = "{engine}/";

#[derive(Clone, Debug)]
pub struct Gate {
    pub name: String,
    pub files: String,
    pub run: Vec<String>,
    /** Fails on the lines of output the turn added, with the report of the turn start to compare with. */
    pub compared: bool,
    pub ignore_lines: Option<String>,
    pub line_key: Option<String>,
    pub timeout_seconds: f64,
    pub watch: Option<Watch>,
    pub max_report_chars: Option<f64>,
    pub omit_lines: Option<String>,
    pub prompt: Option<Prompt>,
    pub broken_exit_codes: Option<Vec<i64>>,
    pub each: Option<String>,
}

const FIELDS: [&str; 14] = [
    "name",
    "severity",
    "files",
    "run",
    "compare",
    "ignoreLines",
    "lineKey",
    "timeoutSeconds",
    "watch",
    "prompt",
    "maxReportChars",
    "omitLines",
    "brokenExitCodes",
    "each",
];

fn is_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn exit_codes(value: &Value) -> Option<Vec<i64>> {
    value
        .as_array()?
        .iter()
        .map(|code| whole(code).filter(|code| (1.0..=255.0).contains(code)).map(|code| code as i64))
        .collect()
}

fn refuse<Read>(problem: &str) -> Res<Read> {
    Err(problem.to_string())
}

fn text(entry: &Entry, field: &str) -> Option<String> {
    entry.get(field).and_then(Value::as_str).map(str::to_string)
}

/** The name of a gate, once its entry holds only fields a gate has and says whether it runs. */
fn name_of(entry: &Entry) -> Res<String> {
    let name = text(entry, "name").unwrap_or_default();
    if let Some(unknown) = entry.keys().find(|key| !FIELDS.contains(&key.as_str())) {
        return Err(format!("unknown field {unknown}"));
    }
    if !is_name(&name) {
        return refuse("a name is lowercase words joined by hyphens");
    }
    let severity = entry.get("severity").and_then(Value::as_str);
    if severity != Some("error") && severity != Some("off") {
        return refuse("severity is \"error\" or \"off\": a warning sends nobody back to fix it");
    }
    Ok(name)
}

/** A field that holds a regular expression when the entry gives it. */
fn pattern_of(entry: &Entry, field: &str) -> Res<Option<String>> {
    let value = entry.get(field);
    if value.is_some() && !is_pattern(value) {
        return Err(format!("{field} is a regular expression"));
    }
    Ok(text(entry, field))
}

/** Whether the gate fails on the lines the turn added, which only a gate that reads the whole project can. */
fn compared_of(entry: &Entry, run: &[String]) -> Res<bool> {
    let compare = entry.get("compare");
    if compare.is_some_and(|compare| compare.as_str() != Some("turn-start")) {
        return refuse("compare is \"turn-start\"");
    }
    match [FILES, DIRS].iter().find(|token| run.iter().any(|word| word == *token)) {
        Some(narrowed) if compare.is_some() => {
            Err(format!("a compared gate reads the whole project: it takes no {narrowed}"))
        }
        _ => Ok(compare.is_some()),
    }
}

/** The key that tells apart the lines of a compared gate. */
fn line_key_of(entry: &Entry, compared: bool) -> Res<Option<String>> {
    let line_key = pattern_of(entry, "lineKey")?;
    if line_key.is_some() && !compared {
        return refuse("lineKey tells apart the lines of a compared gate: it takes compare");
    }
    Ok(line_key)
}

/** The time the gate has: its own, or the one of the check, and never more than that one. */
fn timeout_of(entry: &Entry, max_timeout_seconds: f64) -> Res<f64> {
    let Some(seconds) = entry.get("timeoutSeconds") else { return Ok(max_timeout_seconds) };
    match seconds.as_f64().filter(|seconds| *seconds > 0.0) {
        // A gate may stop sooner than the others, never later.
        Some(seconds) => Ok(seconds.min(max_timeout_seconds)),
        None => refuse("timeoutSeconds is a positive number"),
    }
}

fn max_report_chars_of(entry: &Entry, shared: Option<f64>) -> Res<Option<f64>> {
    let Some(max) = entry.get("maxReportChars") else { return Ok(shared) };
    report_chars(max).map(Some).ok_or_else(|| REPORT_CHARS_SHAPE.to_string())
}

fn broken_exit_codes_of(entry: &Entry) -> Res<Option<Vec<i64>>> {
    let Some(codes) = entry.get("brokenExitCodes") else { return Ok(None) };
    match exit_codes(codes) {
        Some(codes) => Ok(Some(codes)),
        None => refuse("brokenExitCodes is a list of exit codes, each a whole number from 1 to 255"),
    }
}

/** The file that marks a project the gate runs in, which a gate that reads the whole repo cannot take. */
fn each_of(entry: &Entry, compared: bool, run: &[String]) -> Res<Option<String>> {
    let Some(each) = entry.get("each") else { return Ok(None) };
    let marker = each.as_str().unwrap_or_default();
    if marker.is_empty() || marker == "." || marker == ".." || marker.contains(['\\', '/']) {
        return refuse("each is the name of the file that marks a project, such as go.mod: a name, not a path");
    }
    if compared {
        return refuse(
            "a compared gate reports on the whole repo as the turn starts, before its projects are known: it takes no each",
        );
    }
    if entry.contains_key("watch") {
        return refuse("a watch is kept for the whole repo, not for each project: it takes no each");
    }
    // Such a script takes the folder it runs in for the root of the repo: in a project, it would read nothing.
    if run[0].starts_with(ENGINE_PREFIX) {
        return refuse("a script of the engine reads the repo from its root: it takes no each");
    }
    Ok(Some(marker.to_string()))
}

fn prompt_of(entry: &Entry) -> Res<Option<Prompt>> {
    let Some(prompt) = entry.get("prompt") else { return Ok(None) };
    to_prompt(prompt).map(Some).ok_or_else(|| format!("prompt is {PROMPT_SHAPE}"))
}

pub(super) fn to_gate(entry: &Entry, max_timeout_seconds: f64, shared_report_chars: Option<f64>) -> Res<Gate> {
    let name = name_of(entry)?;
    if !is_pattern(entry.get("files")) {
        return refuse("files is a regular expression on the repo-relative paths");
    }
    let Some(run) = entry.get("run").and_then(string_array).filter(|run| !run.is_empty()) else {
        return refuse("run is a non-empty list of strings");
    };
    let compared = compared_of(entry, &run)?;
    let ignore_lines = pattern_of(entry, "ignoreLines")?;
    let line_key = line_key_of(entry, compared)?;
    let timeout_seconds = timeout_of(entry, max_timeout_seconds)?;
    let max_report_chars = max_report_chars_of(entry, shared_report_chars)?;
    let omit_lines = pattern_of(entry, "omitLines")?;
    let broken_exit_codes = broken_exit_codes_of(entry)?;
    let each = each_of(entry, compared, &run)?;
    let prompt = prompt_of(entry)?;
    let watch = entry.get("watch").map(|watch| to_watch(watch, compared)).transpose()?;
    Ok(Gate {
        name,
        files: text(entry, "files").unwrap_or_default(),
        run,
        timeout_seconds,
        compared,
        ignore_lines,
        line_key,
        watch,
        prompt,
        max_report_chars,
        omit_lines,
        broken_exit_codes,
        each,
    })
}
