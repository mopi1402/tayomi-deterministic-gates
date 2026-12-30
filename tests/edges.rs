// Cases at the edges: each one closes a hole the mutation tests of run and check found.
mod common;
use common::watch::*;
use common::*;

use deterministic_gates::check::{CheckedTurn, check_all, check_turn, start_turn};
use deterministic_gates::command::command_of;
use deterministic_gates::config::{Gate, Gates, gates_of, read_gates, read_gates_files};
use deterministic_gates::outcome::failed;
use deterministic_gates::report_cache::cached_reports;
use deterministic_gates::run::{check, whole_project};
use deterministic_gates::snapshot::{Cli, Git};
use deterministic_gates::turn_state::read_turn;
use serde_json::{Value, json};
use std::time::Instant;

fn texts(list: &[&str]) -> Vec<String> {
    list.iter().map(|text| text.to_string()).collect()
}

fn gate(run: &[&str], compared: bool, timeout_seconds: f64) -> Gate {
    Gate {
        name: "gate".into(),
        files: "\\.ts$".into(),
        run: texts(run),
        compared,
        ignore_lines: None,
        line_key: None,
        timeout_seconds,
        watch: None,
        max_report_chars: None,
        omit_lines: None,
        prompt: None,
        broken_exit_codes: None,
        each: None,
    }
}

// The folder a test of one gate runs in, removed after it.
struct Root {
    path: String,
}

fn root() -> Root {
    Root { path: temp_dir("gates-edges-") }
}

impl Drop for Root {
    fn drop(&mut self) {
        remove(&self.path);
    }
}

fn start(turn: &Turn) -> Vec<String> {
    start_turn(&Cli, &turn.session, &turn.repo).expect("the turn starts")
}

fn checked(turn: &Turn) -> CheckedTurn {
    check_turn(&Cli, &turn.session, &turn.repo).expect("the turn is checked")
}

fn compared(name: &str) -> Value {
    json!({ "name": name, "severity": "error", "files": "\\.ts$", "run": ["tool.mjs"], "compare": "turn-start" })
}

// describe: a command that cannot run

#[test]
fn fails_on_a_command_it_may_not_run_and_says_so_where_a_missing_one_is_broken() {
    let _serial = serial();
    let root = root();
    write_file(&root.path, "bin/tool", "#!/bin/sh\nexit 0\n");
    let outcome = check(&root.path, &gate(&["bin/tool"], false, 60.0), &texts(&["a.ts"]), "abc", None, false, &[]);
    assert!(!outcome.ok);
    assert!(!outcome.broken);
    assert_eq!(outcome.output, "exit code EACCES, no output");
}

// describe: a report under the size a gate may print

#[test]
fn passes_with_a_report_of_two_megabytes() {
    let _serial = serial();
    let root = root();
    write_file(&root.path, "tool.mjs", "process.stdout.write(\"x\".repeat(2 * 1024 * 1024))");
    let outcome = check(&root.path, &gate(&["tool.mjs"], false, 60.0), &texts(&["a.ts"]), "abc", None, false, &[]);
    assert!(outcome.ok);
    assert_eq!(outcome.output.len(), 2 * 1024 * 1024);
}

// describe: the time a compared gate has as the turn starts

#[test]
fn stops_a_compared_gate_at_the_time_the_turn_start_has_left_when_it_is_less_than_its_own() {
    let _serial = serial();
    let root = root();
    write_file(&root.path, "tool.mjs", "setTimeout(() => {}, 10_000)");
    let started = Instant::now();
    let report = whole_project(&root.path, &gate(&["tool.mjs"], true, 5.0), 300.0);
    assert_eq!(report, (false, None));
    assert!(started.elapsed().as_millis() < 3000, "took {} ms", started.elapsed().as_millis());
}

// describe: a package of node_modules with several commands

#[test]
fn runs_the_command_of_the_name_of_a_package_whatever_its_place_among_the_commands() {
    let _serial = serial();
    let root = root();
    let bin = json!({ "other": "./bin/other", "tool": "./bin/tool" });
    write_file(&root.path, "node_modules/tool/package.json", &json!({ "bin": bin }).to_string());
    let command = command_of(&root.path, "tool", &root.path).expect("a command");
    assert_eq!(command.args, vec![join(&root.path, "node_modules/tool/bin/tool")]);
}

// describe: the reports of a turn start

#[test]
fn keeps_the_report_of_each_compared_gate_as_the_turn_starts() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "tool.mjs", r#"console.log("fine")"#);
    t.gates(&[compared("dead"), compared("clones")]);
    start(&t);
    let mut names: Vec<String> = read_turn(&t.session, &t.repo)
        .map(|turn| turn.baselines.into_iter().map(|(name, _)| name).collect())
        .unwrap_or_default();
    names.sort();
    assert_eq!(names, texts(&["clones", "dead"]));
}

#[test]
fn leaves_no_report_for_the_next_turn_when_a_compared_gate_breaks_at_the_stop() {
    let _serial = serial();
    let t = turn();
    let tool = r#"import { existsSync } from "node:fs";
console.log("fine");
process.exit(existsSync("a.ts") ? 1 : 0);"#;
    write_file(&t.repo, "tool.mjs", tool);
    t.gates(&[compared("dead")]);
    start(&t);
    write_file(&t.repo, "a.ts", "1");
    assert_eq!(checked(&t).outcomes.first().map(|outcome| outcome.broken), Some(true));
    let gates = gates_of(&read_gates_files(&t.repo).expect("the gates files")).expect("the gates").gates;
    let (_, tree) = Cli.snapshot(&t.repo).expect("a snapshot");
    assert_eq!(cached_reports(&t.repo, &tree)(&gates[0]), None);
}

// describe: a turn the owner interrupts

#[test]
fn takes_the_time_of_the_prompt_that_follows_it() {
    let _serial = serial();
    let t = turn();
    start(&t);
    let first = read_turn(&t.session, &t.repo).and_then(|turn| turn.at).expect("a time");
    sleep(30);
    start(&t);
    let second = read_turn(&t.session, &t.repo).and_then(|turn| turn.at).expect("a time");
    assert!(second > first, "{second} is not after {first}");
}

// describe: a gate that reads the whole project

#[test]
fn runs_for_a_file_deleted_with_its_folder_when_it_asks_for_neither_files_nor_folders() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "tool.mjs", r#"console.log("ran")"#);
    write_file(&t.repo, "gone/a.ts", "1");
    t.gates(&[json!({ "name": "whole", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs"] })]);
    start(&t);
    remove(&join(&t.repo, "gone"));
    let checked = checked(&t);
    assert_eq!(checked.outcomes.iter().map(|outcome| outcome.name.as_str()).collect::<Vec<_>>(), vec!["whole"]);
}

// describe: a check of the whole repo

#[test]
fn tells_the_command_of_a_gate_that_no_turn_ends() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "a.ts", "1");
    let run = ["sh", "-c", "echo ${GATES_NO_TURN:-none}"];
    t.gates(&[json!({ "name": "env", "severity": "error", "files": "\\.ts$", "run": run })]);
    let all = check_all(&Cli, &t.repo, None).expect("the repo is checked");
    assert_eq!(all.outcomes.first().map(|outcome| outcome.output.as_str()), Some("1"));
}

// describe: a gate that runs in each project

fn each(run: &str, timeout_seconds: f64) -> Value {
    json!({
        "name": "each",
        "severity": "error",
        "files": "\\.ts$",
        "each": "project.json",
        "run": [run],
        "timeoutSeconds": timeout_seconds,
    })
}

#[test]
fn is_named_as_the_turn_starts_when_only_a_folder_that_is_no_project_has_its_tool() {
    use std::os::unix::fs::PermissionsExt;
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, ".gitignore", "node_modules\n");
    t.write(&["api/project.json", "api/a.ts", "docs/a.ts"]);
    let tool = join(&t.repo, "docs/node_modules/.bin/say-where");
    write_file(&t.repo, "docs/node_modules/.bin/say-where", "#!/bin/sh\necho here\n");
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).expect("the tool runs");
    t.gates(&[each("say-where", 60.0)]);
    let told = start(&t);
    assert_eq!(told.len(), 1, "told: {told:?}");
    assert!(told[0].starts_with("each: say-where is not installed"), "told: {told:?}");
}

#[test]
fn is_out_of_time_and_not_red_when_a_project_could_not_start_in_the_time_left() {
    let _serial = serial();
    let t = turn();
    let cores = std::thread::available_parallelism().map(|cores| cores.get()).unwrap_or(1);
    let dirs: Vec<String> = (0..cores + 1).map(|at| format!("p{at:03}")).collect();
    write_file(&t.repo, "tools/tool.mjs", "setTimeout(() => {}, 5000)");
    for dir in &dirs {
        t.write(&[&format!("{dir}/project.json"), &format!("{dir}/a.ts")]);
    }
    // No project ends in the time of the gate: the last one waits for a place, and finds no time left.
    t.gates(&[each("tools/tool.mjs", 0.5)]);
    start(&t);
    for dir in &dirs {
        t.write(&[&format!("{dir}/a.ts")]);
    }
    let checked = checked(&t);
    let ran = checked.outcomes.first().expect("an outcome");
    assert!(ran.timed_out);
    assert!(!failed(ran));
    assert_eq!(ran.projects, dirs);
    assert_eq!(ran.output, "Out of time after 0.5 s, so not judged. Make it faster, or move it to CI.");
}

// describe: the gates file

fn lint() -> Value {
    json!({ "name": "lint", "severity": "error", "files": "\\.ts$", "run": ["eslint"] })
}

fn named(name: Value) -> Value {
    let mut gate = lint();
    gate["name"] = name;
    gate
}

/// What the file is refused for, whether as a whole or for its first gate, or nothing when it is read.
fn refused(shared: &Value, local: Option<&Value>) -> Option<String> {
    match read_gates(Some(&shared.to_string()), local.map(Value::to_string).as_deref()) {
        Err(why) => Some(why),
        Ok(Gates { refused, .. }) => refused.first().map(|(_, why)| why.clone()),
    }
}

fn refused_gate(gate: Value) -> Option<String> {
    refused(&json!({ "gates": [gate] }), None)
}

#[test]
fn refuses_a_name_that_is_not_lowercase_words_joined_by_hyphens() {
    let _serial = serial();
    for wrong in ["Lint", "lint_ts", "2lint", "-lint", "lint ts", ""] {
        let why = refused_gate(named(json!(wrong))).unwrap_or_default();
        assert!(why.contains("lowercase words joined by hyphens"), "{wrong}: {why}");
    }
    assert_eq!(refused_gate(named(json!("lint-2-ts"))), None);
}

#[test]
fn refuses_a_file_with_a_gate_that_has_no_name() {
    let _serial = serial();
    let mut nameless = lint();
    nameless.as_object_mut().expect("a gate").remove("name");
    for wrong in [nameless, named(json!(1))] {
        let why = refused_gate(wrong).unwrap_or_default();
        assert!(why.contains("every gate has a name"), "{why}");
    }
}

#[test]
fn refuses_a_time_of_zero_for_a_gate_and_for_the_check() {
    let _serial = serial();
    let mut instant = lint();
    instant["timeoutSeconds"] = json!(0);
    assert!(refused_gate(instant).unwrap_or_default().contains("timeoutSeconds is a positive number"));
    let why = refused(&json!({ "gates": [lint()], "maxTimeoutSeconds": 0 }), None).unwrap_or_default();
    assert!(why.contains("maxTimeoutSeconds is a positive number"), "{why}");
}

#[test]
fn refuses_an_empty_text_to_replace_the_prompt_of_a_gate() {
    let _serial = serial();
    let mut silent = lint();
    silent["prompt"] = json!({ "replace": "" });
    assert!(refused_gate(silent).unwrap_or_default().contains("prompt is a text to add"));
}

#[test]
fn keeps_the_value_of_the_shared_file_where_the_local_one_gives_null() {
    let _serial = serial();
    let shared = json!({ "gates": [lint()], "maxTimeoutSeconds": 10 }).to_string();
    let local = json!({ "maxTimeoutSeconds": null }).to_string();
    let read = read_gates(Some(&shared), Some(&local)).expect("gates");
    assert_eq!(read.gates.first().map(|gate| gate.timeout_seconds), Some(10.0));
}

#[test]
fn refuses_a_gates_file_it_cannot_read_where_a_missing_one_gives_no_gate() {
    let _serial = serial();
    let t = turn();
    remove(&join(&t.repo, ".gates.json"));
    assert!(read_gates_files(&t.repo).is_ok());
    std::fs::create_dir(join(&t.repo, ".gates.json")).expect("a folder in place of the file");
    assert!(read_gates_files(&t.repo).is_err());
}

#[test]
fn refuses_a_watch_whose_sync_file_is_outside_the_repo_by_an_absolute_path() {
    let _serial = serial();
    assert_eq!(refused_gate(gate_with(&["watch.mjs"], json!({}))), None);
    let why = refused_gate(gate_with(&["watch.mjs"], json!({ "sync": "/tmp/watch.sync" }))).unwrap_or_default();
    assert!(why.contains("watch.sync is a file of the repo"), "{why}");
}
