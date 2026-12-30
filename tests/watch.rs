// A gate that keeps a watch: the turn is judged on the last cycle of the watch.
mod common;
use common::*;

use serde_json::{Value, json};
use std::time::SystemTime;

/// The date of a file in milliseconds, as statSync gives it.
fn mtime_ms(path: &str) -> u128 {
    let modified = std::fs::metadata(path).expect("the file").modified().expect("its date");
    modified.duration_since(SystemTime::UNIX_EPOCH).expect("after 1970").as_nanos()
}

// "sends the agent back with the failing lines of the last cycle of the watch the prompt started"
#[test]
fn sends_the_agent_back_with_the_failing_lines_of_the_last_cycle_of_the_watch_the_prompt_started() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "broken");
    let stopped = agent.stop(&repo);
    assert_sent_back_for(&stopped, "a.ts");
}

// "starts the watch at the stop when no hook started it, and judges the turn on it"
#[test]
fn starts_the_watch_at_the_stop_when_no_hook_started_it_and_judges_the_turn_on_it() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    write_file(&repo, "a.ts", "broken");
    let stopped = agent.stop(&repo);
    assert_sent_back_for(&stopped, "a.ts");
}

// "passes a turn that fixes the failure, judged on the last cycle alone"
#[test]
fn passes_a_turn_that_fixes_the_failure_judged_on_the_last_cycle_alone() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "broken");
    agent.stop(&repo);
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "fixed");
    let stopped = agent.stop(&repo);
    let_go_showing(&stopped, r"1\/1 gates green");
}

// "sends the agent back with only the lines a compared watch added since the turn started"
#[test]
fn sends_the_agent_back_with_only_the_lines_a_compared_watch_added_since_the_turn_started() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, compared());
    write_file(&repo, "old.ts", "broken");
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "broken");
    let stopped = agent.stop(&repo);
    assert_sent_back_for(&stopped, "a.ts");
    assert!(!matches(&said(&stopped, "reason"), r"old\.ts", ""), "reason: {}", said(&stopped, "reason"));
}

// "passes a turn whose compared watch prints only the failures the turn started with"
#[test]
fn passes_a_turn_whose_compared_watch_prints_only_the_failures_the_turn_started_with() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, compared());
    write_file(&repo, "old.ts", "broken");
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "fine");
    let stopped = agent.stop(&repo);
    assert_eq!(field(&stopped, "decision"), None);
    let shown = shown(&stopped);
    assert!(matches(&shown, r"1\/1 gates green", ""), "shown: {shown}");
    assert!(!matches(&shown, r"not compared", ""), "shown: {shown}");
}

// "says a compared watch with no report from the turn start judged nothing"
#[test]
fn says_a_compared_watch_with_no_report_from_the_turn_start_judged_nothing() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, compared());
    write_file(&repo, "a.ts", "broken");
    let stopped = agent.stop(&repo);
    let_go_showing(&stopped, r"tests not judged: no report from the turn start to compare its cycle with");
}

// "sends the agent back with the lines a failed build prints after the line that ends its cycle"
#[test]
fn sends_the_agent_back_with_the_lines_a_failed_build_prints_after_the_line_that_ends_its_cycle() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "syntax");
    let stopped = agent.stop(&repo);
    assert_eq!(field(&stopped, "decision"), Some(json!("block")));
    assert!(
        matches(&said(&stopped, "reason"), r"^build failed\nerror: a\.ts$", "m"),
        "reason: {}",
        said(&stopped, "reason")
    );
}

// "skips the gate without waiting on the watch when the turn changes no file it looks at"
#[test]
fn skips_the_gate_without_waiting_on_the_watch_when_the_turn_changes_no_file_it_looks_at() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    agent.prompt(&repo);
    write_file(&repo, "notes.md", "words");
    let asked = mtime_ms(&join(&repo, "watch.sync"));
    let stopped = agent.stop(&repo);
    // The engine asks a watch for a cycle by touching its sync file: left as it was, the watch was not asked.
    assert_eq!(mtime_ms(&join(&repo, "watch.sync")), asked);
    assert!(matches(&shown(&stopped), r"no gate looks at the 1 changed file", ""), "shown: {}", shown(&stopped));
}

// "leaves out a gate whose watch is wrong, says why, and still runs the others"
#[test]
fn leaves_out_a_gate_whose_watch_is_wrong_says_why_and_still_runs_the_others() {
    let _serial = serial();
    let agent = session();
    let mut compared_with_failed = gate();
    compared_with_failed["compare"] = json!("turn-start");
    let cases: Vec<(Value, &str)> = vec![
        (
            gate_with(&["watch.mjs", "{files}"], json!({})),
            r"tests not run, its entry is wrong: a watch outlives the turn",
        ),
        (
            gate_with(&["watch.mjs", "--since={turn}"], json!({})),
            r"tests not run, its entry is wrong: a watch outlives the turn",
        ),
        (
            gate_with(&["watch.mjs"], json!({ "failed": "(" })),
            r"tests not run, its entry is wrong: watch\.failed is a regular expression",
        ),
        (gate_with(&["watch.mjs"], json!({ "cycleEnd": null })), r"watch\.cycleEnd is a regular expression"),
        (gate_with(&["watch.mjs"], json!({ "debounce": 1 })), r"unknown field watch\.debounce"),
        (
            gate_with(&["watch.mjs"], json!({ "sync": null })),
            r"watch\.sync is a file of the repo the watch opens a cycle for",
        ),
        (gate_with(&["watch.mjs"], json!({ "sync": "../watch.sync" })), r"watch\.sync is a file of the repo"),
        (gate_with(&["watch.mjs"], json!({ "frozen": "(" })), r"watch\.frozen is a regular expression"),
        (compared_with_failed, r"a compared watch fails on the lines its cycle added: no watch\.failed"),
    ];
    for (entry, why) in cases {
        let gates = json!({
            "gates": [entry, { "name": "fail", "severity": "error", "files": "\\.ts$", "run": ["false"] }],
        });
        let repo = agent.repo_with(Some(&gates.to_string()));
        agent.prompt(&repo);
        write_file(&repo, "a.ts", "broken");
        let stopped = agent.stop(&repo);
        assert!(matches(&said(&stopped, "reason"), r"^## fail$", "m"), "{why}, reason: {}", said(&stopped, "reason"));
        assert!(matches(&shown(&stopped), why, ""), "{why}, shown: {}", shown(&stopped));
    }
}
