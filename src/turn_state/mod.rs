use crate::config::GatesFiles;
use crate::head::There;
use crate::js::{join, read_json_file, string_array, tmpdir, word_chars};
use serde_json::{Map, Value, json};

mod shape;
mod stored;

use shape::is_session_state;
use stored::{turn_of, turn_value};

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
    let mut kept: Record =
        turns.into_iter().filter(|(_, kept)| kept.get("checked").and_then(Value::as_bool) == Some(false)).collect();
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

/** Forgets the session whole, once it ends: a session that resumes starts as a new one does. */
pub fn forget_session(session: &str) {
    let _ = std::fs::remove_file(state_file(session));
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
