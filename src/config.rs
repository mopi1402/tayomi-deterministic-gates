use crate::js::{Res, exists, join, regex, string_array};
use crate::snapshot::repo_root;
use serde_json::{Map, Value};

const GATES_FILE: &str = ".gates.json";
const LOCAL_GATES_FILE: &str = ".gates.local.json";

// The time the gates of a check have, all together: they start at once, so each one stops at the latest when it ends.
const DEFAULT_MAX_TIMEOUT_SECONDS: f64 = 45.0;
// The times a turn sends the agent back: enough for a fix that breaks another gate, never a loop.
const DEFAULT_MAX_SEND_BACKS: f64 = 5.0;
// The characters of reports a send-back holds, all gates together: what one gate may send alone.
const DEFAULT_MAX_TOTAL_REPORT_CHARS: f64 = 4000.0;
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
const WATCH_FIELDS: [&str; 6] = ["run", "cycleStart", "cycleEnd", "failed", "sync", "frozen"];
const FILE_FIELDS: [&str; 7] = [
    "gates",
    "maxTimeoutSeconds",
    "showAllPasses",
    "maxSendBacks",
    "maxReportChars",
    "maxTotalReportChars",
    "prompts",
];

/** In the arguments of a gate: the changed files it looks at, and the commit of the turn start. */
pub const FILES: &str = "{files}";
pub const DIRS: &str = "{dirs}";
pub const TURN: &str = "{turn}";
/** Before the first word of a command: a script of this engine, where another word names one of the repo. */
pub const ENGINE_PREFIX: &str = "{engine}/";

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

fn to_prompt(value: &Value) -> Option<Prompt> {
    if let Value::String(text) = value {
        if !text.is_empty() {
            return Some(Prompt { text: text.clone(), replace: false });
        }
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

const PROMPT_SHAPE: &str = "a text to add to what the agent is told, or {\"replace\": \"a text\"} to say it instead";

/**
 * A long-running command a gate keeps between turns, such as a test watch, with the patterns of its output that open
 * a cycle, close one, and mark a failure.
 */
#[derive(Clone, Debug)]
pub struct Watch {
    pub run: Vec<String>,
    pub cycle_start: String,
    pub cycle_end: String,
    /** Absent on a compared gate, which fails on the lines the last cycle added to the one the turn started on. */
    pub failed: Option<String>,
    /** A file of the repo the watch opens a cycle for each time its date changes, such as the tsconfig it reads. */
    pub sync: String,
    /** The files the watch lists once as it starts, and never again, such as the specs of ng test. */
    pub frozen: Option<String>,
}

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

type Entry = Map<String, Value>;

#[derive(Default)]
struct GatesFile {
    entries: Vec<Entry>,
    max_timeout_seconds: Option<Value>,
    show_all_passes: Option<Value>,
    max_send_backs: Option<Value>,
    max_report_chars: Option<Value>,
    max_total_report_chars: Option<Value>,
    prompts: Option<Value>,
}

fn file_of(text: Option<&str>, file: &str) -> Res<GatesFile> {
    let Some(text) = text else { return Ok(GatesFile::default()) };
    let parsed: Value =
        serde_json::from_str(text).map_err(|error| format!("{file} is not valid JSON: {error}."))?;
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

fn whole(value: &Value) -> Option<f64> {
    value.as_f64().filter(|number| number.is_finite() && number.fract() == 0.0)
}

fn report_chars(value: &Value) -> Option<f64> {
    whole(value).filter(|number| *number > 0.0)
}

const REPORT_CHARS_SHAPE: &str = "maxReportChars is a whole number, 1 or more";

fn max_total_report_chars_of(shared: &GatesFile, local: &GatesFile) -> Res<f64> {
    match set(own(&local.max_total_report_chars, &shared.max_total_report_chars)) {
        None => Ok(DEFAULT_MAX_TOTAL_REPORT_CHARS),
        Some(max) => report_chars(max).ok_or_else(|| "maxTotalReportChars is a whole number, 1 or more.".to_string()),
    }
}

// Nothing unless a file says: the report then keeps the characters the engine gives every gate.
fn max_report_chars_of(shared: &GatesFile, local: &GatesFile) -> Res<Option<f64>> {
    match own(&local.max_report_chars, &shared.max_report_chars) {
        None => Ok(None),
        Some(max) => report_chars(max).map(Some).ok_or_else(|| format!("{REPORT_CHARS_SHAPE}.")),
    }
}

fn prompts_of(file: &GatesFile) -> Res<Prompts> {
    let known = PROMPTS.map(|key| format!("\"{key}\"")).join(", ");
    let empty = Value::Object(Map::new());
    let record = file.prompts.as_ref().unwrap_or(&empty).as_object();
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

fn max_timeout_of(shared: &GatesFile, local: &GatesFile) -> Res<f64> {
    match set(own(&local.max_timeout_seconds, &shared.max_timeout_seconds)) {
        None => Ok(DEFAULT_MAX_TIMEOUT_SECONDS),
        Some(max) => {
            max.as_f64().filter(|max| *max > 0.0).ok_or_else(|| "maxTimeoutSeconds is a positive number.".to_string())
        }
    }
}

// Off by default: the summary names the slowest passes and counts the rest.
fn show_all_passes_of(shared: &GatesFile, local: &GatesFile) -> Res<bool> {
    match set(own(&local.show_all_passes, &shared.show_all_passes)) {
        None => Ok(false),
        Some(show) => show.as_bool().ok_or_else(|| "showAllPasses is true or false.".to_string()),
    }
}

// 0 never sends the agent back: the owner only sees the summary.
fn max_send_backs_of(shared: &GatesFile, local: &GatesFile) -> Res<f64> {
    match set(own(&local.max_send_backs, &shared.max_send_backs)) {
        None => Ok(DEFAULT_MAX_SEND_BACKS),
        Some(max) => {
            whole(max).filter(|max| *max >= 0.0).ok_or_else(|| "maxSendBacks is a whole number, 0 or more.".to_string())
        }
    }
}

fn is_pattern(value: Option<&Value>) -> bool {
    value.and_then(Value::as_str).is_some_and(|pattern| regex(pattern).is_ok())
}

fn is_absolute(path: &str) -> bool {
    path.starts_with('/')
}

fn to_watch(watch: &Value, compared: bool) -> Res<Watch> {
    let Some(watch) = watch.as_object() else {
        return Err("watch holds run, cycleStart, cycleEnd, failed and sync".into());
    };
    if let Some(unknown) = watch.keys().find(|key| !WATCH_FIELDS.contains(&key.as_str())) {
        return Err(format!("unknown field watch.{unknown}"));
    }
    let run = watch.get("run").and_then(string_array).filter(|run| !run.is_empty());
    let Some(run) = run else { return Err("watch.run is a non-empty list of strings".into()) };
    if run.iter().any(|argument| [FILES, DIRS, TURN].iter().any(|token| argument.contains(token))) {
        return Err(format!("a watch outlives the turn: its run takes none of {FILES}, {DIRS} and {TURN}"));
    }
    let pattern = |field: &str| -> Res<String> {
        let value = watch.get(field);
        if is_pattern(value) {
            Ok(value.and_then(Value::as_str).unwrap_or_default().to_string())
        } else {
            Err(format!("watch.{field} is a regular expression on a line of its output"))
        }
    };
    let failed = watch.get("failed");
    if compared && failed.is_some() {
        return Err("a compared watch fails on the lines its cycle added: no watch.failed".into());
    }
    let sync = watch.get("sync").and_then(Value::as_str).unwrap_or_default();
    if sync.is_empty() || is_absolute(sync) || sync.split(['\\', '/']).any(|part| part == "..") {
        return Err(
            "watch.sync is a file of the repo the watch opens a cycle for when its date changes, such as its tsconfig"
                .into(),
        );
    }
    let frozen = watch.get("frozen");
    if frozen.is_some() && !is_pattern(frozen) {
        return Err("watch.frozen is a regular expression on the files the watch lists only as it starts".into());
    }
    let cycle_start = pattern("cycleStart")?;
    let cycle_end = pattern("cycleEnd")?;
    Ok(Watch {
        run,
        sync: sync.to_string(),
        frozen: frozen.and_then(Value::as_str).map(str::to_string),
        cycle_start,
        cycle_end,
        failed: if compared { None } else { Some(pattern("failed")?) },
    })
}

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

fn to_gate(entry: &Entry, max_timeout_seconds: f64, shared_report_chars: Option<f64>) -> Res<Gate> {
    let refuse = |problem: &str| -> Res<Gate> { Err(problem.to_string()) };
    let text = |field: &str| entry.get(field).and_then(Value::as_str).map(str::to_string);
    let name = text("name").unwrap_or_default();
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
    if !is_pattern(entry.get("files")) {
        return refuse("files is a regular expression on the repo-relative paths");
    }
    let Some(run) = entry.get("run").and_then(string_array).filter(|run| !run.is_empty()) else {
        return refuse("run is a non-empty list of strings");
    };
    let compare = entry.get("compare");
    if compare.is_some_and(|compare| compare.as_str() != Some("turn-start")) {
        return refuse("compare is \"turn-start\"");
    }
    let compared = compare.is_some();
    if let Some(narrowed) = [FILES, DIRS].iter().find(|token| run.iter().any(|word| word == *token)) {
        if compared {
            return Err(format!("a compared gate reads the whole project: it takes no {narrowed}"));
        }
    }
    let ignore_lines = entry.get("ignoreLines");
    if ignore_lines.is_some() && !is_pattern(ignore_lines) {
        return refuse("ignoreLines is a regular expression");
    }
    let line_key = entry.get("lineKey");
    if line_key.is_some() && !is_pattern(line_key) {
        return refuse("lineKey is a regular expression");
    }
    if line_key.is_some() && !compared {
        return refuse("lineKey tells apart the lines of a compared gate: it takes compare");
    }
    let timeout_seconds = match entry.get("timeoutSeconds") {
        None => max_timeout_seconds,
        Some(seconds) => match seconds.as_f64().filter(|seconds| *seconds > 0.0) {
            Some(seconds) => seconds,
            None => return refuse("timeoutSeconds is a positive number"),
        },
    };
    let max_report_chars = match entry.get("maxReportChars") {
        None => shared_report_chars,
        Some(max) => match report_chars(max) {
            Some(max) => Some(max),
            None => return refuse(REPORT_CHARS_SHAPE),
        },
    };
    let omit_lines = entry.get("omitLines");
    if omit_lines.is_some() && !is_pattern(omit_lines) {
        return refuse("omitLines is a regular expression");
    }
    let broken_exit_codes = match entry.get("brokenExitCodes") {
        None => None,
        Some(codes) => match exit_codes(codes) {
            Some(codes) => Some(codes),
            None => return refuse("brokenExitCodes is a list of exit codes, each a whole number from 1 to 255"),
        },
    };
    let watch = entry.get("watch");
    let each = entry.get("each");
    if let Some(each) = each {
        let marker = each.as_str().unwrap_or_default();
        if marker.is_empty() || marker == "." || marker == ".." || marker.contains(['\\', '/']) {
            return refuse("each is the name of the file that marks a project, such as go.mod: a name, not a path");
        }
        if compared {
            return refuse(
                "a compared gate reports on the whole repo as the turn starts, before its projects are known: it takes no each",
            );
        }
        if watch.is_some() {
            return refuse("a watch is kept for the whole repo, not for each project: it takes no each");
        }
        // Such a script takes the folder it runs in for the root of the repo: in a project, it would read nothing.
        if run[0].starts_with(ENGINE_PREFIX) {
            return refuse("a script of the engine reads the repo from its root: it takes no each");
        }
    }
    let prompt = match entry.get("prompt") {
        None => None,
        Some(prompt) => match to_prompt(prompt) {
            Some(prompt) => Some(prompt),
            None => return Err(format!("prompt is {PROMPT_SHAPE}")),
        },
    };
    Ok(Gate {
        name,
        files: text("files").unwrap_or_default(),
        run,
        // A gate may stop sooner than the others, never later.
        timeout_seconds: timeout_seconds.min(max_timeout_seconds),
        compared,
        ignore_lines: text("ignoreLines"),
        line_key: text("lineKey"),
        watch: match watch {
            None => None,
            Some(watch) => Some(to_watch(watch, compared)?),
        },
        prompt,
        max_report_chars,
        omit_lines: text("omitLines"),
        broken_exit_codes,
        each: text("each"),
    })
}

/**
 * The gates a check runs, the ones it leaves out for a problem of their own, with why, how passes show, and the most
 * times a turn sends the agent back.
 */
#[derive(Clone, Debug)]
pub struct Gates {
    pub gates: Vec<Gate>,
    pub refused: Vec<(String, String)>,
    pub show_all_passes: bool,
    pub max_send_backs: f64,
    pub max_total_report_chars: f64,
    pub prompts: Prompts,
}

/**
 * Reads the shared gates and the developer's own. A local entry named like a shared one changes only the fields it
 * gives. Any other local entry adds a gate. A gate with a problem of its own is left out, and the others still run:
 * only a file that cannot be read stops them all.
 */
pub fn read_gates(shared: Option<&str>, local: Option<&str>) -> Res<Gates> {
    let shared_file = file_of(shared, GATES_FILE)?;
    let local_file = file_of(local, LOCAL_GATES_FILE)?;
    let max = max_timeout_of(&shared_file, &local_file)?;
    let report_chars = max_report_chars_of(&shared_file, &local_file)?;
    let name_of = |entry: &Entry| entry.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
    let mut merged: Vec<(String, Entry)> = Vec::new();
    for entry in &shared_file.entries {
        let name = name_of(entry);
        match merged.iter_mut().find(|(known, _)| *known == name) {
            Some((_, kept)) => *kept = entry.clone(),
            None => merged.push((name, entry.clone())),
        }
    }
    for entry in &local_file.entries {
        let name = name_of(entry);
        match merged.iter_mut().find(|(known, _)| *known == name) {
            Some((_, kept)) => {
                for (key, value) in entry {
                    kept.insert(key.clone(), value.clone());
                }
            }
            None => merged.push((name, entry.clone())),
        }
    }
    let show_all_passes = show_all_passes_of(&shared_file, &local_file)?;
    let max_send_backs = max_send_backs_of(&shared_file, &local_file)?;
    let max_total_report_chars = max_total_report_chars_of(&shared_file, &local_file)?;
    // The local file's own prompt wins, key by key.
    let shared_prompts = prompts_of(&shared_file)?;
    let local_prompts = prompts_of(&local_file)?;
    let mut read = Gates {
        gates: Vec::new(),
        refused: Vec::new(),
        show_all_passes,
        max_send_backs,
        max_total_report_chars,
        prompts: Prompts {
            send_back: local_prompts.send_back.or(shared_prompts.send_back),
            missing_tools: local_prompts.missing_tools.or(shared_prompts.missing_tools),
            broken_gate: local_prompts.broken_gate.or(shared_prompts.broken_gate),
        },
    };
    for (name, entry) in &merged {
        if entry.get("severity").and_then(Value::as_str) == Some("off") {
            continue;
        }
        match to_gate(entry, max, report_chars) {
            Ok(gate) => read.gates.push(gate),
            Err(why) => read.refused.push((name.clone(), why)),
        }
    }
    Ok(read)
}

fn read_if_present(path: &str) -> Res<Option<String>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{error}, read {path}")),
    }
}

/** The text of the two gates files, each absent when the repo does not have it. */
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GatesFiles {
    pub shared: Option<String>,
    pub local: Option<String>,
}

pub fn read_gates_files(root: &str) -> Res<GatesFiles> {
    Ok(GatesFiles {
        shared: read_if_present(&join(&[root, GATES_FILE]))?,
        local: read_if_present(&join(&[root, LOCAL_GATES_FILE]))?,
    })
}

pub fn gates_of(files: &GatesFiles) -> Res<Gates> {
    read_gates(files.shared.as_deref(), files.local.as_deref())
}

/** The gates files a turn changed, by name: a turn is checked with the gates it started with, whatever it did to them. */
pub fn changed_gates_files(before: &GatesFiles, after: &GatesFiles) -> Vec<String> {
    let mut changed = Vec::new();
    if before.shared != after.shared {
        changed.push(GATES_FILE.to_string());
    }
    if before.local != after.local {
        changed.push(LOCAL_GATES_FILE.to_string());
    }
    changed
}

/** The repo to check from a working directory, or nothing outside git or in a repo with no gates file. */
pub fn configured_root(cwd: &str) -> Option<String> {
    let root = repo_root(cwd)?;
    [GATES_FILE, LOCAL_GATES_FILE].iter().any(|file| exists(&join(&[&root, file]))).then_some(root)
}
