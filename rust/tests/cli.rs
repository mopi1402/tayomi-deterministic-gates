// The port of src/cli.test.ts, one test for one, played on the program itself. Its last test, on a Node before 24.2,
// has no twin here: the program has no Node under it to be too old. The Node of a helper is asked in old_node.rs.
mod common;
use common::*;

use deterministic_gates::hook::HOOK_EVENTS;
use deterministic_gates::js::strip_vt;
use serde_json::{Value, json};
use std::process::{Command, Stdio};

/// A repo of its own, removed when the test ends.
struct Repo(String);

impl Drop for Repo {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

fn repo() -> Repo {
    Repo(temp_repo())
}

struct Ran {
    status: Option<i32>,
    stdout: String,
    stderr: String,
}

fn cli(repo: &Repo, args: &[&str]) -> Ran {
    let ran = Command::new(env!("CARGO_BIN_EXE_deterministic-gates"))
        .args(args)
        .current_dir(&repo.0)
        .stdin(Stdio::null())
        .output()
        .expect("the program runs");
    Ran {
        status: ran.status.code(),
        stdout: strip_vt(&String::from_utf8_lossy(&ran.stdout)),
        stderr: String::from_utf8_lossy(&ran.stderr).into_owned(),
    }
}

fn usage() -> String {
    format!(
        "Usage: deterministic-gates check [--since <rev>] [--format json], or deterministic-gates hook <{}>",
        HOOK_EVENTS.join("|")
    )
}

fn gate(name: &str, files: &str, run: &str) -> Value {
    json!({ "name": name, "severity": "error", "files": files, "run": [run] })
}

/// A repo with a gate that fails and one that passes, on its one file.
fn red_and_green(repo: &Repo, more: &[Value]) {
    write_file(&repo.0, "fail.mjs", r#"console.log("a problem"); process.exit(1)"#);
    write_file(&repo.0, "pass.mjs", "");
    write_file(&repo.0, "a.ts", "1");
    let mut gates = vec![gate("red", "\\.ts$", "fail.mjs"), gate("green", "\\.ts$", "pass.mjs")];
    gates.extend(more.iter().cloned());
    write_gates(&repo.0, &gates);
}

/// The gates of a check printed as JSON, each as its name and its status.
fn statuses(stdout: &str) -> (Value, Vec<(String, String)>) {
    let printed: Value = serde_json::from_str(stdout).expect("the check prints JSON");
    let gates = printed["gates"].as_array().expect("gates");
    let named = gates.iter().map(|gate| (text(gate, "name"), text(gate, "status"))).collect();
    (printed["ok"].clone(), named)
}

fn text(value: &Value, field: &str) -> String {
    value[field].as_str().unwrap_or_default().to_string()
}

macro_rules! assert_match {
    ($text:expr, $pattern:expr) => {
        assert!(matches(&$text, $pattern, ""), "{:?} does not match {}", $text, $pattern)
    };
}

// "reports every gate on the whole repo, then each failed report, and exits with 1"
#[test]
fn reports_every_gate_on_the_whole_repo_then_each_failed_report_and_exits_with_1() {
    let repo = repo();
    red_and_green(&repo, &[]);
    let ran = cli(&repo, &["check"]);
    assert_eq!(ran.status, Some(1));
    assert_match!(ran.stdout, r"1\/2 gates green");
    assert_match!(ran.stdout, r"## red\na problem");
    assert!(!matches(&ran.stdout, "agent", ""), "{}", ran.stdout);
}

// "tells the command of a gate that there is no turn, with or without --since"
#[test]
fn tells_the_command_of_a_gate_that_there_is_no_turn_with_or_without_since() {
    let repo = repo();
    write_file(&repo.0, "said.mjs", "console.log(`no turn: ${process.env.GATES_NO_TURN}`); process.exit(1)");
    write_gates(&repo.0, &[gate("said", "\\.ts$", "said.mjs")]);
    commit_all(&repo.0, "start");
    write_file(&repo.0, "a.ts", "1");
    assert_match!(cli(&repo, &["check"]).stdout, r"## said\nno turn: 1");
    assert_match!(cli(&repo, &["check", "--since", "HEAD"]).stdout, r"## said\nno turn: 1");
}

// "exits with 0 when every gate is green"
#[test]
fn exits_with_0_when_every_gate_is_green() {
    let repo = repo();
    write_file(&repo.0, "pass.mjs", "");
    write_file(&repo.0, "a.ts", "1");
    write_gates(&repo.0, &[gate("green", "\\.ts$", "pass.mjs")]);
    let ran = cli(&repo, &["check"]);
    assert_eq!(ran.status, Some(0));
    assert_match!(ran.stdout, r"1\/1 gates green");
}

// "runs the one-shot command of a gate that keeps a watch, and starts no watch"
#[test]
fn runs_the_one_shot_command_of_a_gate_that_keeps_a_watch_and_starts_no_watch() {
    let repo = repo();
    write_file(&repo.0, "once.mjs", r#"console.log("a problem, once"); process.exit(1)"#);
    write_file(&repo.0, "watch.mjs", r#"import { writeFileSync } from "node:fs"; writeFileSync("watched", "")"#);
    write_file(&repo.0, "a.ts", "1");
    let watch = json!({
        "run": ["watch.mjs"],
        "cycleStart": "^rebuilding$",
        "cycleEnd": "^done$",
        "failed": "^FAIL ",
        "sync": "watch.sync",
    });
    let mut tests = gate("tests", "\\.ts$", "once.mjs");
    tests["watch"] = watch;
    write_gates(&repo.0, &[tests]);
    let ran = cli(&repo, &["check"]);
    assert_eq!(ran.status, Some(1));
    assert_match!(ran.stdout, r"## tests\na problem, once");
    assert!(!exists(&join(&repo.0, "watched")));
}

// "prints the check as JSON for a tool, each gate with its status, and exits the same"
#[test]
fn prints_the_check_as_json_for_a_tool_each_gate_with_its_status_and_exits_the_same() {
    let repo = repo();
    red_and_green(&repo, &[gate("styles", "\\.css$", "pass.mjs")]);
    let ran = cli(&repo, &["check", "--format", "json"]);
    assert_eq!(ran.status, Some(1));
    let printed: Value = serde_json::from_str(&ran.stdout).expect("the check prints JSON");
    assert_eq!(printed["ok"], json!(false));
    assert_eq!(printed["notes"], json!([]));
    let gates: Vec<Value> = printed["gates"]
        .as_array()
        .expect("gates")
        .iter()
        .map(|gate| {
            let mut kept = gate.clone();
            let timed = kept.as_object_mut().expect("a gate").shift_remove("durationMs").is_some_and(|ms| ms.is_number());
            kept["timed"] = json!(timed);
            kept
        })
        .collect();
    assert_eq!(
        json!(gates),
        json!([
            { "name": "red", "status": "failed", "report": "a problem", "timed": true },
            { "name": "green", "status": "passed", "timed": true },
            { "name": "styles", "status": "skipped", "timed": false },
        ])
    );
}

// "exits with 1 when a gate is out of time, and its JSON is not ok: nothing was judged"
#[test]
fn exits_with_1_when_a_gate_is_out_of_time_and_its_json_is_not_ok_nothing_was_judged() {
    let repo = repo();
    write_file(&repo.0, "slow.mjs", "setTimeout(() => {}, 10_000)");
    write_file(&repo.0, "a.ts", "1");
    let mut slow = gate("slow", "\\.ts$", "slow.mjs");
    slow["timeoutSeconds"] = json!(0.2);
    write_gates(&repo.0, &[slow]);
    assert_eq!(cli(&repo, &["check"]).status, Some(1));
    let ran = cli(&repo, &["check", "--format", "json"]);
    assert_eq!(ran.status, Some(1));
    let (ok, gates) = statuses(&ran.stdout);
    assert_eq!(ok, json!(false));
    assert_eq!(gates, [("slow".to_string(), "timed-out".to_string())]);
}

// "judges only what changed since a commit, with --since"
#[test]
fn judges_only_what_changed_since_a_commit_with_since() {
    let repo = repo();
    red_and_green(&repo, &[]);
    commit_all(&repo.0, "a debt");
    let ran = cli(&repo, &["check", "--since", "HEAD"]);
    assert_eq!(ran.status, Some(0));
    assert_match!(ran.stdout, "no file changed");
    write_file(&repo.0, "b.ts", "1");
    assert_eq!(cli(&repo, &["check", "--since", "HEAD"]).status, Some(1));
}

// "names a compared gate as not judged under --since, in the text and the JSON, and still exits with 0"
#[test]
fn names_a_compared_gate_as_not_judged_under_since_in_the_text_and_the_json_and_still_exits_with_0() {
    let repo = repo();
    write_file(&repo.0, "pass.mjs", "");
    let mut dead = gate("dead", "\\.ts$", "pass.mjs");
    dead["compare"] = json!("turn-start");
    write_gates(&repo.0, &[gate("green", "\\.ts$", "pass.mjs"), dead]);
    commit_all(&repo.0, "base");
    write_file(&repo.0, "a.ts", "1");
    let said = cli(&repo, &["check", "--since", "HEAD"]);
    assert_eq!(said.status, Some(0));
    assert_match!(said.stdout, r"1\/1 gates green");
    assert_match!(said.stdout, "dead not judged");
    for words in [["--since", "HEAD", "--format", "json"], ["--format", "json", "--since", "HEAD"]] {
        let ran = cli(&repo, &[&["check"], &words[..]].concat());
        assert_eq!(ran.status, Some(0));
        let (ok, gates) = statuses(&ran.stdout);
        assert_eq!(ok, json!(true));
        assert_eq!(
            gates,
            [("green".to_string(), "passed".to_string()), ("dead".to_string(), "not-judged".to_string())]
        );
    }
}

// "says so for a commit git does not know, and exits with 2"
#[test]
fn says_so_for_a_commit_git_does_not_know_and_exits_with_2() {
    let repo = repo();
    red_and_green(&repo, &[]);
    let ran = cli(&repo, &["check", "--since", "no-such-branch"]);
    assert_eq!(ran.status, Some(2));
    assert_eq!(ran.stdout, "");
    assert_match!(ran.stderr, "no-such-branch is not a commit of this repo");
}

// "prints the usage for --since with no commit, or given twice"
#[test]
fn prints_the_usage_for_since_with_no_commit_or_given_twice() {
    let repo = repo();
    red_and_green(&repo, &[]);
    let asked: [&[&str]; 3] = [&["--since"], &["--since", "HEAD", "--since", "HEAD"], &["HEAD"]];
    for words in asked {
        let ran = cli(&repo, &[&["check"], words].concat());
        assert_eq!(ran.status, Some(2));
        assert_eq!(ran.stderr.trim(), usage());
    }
}

// "prints the usage for a format it does not know, and exits with 2"
#[test]
fn prints_the_usage_for_a_format_it_does_not_know_and_exits_with_2() {
    let repo = repo();
    write_gates(&repo.0, &[gate("green", "\\.ts$", "pass.mjs")]);
    let ran = cli(&repo, &["check", "--format", "xml"]);
    assert_eq!(ran.status, Some(2));
    assert_eq!(ran.stdout, "");
    assert_eq!(ran.stderr.trim(), usage());
}

// "says so outside git, and exits with 2"
#[test]
fn says_so_outside_git_and_exits_with_2() {
    let repo = repo();
    remove(&join(&repo.0, ".git"));
    let ran = cli(&repo, &["check"]);
    assert_eq!(ran.status, Some(2));
    assert!(matches(&ran.stderr, "not in a git repository", "i"), "{}", ran.stderr);
}

// "says so in a repo with no gates file, and exits with 2"
#[test]
fn says_so_in_a_repo_with_no_gates_file_and_exits_with_2() {
    let repo = repo();
    let ran = cli(&repo, &["check"]);
    assert_eq!(ran.status, Some(2));
    assert!(matches(&ran.stderr, r"no \.gates\.json", "i"), "{}", ran.stderr);
}

// "says so when the gates file does not parse, and exits with 2 without a stack trace"
#[test]
fn says_so_when_the_gates_file_does_not_parse_and_exits_with_2_without_a_stack_trace() {
    let repo = repo();
    write_file(&repo.0, ".gates.json", "{");
    let ran = cli(&repo, &["check"]);
    assert_eq!(ran.status, Some(2));
    assert_match!(ran.stderr, r"\.gates\.json is not valid JSON");
    assert!(!matches(&ran.stderr, r"\n\s+at ", ""), "{}", ran.stderr);
}

// "print the usage, and exit with 2"
#[test]
fn words_it_does_not_know_print_the_usage_and_exit_with_2() {
    let repo = repo();
    let ran = cli(&repo, &["lint"]);
    assert_eq!(ran.status, Some(2));
    assert_eq!(ran.stderr.trim(), usage());
}
