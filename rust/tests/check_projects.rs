// The port of src/core/check-projects.test.ts: a gate that runs in more projects than the machine has cores.
mod common;
use common::*;

use deterministic_gates::check::{check_all, check_turn, start_turn};
use serde_json::{Value, json};

fn cores() -> usize {
    std::thread::available_parallelism().map(|cores| cores.get()).unwrap_or(1)
}

// One project more than may run at once: the last one waits for a free slot.
fn dirs() -> Vec<String> {
    (0..cores() + 1).map(|at| format!("p{at:03}")).collect()
}

fn last() -> String {
    dirs().last().cloned().unwrap_or_default()
}

// Marks in a log of the repo when it starts and ends, works for a second, and fails in a folder that holds bad.ts.
const TOOL: &str = r#"import { appendFileSync, existsSync } from "node:fs";
const log = new URL("../log", import.meta.url);
appendFileSync(log, "+");
await new Promise((done) => setTimeout(done, 1000));
appendFileSync(log, "-");
process.exit(existsSync("bad.ts") ? 1 : 0);"#;

/// The gate of the tests, with the time it is given.
fn gate(timeout_seconds: f64) -> Value {
    json!({
        "name": "each",
        "severity": "error",
        "files": "\\.ts$",
        "each": "project.json",
        "run": ["tools/tool.mjs"],
        "timeoutSeconds": timeout_seconds,
    })
}

fn touch(t: &Turn, files: &[String]) {
    for file in files {
        write_file(&t.repo, file, &uuid());
    }
}

/// The a.ts of every project.
fn sources() -> Vec<String> {
    dirs().iter().map(|dir| format!("{dir}/a.ts")).collect()
}

fn before_each() -> Turn {
    let t = turn();
    std::fs::create_dir(join(&t.repo, "tools")).expect("the tools folder");
    write_file(&t.repo, "tools/tool.mjs", TOOL);
    write_file(&t.repo, ".gitignore", "log\n");
    for dir in dirs() {
        std::fs::create_dir(join(&t.repo, &dir)).expect("the project folder");
        touch(&t, &[format!("{dir}/project.json"), format!("{dir}/a.ts")]);
    }
    t.gates(&[gate(1.7)]);
    t
}

// "runs at most as many of them at once as there are cores"
#[test]
fn runs_at_most_as_many_of_them_at_once_as_there_are_cores() {
    let _serial = serial();
    let t = before_each();
    t.gates(&[gate(30.0)]);
    let all = check_all(&t.repo, None).expect("the repo is checked");
    assert_eq!(all.outcomes.first().map(|outcome| outcome.ok), Some(true));
    let mut running: i64 = 0;
    let most = read(&join(&t.repo, "log"))
        .chars()
        .map(|mark| {
            running += if mark == '+' { 1 } else { -1 };
            running
        })
        .max();
    assert_eq!(most, Some(cores() as i64));
}

// "shares its time between them at the stop: one that waited too long is out of time, and named"
#[test]
fn shares_its_time_between_them_at_the_stop_one_that_waited_too_long_is_out_of_time_and_named() {
    let _serial = serial();
    let t = before_each();
    start_turn(&t.session, &t.repo).expect("the turn starts");
    touch(&t, &sources());
    let turn = check_turn(&t.session, &t.repo).expect("the turn is checked");
    let each = turn.outcomes.first().expect("an outcome");
    assert_eq!(each.timed_out, true);
    assert_eq!(each.ok, false);
    assert_eq!(each.projects, vec![last()]);
    assert_eq!(each.output, "Out of time after 1.7 s, so not judged. Make it faster, or move it to CI.");
}

// "is red when a project failed, and says which ones it ran out of time for"
#[test]
fn is_red_when_a_project_failed_and_says_which_ones_it_ran_out_of_time_for() {
    let _serial = serial();
    let t = before_each();
    start_turn(&t.session, &t.repo).expect("the turn starts");
    touch(&t, &[sources(), vec!["p000/bad.ts".to_string()]].concat());
    let turn = check_turn(&t.session, &t.repo).expect("the turn is checked");
    let each = turn.outcomes.first().expect("an outcome");
    // undefined in the TypeScript outcome: the field is a bool here, false when the gate was not out of time.
    assert_eq!(each.timed_out, false);
    assert_eq!(each.ok, false);
    assert_eq!(each.projects, vec!["p000".to_string()]);
    assert_eq!(each.unjudged, vec![last()]);
    let pattern = format!("^in p000, paths relative to it:\\n[^]*\\n\\nout of time, so not judged: {}$", last());
    assert!(matches(&each.output, &pattern, ""), "output: {}", each.output);
}

// "gives each of them the whole time of the gate on a check of the whole repo"
#[test]
fn gives_each_of_them_the_whole_time_of_the_gate_on_a_check_of_the_whole_repo() {
    let _serial = serial();
    let t = before_each();
    let all = check_all(&t.repo, None).expect("the repo is checked");
    let seen: Vec<(bool, bool)> = all.outcomes.iter().map(|outcome| (outcome.ok, outcome.timed_out)).collect();
    assert_eq!(seen, vec![(true, false)]);
}
