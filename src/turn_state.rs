use crate::config::GatesFiles;
use crate::head::There;
use crate::js::{is_string_record, join, read_json_file, string_array, tmpdir, word_chars};
use serde_json::{Map, Value, json};

/** A red gate the agent chose to leave, with why, bound to the fingerprint of the report it saw. */
#[derive(Clone, Debug)]
pub struct Waiver {
    pub reason: String,
    pub report: String,
}

/**
 * What the stops of a turn have told the agent so far: how many times it was sent back, the gates it waived, and the
 * fingerprint of each red report of the last check, which a waiver read at the next stop is bound to.
 */
#[derive(Clone, Debug, Default)]
pub struct SendBacks {
    pub count: f64,
    pub waivers: Vec<(String, Waiver)>,
    pub reports: Vec<(String, String)>,
}

/**
 * What a turn started from: the commit, where HEAD was, the reports of its compared gates, and the gates files
 * themselves, since a turn is checked with the gates it started with. A turn the owner interrupts never reaches its
 * check: it stays unchecked until the next turn of its repo. Once checked, what its stops told the agent.
 */
#[derive(Clone, Debug, Default)]
pub struct TurnState {
    pub start: String,
    pub head: Option<String>,
    pub at: Option<i64>,
    pub baselines: Vec<(String, String)>,
    pub config: GatesFiles,
    pub checked: bool,
    pub send_backs: Option<SendBacks>,
}

type Record = Map<String, Value>;

fn absent_or(value: Option<&Value>, is: impl Fn(&Value) -> bool) -> bool {
    value.is_none_or(is)
}

fn is_gates_files(value: &Value) -> bool {
    value.as_object().is_some_and(|files| {
        absent_or(files.get("shared"), Value::is_string) && absent_or(files.get("local"), Value::is_string)
    })
}

fn is_waiver(value: &Value) -> bool {
    value.as_object().is_some_and(|waiver| {
        waiver.get("reason").is_some_and(Value::is_string) && waiver.get("report").is_some_and(Value::is_string)
    })
}

fn is_send_backs(value: &Value) -> bool {
    value.as_object().is_some_and(|sent| {
        sent.get("count").is_some_and(Value::is_number)
            && sent.get("waivers").and_then(Value::as_object).is_some_and(|waivers| waivers.values().all(is_waiver))
            && sent.get("reports").is_some_and(is_string_record)
    })
}

fn is_turn_state(value: &Value) -> bool {
    value.as_object().is_some_and(|turn| {
        turn.get("start").is_some_and(Value::is_string)
            && absent_or(turn.get("head"), Value::is_string)
            && absent_or(turn.get("at"), Value::is_number)
            && turn.get("baselines").is_some_and(is_string_record)
            && turn.get("config").is_some_and(is_gates_files)
            && turn.get("checked").is_some_and(Value::is_boolean)
            && absent_or(turn.get("sendBacks"), is_send_backs)
    })
}

fn is_there(value: &Value) -> bool {
    value.as_object().is_some_and(|there| {
        there.get("known").and_then(string_array).is_some() && there.get("made").and_then(string_array).is_some()
    })
}

fn all(value: &Value, is: impl Fn(&Value) -> bool) -> bool {
    value.as_object().is_some_and(|record| record.values().all(is))
}

fn is_session_state(value: &Value) -> bool {
    value.as_object().is_some_and(|state| {
        absent_or(state.get("current"), Value::is_string)
            && state.get("turns").is_some_and(|turns| all(turns, is_turn_state))
            && absent_or(state.get("told"), |told| all(told, |list| string_array(list).is_some()))
            && absent_or(state.get("conductTold"), |told| string_array(told).is_some())
            && absent_or(state.get("there"), |there| all(there, is_there))
    })
}

fn state_file(session: &str) -> String {
    join(&[&tmpdir(), &format!("gates-session-{}.json", word_chars(session))])
}

/**
 * The turns of a session, one per repo, and the repo of the turn in progress, with the tools each repo was missing
 * when the agent was last told, the repos a send-back told it how to act in, and what it knows of their commits.
 */
fn read_session(session: &str) -> Record {
    match read_json_file(&state_file(session)).filter(is_session_state) {
        Some(Value::Object(state)) => state,
        _ => json!({ "turns": {} }).as_object().cloned().unwrap_or_default(),
    }
}

fn write_session(session: &str, state: Record) -> Result<(), String> {
    let file = state_file(session);
    std::fs::write(&file, Value::Object(state).to_string()).map_err(|error| format!("{error}, write {file}"))
}

fn pairs(value: Option<&Value>) -> Vec<(String, String)> {
    let record = value.and_then(Value::as_object);
    record
        .map(|record| {
            record.iter().map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string())).collect()
        })
        .unwrap_or_default()
}

fn record_of(pairs: &[(String, String)]) -> Value {
    Value::Object(pairs.iter().map(|(key, value)| (key.clone(), Value::String(value.clone()))).collect())
}

fn text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_string)
}

fn turn_of(value: &Value) -> TurnState {
    let sent = value.get("sendBacks").map(|sent| SendBacks {
        count: sent.get("count").and_then(Value::as_f64).unwrap_or(0.0),
        waivers: sent
            .get("waivers")
            .and_then(Value::as_object)
            .map(|waivers| {
                waivers
                    .iter()
                    .map(|(gate, waiver)| {
                        let field = |name: &str| text(waiver.get(name)).unwrap_or_default();
                        (gate.clone(), Waiver { reason: field("reason"), report: field("report") })
                    })
                    .collect()
            })
            .unwrap_or_default(),
        reports: pairs(sent.get("reports")),
    });
    TurnState {
        start: text(value.get("start")).unwrap_or_default(),
        head: text(value.get("head")),
        at: value.get("at").and_then(Value::as_f64).map(|at| at as i64),
        baselines: pairs(value.get("baselines")),
        config: GatesFiles {
            shared: text(value.get("config").and_then(|config| config.get("shared"))),
            local: text(value.get("config").and_then(|config| config.get("local"))),
        },
        checked: value.get("checked").and_then(Value::as_bool).unwrap_or(false),
        send_backs: sent,
    }
}

fn whole(number: f64) -> Value {
    if number.fract() == 0.0 && number.abs() < 9e15 { json!(number as i64) } else { json!(number) }
}

fn turn_value(turn: &TurnState) -> Value {
    let mut value = Record::new();
    value.insert("start".into(), json!(turn.start));
    if let Some(head) = &turn.head {
        value.insert("head".into(), json!(head));
    }
    if let Some(at) = turn.at {
        value.insert("at".into(), json!(at));
    }
    value.insert("baselines".into(), record_of(&turn.baselines));
    let mut config = Record::new();
    if let Some(shared) = &turn.config.shared {
        config.insert("shared".into(), json!(shared));
    }
    if let Some(local) = &turn.config.local {
        config.insert("local".into(), json!(local));
    }
    value.insert("config".into(), Value::Object(config));
    value.insert("checked".into(), json!(turn.checked));
    if let Some(sent) = &turn.send_backs {
        let waivers: Record = sent
            .waivers
            .iter()
            .map(|(gate, waiver)| (gate.clone(), json!({ "reason": waiver.reason, "report": waiver.report })))
            .collect();
        let reports = record_of(&sent.reports);
        value.insert("sendBacks".into(), json!({ "count": whole(sent.count), "waivers": waivers, "reports": reports }));
    }
    Value::Object(value)
}

/** The turn of a repo: the one in progress, or one interrupted before it was checked. */
pub fn read_turn(session: &str, root: &str) -> Option<TurnState> {
    read_session(session).get("turns")?.get(root).map(turn_of)
}

/**
 * Records the turn of a repo, as the one in progress. The checked turns of the other repos go: only the one in
 * progress is read again, by its retry.
 */
pub fn write_turn(session: &str, root: &str, turn: &TurnState) -> Result<(), String> {
    let mut state = read_session(session);
    let turns = state.remove("turns").and_then(|turns| turns.as_object().cloned()).unwrap_or_default();
    let mut kept: Record = turns
        .into_iter()
        .filter(|(_, kept)| kept.get("checked").and_then(Value::as_bool) == Some(false))
        .collect();
    kept.insert(root.to_string(), turn_value(turn));
    state.insert("current".into(), json!(root));
    state.insert("turns".into(), Value::Object(kept));
    write_session(session, state)
}

/** What the session knows of the commits of a repo, or nothing before its first turn there. */
pub fn read_there(session: &str, root: &str) -> Option<There> {
    let state = read_session(session);
    let there = state.get("there")?.get(root)?;
    Some(There {
        known: there.get("known").and_then(string_array).unwrap_or_default(),
        made: there.get("made").and_then(string_array).unwrap_or_default(),
    })
}

pub fn write_there(session: &str, root: &str, there: &There) -> Result<(), String> {
    let mut state = read_session(session);
    let mut all = state.get("there").and_then(Value::as_object).cloned().unwrap_or_default();
    all.insert(root.to_string(), json!({ "known": there.known, "made": there.made }));
    state.insert("there".into(), Value::Object(all));
    write_session(session, state)
}

/** Ends the turn in progress without a check, as a prompt from a folder with no gates, or a failed start, does. */
pub fn forget_turn(session: &str) -> Result<(), String> {
    forget(session, "current")
}

fn forget(session: &str, key: &str) -> Result<(), String> {
    let mut state = read_session(session);
    if state.remove(key).is_some() { write_session(session, state) } else { Ok(()) }
}

/**
 * Whether the agent is yet to be told that the repo misses these tools, in this session: once told, a list is not
 * told again until it changes, since asking at every prompt someone who cannot install a tool only gets in the way.
 */
pub fn tell_once(session: &str, root: &str, missing: &[String]) -> Result<bool, String> {
    let mut state = read_session(session);
    let mut all = state.get("told").and_then(Value::as_object).cloned().unwrap_or_default();
    let told = all.get(root).and_then(string_array).unwrap_or_default();
    if told.join("\n") == missing.join("\n") {
        return Ok(false);
    }
    all.insert(root.to_string(), json!(missing));
    state.insert("told".into(), Value::Object(all));
    write_session(session, state)?;
    Ok(!missing.is_empty())
}

/**
 * Whether the agent is yet to be told how to act on a send-back of this repo, in this session: said once, it stays in
 * its context, and saying it again at every send-back only costs it tokens.
 */
pub fn tell_conduct_once(session: &str, root: &str) -> Result<bool, String> {
    let mut state = read_session(session);
    let mut told = state.get("conductTold").and_then(string_array).unwrap_or_default();
    if told.iter().any(|known| known == root) {
        return Ok(false);
    }
    told.push(root.to_string());
    state.insert("conductTold".into(), json!(told));
    write_session(session, state)?;
    Ok(true)
}

/** Forgets that the agent was told how to act: a session that starts again, or compacts, may have lost it. */
pub fn forget_conduct(session: &str) -> Result<(), String> {
    forget(session, "conductTold")
}

/** Forgets what the agent was told of missing tools, so a session that starts again, or resumes, is told again. */
pub fn forget_told(session: &str) -> Result<(), String> {
    forget(session, "told")
}

/**
 * The repo of the turn a check is about, whatever folder the agent stops in. A check that follows its own turn start
 * finds it unchecked, and the retry of a turn sent back finds it checked: any other check has no turn in progress.
 */
pub fn turn_root(session: &str, retry: bool) -> Option<String> {
    let state = read_session(session);
    let current = state.get("current")?.as_str()?.to_string();
    let checked = state.get("turns")?.get(&current)?.get("checked")?.as_bool()?;
    (!checked || retry).then_some(current)
}
