use crate::check::{CheckedTurn, check_turn, start_session, start_turn};
use crate::config::{configured_root, gates_of, read_gates_files};
use crate::engine::engine_version;
use crate::js::{Res, cwd, parse_json};
use crate::report::{broken, failures, summary, tools_missing, tools_to_install};
use crate::send_back::{Judged, judge, waives_of};
use crate::snapshot::Git;
use crate::turn_state::{
    TurnState, forget_conduct, forget_session, forget_told, forget_turn, read_turn, tell_conduct_once, tell_once,
    turn_root, write_turn,
};
use crate::waive::hide_waives;
use crate::watch::end_session;
use serde_json::{Value, json};

/** The events the plugin hooks, each named as the CLI takes it. */
pub const HOOK_EVENTS: [&str; 4] = ["session-start", "turn-start", "check", "session-end"];

#[derive(Default)]
pub struct HookInput {
    pub session_id: Option<String>,
    pub stop_hook_active: Option<bool>,
    pub cwd: Option<String>,
    pub source: Option<String>,
    pub last_assistant_message: Option<String>,
}

pub fn parse_hook_input(text: &str) -> HookInput {
    let Some(Value::Object(input)) = parse_json(text) else { return HookInput::default() };
    let word = |name: &str| input.get(name).and_then(Value::as_str).map(str::to_string);
    HookInput {
        session_id: word("session_id"),
        stop_hook_active: input.get("stop_hook_active").and_then(Value::as_bool),
        cwd: word("cwd"),
        source: word("source"),
        last_assistant_message: word("last_assistant_message"),
    }
}

fn send_backs(count: f64) -> String {
    if count == 1.0 { "1 send-back".to_string() } else { format!("{count} send-backs") }
}

// How the stop ends, after the totals: sent back, stopped by the cap, or handed back once the agent was sent back.
fn ending(judged: &Judged) -> String {
    if judged.send_back {
        return format!("the agent is sent back to fix it ({} of {})", judged.count, judged.max);
    }
    if !judged.open.is_empty() {
        return if judged.max == 0.0 {
            "send-backs are off".to_string()
        } else {
            format!("stopped after {}", send_backs(judged.count))
        };
    }
    if judged.count != 0.0 { format!("after {}", send_backs(judged.count)) } else { String::new() }
}

// What the agent is told besides the reports: where it stands, and what became of its waive lines.
fn told(judged: &Judged) -> Vec<String> {
    let mut lines = vec![format!("This is send-back {} of {}.", judged.count, judged.max)];
    if !judged.waived.is_empty() {
        let names: Vec<&str> = judged.waived.iter().map(|(name, _)| name.as_str()).collect();
        lines.push(format!("Waived this turn, not to fix: {}.", names.join(", ")));
    }
    if !judged.fallen.is_empty() {
        lines.push(format!(
            "Your waiver of {} no longer holds: its report changed. Fix it, or waive it again.",
            judged.fallen.join(", ")
        ));
    }
    if !judged.unknown.is_empty() {
        lines.push(format!(
            "No gate is named {}. The gates of this turn: {}.",
            judged.unknown.join(", "),
            judged.gates.join(", ")
        ));
    }
    lines
}

/**
 * A red gate the agent did not waive sends it back with the reports, until the turn reaches its cap: a fix that
 * breaks another gate is caught, and a gate the agent cannot satisfy never loops. The owner sees each stop, the
 * waived gates with their reasons, and why the turn ended.
 */
pub fn stop_output(turn: &CheckedTurn, judged: &Judged, brief: bool) -> Value {
    let system_message = summary(turn, &ending(judged), &judged.waived);
    if !judged.send_back {
        return json!({ "systemMessage": system_message });
    }
    let reason = failures(turn, &judged.open, &told(judged), brief);
    json!({ "decision": "block", "reason": reason, "systemMessage": system_message })
}

const NO_VERSION: &str = "the version of the plugin could not be read in its package.json.";

// When the gates cannot run, such as with a gates file that does not parse, only the owner is told: a crash would
// show them a stack trace at best, and the agent is not to blame.
fn cannot_run(error: &str) -> Value {
    json!({ "systemMessage": broken(error) })
}

/**
 * A session that starts starts the watches of its repo. Whatever stops them is told at the prompt, which reads the
 * same gates.
 */
fn session_hook(git: &dyn Git, session: &str, cwd: &str) {
    if let Some(root) = configured_root(git, cwd) {
        let _ = start_session(git, session, &root);
    }
}

/**
 * A prompt ends the turn in progress; from a folder with no gates, or when the turn cannot start, no check will look
 * for a new one. When the gates of the repo miss tools, the agent is asked once to install them.
 */
fn prompt_hook(git: &dyn Git, session: &str, cwd: &str) -> Option<Value> {
    let asked = || -> Res<Option<Value>> {
        forget_turn(session)?;
        let Some(root) = configured_root(git, cwd) else { return Ok(None) };
        let missing = start_turn(git, session, &root)?;
        if !tell_once(session, &root, &missing)? {
            return Ok(None);
        }
        let prompts = gates_of(&read_gates_files(&root)?)?.prompts;
        Ok(Some(json!({
            "systemMessage": tools_missing(&missing),
            "hookSpecificOutput": {
                "hookEventName": "UserPromptSubmit",
                "additionalContext": tools_to_install(&missing, prompts.missing_tools.as_ref()),
            },
        })))
    };
    asked().unwrap_or_else(|error| Some(cannot_run(&error)))
}

/**
 * A stop checks the repo its turn started in, whatever folder the agent stops in, or that folder's repo otherwise,
 * reads the gates the agent's last message waives, and records what it told the agent for the next stop of the turn.
 */
fn stop_hook(git: &dyn Git, session: &str, cwd: &str, retry: bool, message: &str) -> Option<Value> {
    let root = turn_root(session, retry).or_else(|| configured_root(git, cwd))?;
    let stopped = || -> Res<Value> {
        let checked = check_turn(git, session, &root)?;
        let turn = read_turn(session, &root).ok_or("the turn was not recorded after its check.")?;
        let config = gates_of(&turn.config)?;
        let names: Vec<String> = config
            .gates
            .iter()
            .map(|gate| gate.name.clone())
            .chain(config.refused.iter().map(|(name, _)| name.clone()))
            .collect();
        let judged =
            judge(&checked.outcomes, &waives_of(message), names, config.max_send_backs, turn.send_backs.clone());
        write_turn(session, &root, &TurnState { send_backs: Some(judged.state.clone()), ..turn })?;
        let brief = judged.send_back && !tell_conduct_once(session, &root)?;
        Ok(stop_output(&checked, &judged, brief))
    };
    Some(stopped().unwrap_or_else(|error| cannot_run(&error)))
}

/**
 * Handles a hook event of a coding agent: Claude Code and Codex send the same input and read the same output. It does
 * nothing outside git, or in a repo with no gates file.
 */
pub fn handle_hook(git: &dyn Git, event: &str, text: &str) -> Res<Option<Value>> {
    let input = parse_hook_input(text);
    let Some(session) = input.session_id else { return Ok(None) };
    let cwd = input.cwd.unwrap_or_else(cwd);
    // The reports and the watches are kept by the version of the plugin: with none to read, no gate runs, and the
    // owner is told. A session that ends has no one to tell.
    if engine_version().is_none() {
        return Ok((event != "session-end").then(|| cannot_run(NO_VERSION)));
    }
    // A session that starts, resumes or is cleared asks again for the missing tools; a compaction goes on as it was.
    if event == "session-start" {
        if input.source.as_deref() != Some("compact") {
            forget_told(&session)?;
        }
        // A compaction may have summed up how to act on a send-back: the next one says it whole again.
        forget_conduct(&session)?;
        session_hook(git, &session, &cwd);
        return Ok(None);
    }
    // Codex gives a session that ends 3 s at most: the hook only stops the watches no other session uses, and
    // removes what the session kept.
    if event == "session-end" {
        end_session(&session);
        forget_session(&session);
        return Ok(None);
    }
    Ok(if event == "turn-start" {
        prompt_hook(git, &session, &cwd)
    } else {
        stop_hook(
            git,
            &session,
            &cwd,
            input.stop_hook_active.unwrap_or(false),
            &input.last_assistant_message.unwrap_or_default(),
        )
    })
}

/**
 * Claude Code's MessageDisplay hook, run on each batch of lines of a reply as it streams: what it prints for a batch
 * is the batch without its waive lines, or nothing when it holds none.
 */
pub fn display_of(input: &str) -> Option<String> {
    let payload = parse_json(input)?;
    let delta = payload.as_object()?.get("delta")?.as_str()?;
    let shown = hide_waives(delta);
    if shown == delta {
        return None;
    }
    // An empty displayContent is the protocol's own way to show nothing for the batch.
    Some(json!({ "hookSpecificOutput": { "hookEventName": "MessageDisplay", "displayContent": shown } }).to_string())
}
