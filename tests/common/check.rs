// What the tests of a check build again and again: the turn started and checked, and what a check said.
use super::*;

use deterministic_gates::check::{CheckedTurn, check_all, check_turn, start_turn};
use deterministic_gates::config::{gates_of, read_gates_files};
use deterministic_gates::outcome::Outcome;
use deterministic_gates::report_cache::cached_reports;
use deterministic_gates::turn_state::{TurnState, read_turn};
use serde_json::{Value, json};

pub fn cached_now(turn: &Turn) -> Option<String> {
    let repo = &turn.repo;
    let gates = gates_of(&read_gates_files(repo).expect("the gates files")).expect("the gates").gates;
    let gate = gates.first()?;
    let (_, tree) = turn.git().snapshot(repo).expect("a snapshot");
    cached_reports(repo, &tree)(gate)
}

pub fn start(turn: &Turn) -> Vec<String> {
    start_turn(turn.git(), &turn.session, &turn.repo).expect("the turn starts")
}

pub fn check(turn: &Turn) -> CheckedTurn {
    check_turn(turn.git(), &turn.session, &turn.repo).expect("the turn is checked")
}

pub fn all(turn: &Turn, since: Option<&str>) -> CheckedTurn {
    check_all(turn.git(), &turn.repo, since).expect("the repo is checked")
}

pub fn state(turn: &Turn) -> Option<TurnState> {
    read_turn(&turn.session, &turn.repo)
}

pub fn note(checked: &CheckedTurn) -> &str {
    checked.note.as_deref().unwrap_or("")
}

pub fn find<'a>(checked: &'a CheckedTurn, name: &str) -> Option<&'a Outcome> {
    checked.outcomes.iter().find(|outcome| outcome.name == name)
}

pub fn names(checked: &CheckedTurn) -> Vec<&str> {
    checked.outcomes.iter().map(|outcome| outcome.name.as_str()).collect()
}

pub fn first_output(checked: &CheckedTurn) -> Option<&str> {
    checked.outcomes.first().map(|outcome| outcome.output.as_str())
}

pub fn blocks(outcome: Option<&Outcome>) -> Option<Vec<(String, String)>> {
    let blocks = outcome?.blocks.as_ref()?;
    Some(blocks.iter().map(|block| (block.dir.clone(), block.output.clone())).collect())
}

/// The gate these tests compare with the start of the turn: it runs `tool.mjs` on the TypeScript files.
pub fn dead() -> Value {
    json!({ "name": "dead", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs"], "compare": "turn-start" })
}

/// A turn in a repo whose only gate is the compared one, with the given source as its tool.
pub fn compared(tool: &str) -> Turn {
    let t = turn_in_memory();
    write_file(&t.repo, "tool.mjs", tool);
    t.gates(&[dead()]);
    t
}

pub const NOT_INSTALLED: &str = "it is neither a package of node_modules nor a program on the PATH.";

pub fn failing() -> Value {
    json!({ "name": "fail", "severity": "error", "files": "\\.ts$", "run": ["fail.mjs"] })
}

pub fn whole() -> Value {
    json!({ "name": "whole", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs"] })
}

pub fn named() -> Value {
    json!({ "name": "named", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs", "{files}"] })
}
