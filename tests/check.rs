// The check of a turn: which gates run, on which files, and what each says.
mod common;
use common::*;

use deterministic_gates::check::{CheckedTurn, check_all, check_turn, start_turn};
use deterministic_gates::config::{GatesFiles, gates_of, read_gates_files};
use deterministic_gates::report_cache::cached_reports;
use deterministic_gates::run::Outcome;
use deterministic_gates::snapshot::snapshot;
use deterministic_gates::turn_state::{SendBacks, TurnState, read_turn, write_turn};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

fn cached_now(repo: &str) -> Option<String> {
    let gates = gates_of(&read_gates_files(repo).expect("the gates files")).expect("the gates").gates;
    let gate = gates.first()?;
    let (_, tree) = snapshot(repo).expect("a snapshot");
    cached_reports(repo, &tree)(gate)
}

fn start(turn: &Turn) -> Vec<String> {
    start_turn(&turn.session, &turn.repo).expect("the turn starts")
}

fn check(turn: &Turn) -> CheckedTurn {
    check_turn(&turn.session, &turn.repo).expect("the turn is checked")
}

fn all(turn: &Turn, since: Option<&str>) -> CheckedTurn {
    check_all(&turn.repo, since).expect("the repo is checked")
}

fn state(turn: &Turn) -> Option<TurnState> {
    read_turn(&turn.session, &turn.repo)
}

fn note(checked: &CheckedTurn) -> &str {
    checked.note.as_deref().unwrap_or("")
}

fn find<'a>(checked: &'a CheckedTurn, name: &str) -> Option<&'a Outcome> {
    checked.outcomes.iter().find(|outcome| outcome.name == name)
}

fn names(checked: &CheckedTurn) -> Vec<&str> {
    checked.outcomes.iter().map(|outcome| outcome.name.as_str()).collect()
}

fn first_output(checked: &CheckedTurn) -> Option<&str> {
    checked.outcomes.first().map(|outcome| outcome.output.as_str())
}

fn blocks(outcome: Option<&Outcome>) -> Option<Vec<(String, String)>> {
    let blocks = outcome?.blocks.as_ref()?;
    Some(blocks.iter().map(|block| (block.dir.clone(), block.output.clone())).collect())
}

/// A gate with some of its fields set again, as `{ ...gate, field }` does.
fn with(gate: &Value, fields: Value) -> Value {
    let mut made = gate.clone();
    for (key, value) in fields.as_object().expect("fields") {
        made[key] = value.clone();
    }
    made
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|text| text.to_string()).collect()
}

const NOT_INSTALLED: &str = "it is neither a package of node_modules nor a program on the PATH.";

// describe: a turn the owner interrupts

// "is checked with the next turn: the next one starts where it did"
#[test]
fn is_checked_with_the_next_turn_the_next_one_starts_where_it_did() {
    let _serial = serial();
    let t = turn();
    start(&t);
    let interrupted = state(&t).map(|turn| turn.start);
    write_file(&t.repo, "written-before-the-interruption.ts", "1");
    start(&t);
    assert_eq!(state(&t).map(|turn| turn.start), interrupted);
}

// "never holds back a turn once a check covered it"
#[test]
fn never_holds_back_a_turn_once_a_check_covered_it() {
    let _serial = serial();
    let t = turn();
    start(&t);
    let checked = state(&t).map(|turn| turn.start);
    write_file(&t.repo, "checked.ts", "1");
    check(&t);
    start(&t);
    assert_ne!(state(&t).map(|turn| turn.start), checked);
    assert_eq!(state(&t).map(|turn| turn.checked), Some(false));
}

// describe: a check with no recorded start

// "still checks, from the last commit, and says so"
#[test]
fn still_checks_from_the_last_commit_and_says_so() {
    let _serial = serial();
    let t = turn();
    let checked = check(&t);
    assert!(matches(note(&checked), r"no turn start recorded", ""), "note: {}", note(&checked));
    assert_eq!(state(&t).map(|turn| turn.checked), Some(true));
}

// "says which compared gates had no report to compare with, instead of a silent green"
#[test]
fn says_which_compared_gates_had_no_report_to_compare_with_instead_of_a_silent_green() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "tool.mjs", r#"console.log("old problem")"#);
    t.gates(&[json!({ "name": "dead", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs"], "compare": "turn-start" })]);
    write_file(&t.repo, "a.ts", "1");
    let checked = check(&t);
    assert!(
        matches(note(&checked), r"dead not compared: no report from the turn start", ""),
        "note: {}",
        note(&checked)
    );
}

// describe: the gates a turn is checked with

fn failing() -> Value {
    json!({ "name": "fail", "severity": "error", "files": "\\.ts$", "run": ["fail.mjs"] })
}

// "are the ones it started with, even when the turn weakens .gates.json, and the check says so"
#[test]
fn are_the_ones_it_started_with_even_when_the_turn_weakens_gates_json_and_the_check_says_so() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "fail.mjs", "process.exit(1)");
    t.gates(&[failing()]);
    start(&t);
    t.gates(&[]);
    write_file(&t.repo, "a.ts", "1");
    let checked = check(&t);
    assert_eq!(find(&checked, "fail").map(|outcome| outcome.ok), Some(false));
    assert!(
        matches(note(&checked), r"the turn changed \.gates\.json: checked with the gates as the turn started", ""),
        "note: {}",
        note(&checked)
    );
}

// "are the ones it started with, even when the turn turns one off in an ignored .gates.local.json"
#[test]
fn are_the_ones_it_started_with_even_when_the_turn_turns_one_off_in_an_ignored_gates_local_json() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "fail.mjs", "process.exit(1)");
    write_file(&t.repo, ".gitignore", ".gates.local.json\n");
    t.gates(&[failing()]);
    start(&t);
    write_file(&t.repo, ".gates.local.json", &json!({ "gates": [{ "name": "fail", "severity": "off" }] }).to_string());
    write_file(&t.repo, "a.ts", "1");
    let checked = check(&t);
    assert_eq!(find(&checked, "fail").map(|outcome| outcome.ok), Some(false));
    assert!(matches(note(&checked), r"the turn changed \.gates\.local\.json", ""), "note: {}", note(&checked));
}

// describe: a check whose recorded start git no longer has

// "checks from the last commit and says so, so the next turns are not held on it"
#[test]
fn checks_from_the_last_commit_and_says_so_so_the_next_turns_are_not_held_on_it() {
    let _serial = serial();
    let t = turn();
    let lost = TurnState {
        start: "0123456789abcdef0123456789abcdef01234567".into(),
        baselines: Vec::new(),
        config: GatesFiles::default(),
        checked: false,
        ..TurnState::default()
    };
    write_turn(&t.session, &t.repo, &lost).expect("the turn is written");
    let checked = check(&t);
    assert!(matches(note(&checked), r"turn start lost", ""), "note: {}", note(&checked));
    assert_eq!(state(&t).map(|turn| turn.checked), Some(true));
}

// describe: a check of the whole repo

// "runs each gate on every file of the repo, committed or not, whatever the turn changed"
#[test]
fn runs_each_gate_on_every_file_of_the_repo_committed_or_not_whatever_the_turn_changed() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "tool.mjs", "console.log(process.argv.slice(2).join(' ')); process.exit(1)");
    t.gates(&[json!({ "name": "list", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs", "{files}"] })]);
    write_file(&t.repo, "committed.ts", "1");
    commit_all(&t.repo, "old");
    start(&t);
    write_file(&t.repo, "new.ts", "1");
    let checked = all(&t, None);
    assert_eq!(find(&checked, "list").map(|outcome| outcome.output.as_str()), Some("committed.ts new.ts"));
}

// "counts every line of a compared gate, not only the ones a turn added"
#[test]
fn counts_every_line_of_a_compared_gate_not_only_the_ones_a_turn_added() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "tool.mjs", r#"console.log("old problem")"#);
    t.gates(&[json!({ "name": "dead", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs"], "compare": "turn-start" })]);
    write_file(&t.repo, "a.ts", "1");
    let checked = all(&t, None);
    assert_eq!(
        checked.outcomes.iter().map(|outcome| (outcome.name.as_str(), outcome.ok, outcome.output.as_str())).collect::<Vec<_>>(),
        vec![("dead", false, "old problem")],
    );
}

// describe: a check of what changed since a commit

// Says the turn and the files it is given.
const SAYS: &str = r#"console.log(process.argv.slice(2).join(" "))"#;

fn says_gate() -> Value {
    json!({ "name": "says", "severity": "error", "files": "\\.ts$", "run": ["tools/says.mjs", "{turn}", "{files}"] })
}

fn since_turn() -> Turn {
    let t = turn();
    std::fs::create_dir(join(&t.repo, "tools")).expect("the tools folder");
    write_file(&t.repo, "tools/says.mjs", SAYS);
    t.write(&["old.ts", "gone.ts", "api/project.json", "api/a.ts", "jobs/project.json", "jobs/c.ts"]);
    commit_all(&t.repo, "base");
    t
}

// "gives a gate that commit as the turn, and the files that differ from it, committed since or not"
#[test]
fn gives_a_gate_that_commit_as_the_turn_and_the_files_that_differ_from_it_committed_since_or_not() {
    let _serial = serial();
    let t = since_turn();
    t.gates(&[says_gate()]);
    let base = git(&t.repo, &["rev-parse", "HEAD"]);
    t.write(&["committed.ts"]);
    remove(&join(&t.repo, "gone.ts"));
    commit_all(&t.repo, "more");
    t.write(&["written.ts"]);
    let checked = all(&t, Some("HEAD~1"));
    assert_eq!(checked.changed, strings(&[".gates.json", "committed.ts", "gone.ts", "written.ts"]));
    assert_eq!(first_output(&checked), Some(format!("{base} committed.ts written.ts").as_str()));
}

// "runs a gate in each project that changed since, and in no other"
#[test]
fn runs_a_gate_in_each_project_that_changed_since_and_in_no_other() {
    let _serial = serial();
    let t = since_turn();
    t.gates(&[with(&says_gate(), json!({ "each": "project.json", "run": ["tools/says.mjs", "{files}"] }))]);
    commit_all(&t.repo, "gates");
    t.write(&["api/a.ts"]);
    assert_eq!(first_output(&all(&t, Some("HEAD"))), Some("a.ts"));
}

// "skips a gate that looks at no file changed since"
#[test]
fn skips_a_gate_that_looks_at_no_file_changed_since() {
    let _serial = serial();
    let t = since_turn();
    t.gates(&[says_gate()]);
    commit_all(&t.repo, "gates");
    let checked = all(&t, Some("HEAD"));
    assert!(checked.outcomes.is_empty(), "outcomes: {:?}", checked.outcomes);
    assert_eq!(checked.skipped, strings(&["says"]));
}

// "does not judge a compared gate, which has no report as of that commit, and names it"
#[test]
fn does_not_judge_a_compared_gate_which_has_no_report_as_of_that_commit_and_names_it() {
    let _serial = serial();
    let t = since_turn();
    write_file(&t.repo, "tools/old.mjs", r#"console.log("old problem"); process.exit(1)"#);
    t.gates(&[
        says_gate(),
        json!({ "name": "dead", "severity": "error", "files": "\\.ts$", "run": ["tools/old.mjs"], "compare": "turn-start" }),
    ]);
    commit_all(&t.repo, "gates");
    t.write(&["written.ts"]);
    let checked = all(&t, Some("HEAD"));
    assert_eq!(names(&checked), vec!["says"]);
    assert_eq!(checked.skipped, strings(&[]));
    assert_eq!(checked.not_judged, strings(&["dead"]));
    assert!(
        matches(
            note(&checked),
            r"^dead not judged: a compared gate has no report as of the commit given to --since$",
            "m"
        ),
        "note: {}",
        note(&checked)
    );
}

// "skips a compared gate that looks at no file changed since, as any gate"
#[test]
fn skips_a_compared_gate_that_looks_at_no_file_changed_since_as_any_gate() {
    let _serial = serial();
    let t = since_turn();
    t.gates(&[json!({ "name": "dead", "severity": "error", "files": "\\.ts$", "run": ["tools/says.mjs"], "compare": "turn-start" })]);
    commit_all(&t.repo, "gates");
    let checked = all(&t, Some("HEAD"));
    assert_eq!(checked.skipped, strings(&["dead"]));
    // No gate left unjudged is undefined in TypeScript, an empty list here.
    assert_eq!(checked.not_judged, strings(&[]));
    assert_eq!(checked.note, None);
}

// "refuses a commit git does not know"
#[test]
fn refuses_a_commit_git_does_not_know() {
    let _serial = serial();
    let t = since_turn();
    let refused = check_all(&t.repo, Some("no-such-branch")).err().expect("no-such-branch is refused");
    assert!(matches(&refused, r"no-such-branch is not a commit of this repo", ""), "error: {refused}");
    let refused = check_all(&t.repo, Some("--all")).err().expect("--all is refused");
    assert!(matches(&refused, r"--all is not a commit of this repo", ""), "error: {refused}");
}

// describe: the reports a check leaves for the next turn

fn report_left(changed: &str, kept: bool) {
    let t = turn();
    write_file(&t.repo, "tool.mjs", r#"console.log("fine")"#);
    t.gates(&[json!({ "name": "dead", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs"], "compare": "turn-start" })]);
    start(&t);
    if !changed.is_empty() {
        write_file(&t.repo, changed, "{}");
    }
    check(&t);
    assert_eq!(cached_now(&t.repo), if kept { Some("fine".to_string()) } else { None });
}

// "a turn that changed nothing keeps the start report"
#[test]
fn a_turn_that_changed_nothing_keeps_the_start_report() {
    let _serial = serial();
    report_left("", true);
}

// "a whole-project run keeps its report"
#[test]
fn a_whole_project_run_keeps_its_report() {
    let _serial = serial();
    report_left("a.ts", true);
}

// "a gate that did not run keeps none"
#[test]
fn a_gate_that_did_not_run_keeps_none() {
    let _serial = serial();
    report_left("tsconfig.json", false);
}

// describe: a prompt whose hook is stopped before the reports of its turn start are ready

// "has already started its turn: the send-backs of the turn before are gone"
#[test]
fn has_already_started_its_turn_the_send_backs_of_the_turn_before_are_gone() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "tool.mjs", r#"setTimeout(() => console.log("old"), 300)"#);
    t.gates(&[json!({ "name": "dead", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs"], "compare": "turn-start" })]);
    start(&t);
    check(&t);
    let checked = state(&t);
    assert!(checked.is_some());
    let checked = checked.expect("a turn");
    let sent_back = SendBacks { count: 2.0, waivers: Vec::new(), reports: Vec::new() };
    write_turn(&t.session, &t.repo, &TurnState { send_backs: Some(sent_back), ..checked }).expect("the turn is written");
    write_file(&t.repo, "a.ts", "1");
    // The TypeScript test reads the turn while the start still waits for its reports. Here the start runs on a thread
    // of its own, and the turn is read as soon as it is written, which has to be before the start is over.
    let over = Arc::new(AtomicBool::new(false));
    let (session, repo, done) = (t.session.clone(), t.repo.clone(), over.clone());
    let starting = std::thread::spawn(move || {
        let started = start_turn(&session, &repo);
        done.store(true, Ordering::SeqCst);
        started
    });
    let (started, was_over) = loop {
        let was_over = over.load(Ordering::SeqCst);
        let started = state(&t);
        if was_over || started.as_ref().is_some_and(|turn| !turn.checked) {
            break (started, was_over);
        }
        sleep(5);
    };
    assert!(!was_over, "the turn was not started before its reports were ready");
    assert_eq!(started.as_ref().map(|turn| turn.checked), Some(false));
    assert!(started.as_ref().is_some_and(|turn| turn.send_backs.is_none()), "send-backs: {started:?}");
    starting.join().expect("the start ends").expect("the turn starts");
}

// describe: a report out of time as the turn started

// "is no report: the turn says it has none to compare with, where its lines would all be new"
#[test]
fn is_no_report_the_turn_says_it_has_none_to_compare_with_where_its_lines_would_all_be_new() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "tool.mjs", r#"setTimeout(() => console.log("old"), 3000)"#);
    t.gates(&[json!({
        "name": "dead",
        "severity": "error",
        "files": "\\.ts$",
        "run": ["tool.mjs"],
        "compare": "turn-start",
        "timeoutSeconds": 1,
    })]);
    start(&t);
    assert_eq!(state(&t).map(|turn| turn.baselines), Some(Vec::new()));
}

// describe: a report that broke as the turn started

// "serves that turn, but is never kept for the next one"
#[test]
fn serves_that_turn_but_is_never_kept_for_the_next_one() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "tool.mjs", r#"console.log("boom"); process.exit(2)"#);
    t.gates(&[json!({ "name": "dead", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs"], "compare": "turn-start" })]);
    start(&t);
    assert_eq!(state(&t).map(|turn| turn.baselines), Some(vec![("dead".to_string(), "boom".to_string())]));
    assert_eq!(cached_now(&t.repo), None);
}

// describe: a report that broke as the turn started, after a turn that changed nothing

// "is still not kept: the next turn runs the command again"
#[test]
fn is_still_not_kept_the_next_turn_runs_the_command_again() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "tool.mjs", r#"console.log("boom"); process.exit(2)"#);
    t.gates(&[json!({ "name": "dead", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs"], "compare": "turn-start" })]);
    start(&t);
    check(&t);
    assert_eq!(cached_now(&t.repo), None);
}

// describe: a compared gate whose command breaks

// "fails every turn it breaks in, whether it broke as the turn started or since: neither is excused"
#[test]
fn fails_every_turn_it_breaks_in_whether_it_broke_as_the_turn_started_or_since_neither_is_excused() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "tool.mjs", r#"console.log("boom"); process.exit(2)"#);
    t.gates(&[json!({ "name": "dead", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs"], "compare": "turn-start" })]);
    for file in ["a.ts", "b.ts"] {
        start(&t);
        write_file(&t.repo, file, "1");
        let checked = check(&t);
        let outcome = checked.outcomes.first();
        // A gate that is not out of time says undefined in TypeScript, false here.
        assert_eq!(
            outcome.map(|outcome| (outcome.ok, outcome.broken, outcome.timed_out)),
            Some((false, true, false)),
            "{file}"
        );
    }
}

// describe: a compared gate the agent leaves failing

// "fails the next turn too: what a turn added stays new until it is fixed"
#[test]
fn fails_the_next_turn_too_what_a_turn_added_stays_new_until_it_is_fixed() {
    let _serial = serial();
    let t = turn();
    write_file(
        &t.repo,
        "tool.mjs",
        r#"import { existsSync } from "node:fs"; console.log("fine"); if (existsSync("a.ts")) console.log("unused a");"#,
    );
    t.gates(&[json!({ "name": "dead", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs"], "compare": "turn-start" })]);
    start(&t);
    write_file(&t.repo, "a.ts", "1");
    assert_eq!(first_output(&check(&t)), Some("unused a"));
    start(&t);
    write_file(&t.repo, "b.ts", "1");
    assert_eq!(first_output(&check(&t)), Some("unused a"));
}

// describe: a file the turn deleted

const PRINT: &str = r#"console.log(process.argv.slice(2).join(" ") || "no file")"#;

fn whole() -> Value {
    json!({ "name": "whole", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs"] })
}

fn named() -> Value {
    json!({ "name": "named", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs", "{files}"] })
}

// "runs the gates that look at it, and is never named in {files}"
#[test]
fn runs_the_gates_that_look_at_it_and_is_never_named_in_files() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "tool.mjs", PRINT);
    write_file(&t.repo, "a.ts", "1");
    write_file(&t.repo, "b.ts", "1");
    t.gates(&[whole(), named()]);
    start(&t);
    remove(&join(&t.repo, "a.ts"));
    write_file(&t.repo, "b.ts", "2");
    let checked = check(&t);
    assert_eq!(checked.changed, strings(&["a.ts", "b.ts"]));
    assert_eq!(
        checked.outcomes.iter().map(|outcome| (outcome.name.as_str(), outcome.output.as_str())).collect::<Vec<_>>(),
        vec![("whole", "no file"), ("named", "b.ts")],
    );
}

// "skips a gate that would have nothing but deleted files to look at"
#[test]
fn skips_a_gate_that_would_have_nothing_but_deleted_files_to_look_at() {
    let _serial = serial();
    let t = turn();
    write_file(&t.repo, "tool.mjs", PRINT);
    write_file(&t.repo, "a.ts", "1");
    t.gates(&[whole(), named()]);
    start(&t);
    remove(&join(&t.repo, "a.ts"));
    let checked = check(&t);
    assert_eq!(names(&checked), vec!["whole"]);
    assert_eq!(checked.skipped, strings(&["named"]));
}

// describe: a gate that runs in each project

// Says the folder it runs in and the files it is given, and fails in a folder that holds bad.ts.
const EACH_TOOL: &str = r#"import { existsSync } from "node:fs";
import { basename } from "node:path";
console.log(`${basename(process.cwd())}: ${process.argv.slice(2).join(" ")}`);
process.exit(existsSync("bad.ts") ? 1 : 0);"#;

fn each_gate() -> Value {
    json!({
        "name": "each",
        "severity": "error",
        "files": "\\.ts$",
        "each": "project.json",
        "run": ["tools/tool.mjs", "{files}"],
    })
}

fn each_turn() -> Turn {
    let t = turn();
    std::fs::create_dir(join(&t.repo, "tools")).expect("the tools folder");
    write_file(&t.repo, "tools/tool.mjs", EACH_TOOL);
    t.write(&["api/project.json", "api/a.ts", "api/src/b.ts", "jobs/project.json", "jobs/c.ts", "web/project.json"]);
    t.write(&["web/d.ts", "docs/e.ts"]);
    t.gates(&[each_gate()]);
    t
}

fn each_output(checked: &CheckedTurn) -> Option<&str> {
    find(checked, "each").map(|outcome| outcome.output.as_str())
}

// "runs once per project the turn touched, from its folder, with the files of the project relative to it"
#[test]
fn runs_once_per_project_the_turn_touched_from_its_folder_with_the_files_of_the_project_relative_to_it() {
    let _serial = serial();
    let t = each_turn();
    start(&t);
    t.write(&["api/a.ts", "api/src/b.ts", "jobs/c.ts", "docs/e.ts"]);
    let checked = check(&t);
    assert_eq!(find(&checked, "each").map(|outcome| outcome.ok), Some(true));
    assert_eq!(each_output(&checked), Some("api: a.ts src/b.ts\njobs: c.ts"));
}

// "runs nothing for a file with no marker above it, and is then skipped"
#[test]
fn runs_nothing_for_a_file_with_no_marker_above_it_and_is_then_skipped() {
    let _serial = serial();
    let t = each_turn();
    start(&t);
    t.write(&["docs/e.ts"]);
    let checked = check(&t);
    assert!(checked.outcomes.is_empty(), "outcomes: {:?}", checked.outcomes);
    assert_eq!(checked.skipped, strings(&["each"]));
}

// "is red when one project fails, names it, and reports that project alone under its folder"
#[test]
fn is_red_when_one_project_fails_names_it_and_reports_that_project_alone_under_its_folder() {
    let _serial = serial();
    let t = each_turn();
    start(&t);
    t.write(&["api/a.ts", "jobs/bad.ts"]);
    let checked = check(&t);
    assert_eq!(find(&checked, "each").map(|outcome| outcome.ok), Some(false));
    assert_eq!(find(&checked, "each").map(|outcome| outcome.projects.clone()), Some(strings(&["jobs"])));
    assert_eq!(each_output(&checked), Some("in jobs, paths relative to it:\njobs: bad.ts"));
}

// "reports each failed project in a block of its own"
#[test]
fn reports_each_failed_project_in_a_block_of_its_own() {
    let _serial = serial();
    let t = each_turn();
    start(&t);
    t.write(&["api/bad.ts", "jobs/bad.ts", "web/d.ts"]);
    let checked = check(&t);
    assert_eq!(find(&checked, "each").map(|outcome| outcome.projects.clone()), Some(strings(&["api", "jobs"])));
    assert_eq!(
        each_output(&checked),
        Some("in api, paths relative to it:\napi: bad.ts\n\nin jobs, paths relative to it:\njobs: bad.ts"),
    );
}

// "is told as broken when its command breaks in a project"
#[test]
fn is_told_as_broken_when_its_command_breaks_in_a_project() {
    let _serial = serial();
    let t = each_turn();
    t.gates(&[with(&each_gate(), json!({ "brokenExitCodes": [1] }))]);
    start(&t);
    t.write(&["jobs/bad.ts"]);
    assert_eq!(find(&check(&t), "each").map(|outcome| outcome.broken), Some(true));
}

// "names no folder for a project at the root of the repo, and reports as a gate that runs once"
#[test]
fn names_no_folder_for_a_project_at_the_root_of_the_repo_and_reports_as_a_gate_that_runs_once() {
    let _serial = serial();
    let t = each_turn();
    t.write(&["project.json", "bad.ts"]);
    remove(&join(&t.repo, "api/project.json"));
    start(&t);
    t.write(&["api/a.ts", "bad.ts"]);
    let checked = check(&t);
    assert_eq!(find(&checked, "each").map(|outcome| outcome.ok), Some(false));
    // No project named is undefined in TypeScript, an empty list here.
    assert_eq!(find(&checked, "each").map(|outcome| outcome.projects.clone()).unwrap_or_default(), strings(&[]));
    let output = each_output(&checked).unwrap_or("");
    assert!(matches(output, r"^[^\n]+: api\/a\.ts bad\.ts$", ""), "output: {output}");
}

// "skips a project whose files are all deleted, when it is given the files"
#[test]
fn skips_a_project_whose_files_are_all_deleted_when_it_is_given_the_files() {
    let _serial = serial();
    let t = each_turn();
    start(&t);
    remove(&join(&t.repo, "api/a.ts"));
    t.write(&["jobs/c.ts"]);
    assert_eq!(each_output(&check(&t)), Some("jobs: c.ts"));
}

// "runs in the project of a deleted file, when it reads the whole project"
#[test]
fn runs_in_the_project_of_a_deleted_file_when_it_reads_the_whole_project() {
    let _serial = serial();
    let t = each_turn();
    t.gates(&[with(&each_gate(), json!({ "run": ["tools/tool.mjs"] }))]);
    start(&t);
    remove(&join(&t.repo, "api/a.ts"));
    assert_eq!(each_output(&check(&t)), Some("api:"));
}

// "prints a file of the project relative to its folder, and one of another project relative to the root"
#[test]
fn prints_a_file_of_the_project_relative_to_its_folder_and_one_of_another_project_relative_to_the_root() {
    let _serial = serial();
    let t = each_turn();
    let said = format!("{} uses {}", join(&join(&t.repo, "jobs"), "c.ts"), join(&join(&t.repo, "api"), "a.ts"));
    write_file(&t.repo, "tools/tool.mjs", &format!("console.log({}); process.exit(1);", json!(said)));
    start(&t);
    t.write(&["jobs/c.ts"]);
    let checked = check(&t);
    assert_eq!(blocks(find(&checked, "each")), Some(vec![("jobs".to_string(), "c.ts uses api/a.ts".to_string())]));
}

// "runs in every project of the repo on a check of the whole repo"
#[test]
fn runs_in_every_project_of_the_repo_on_a_check_of_the_whole_repo() {
    let _serial = serial();
    let t = each_turn();
    let checked = all(&t, None);
    assert_eq!(each_output(&checked), Some("api: a.ts src/b.ts\njobs: c.ts\nweb: d.ts"));
}

// describe: a gate whose tool this machine does not have

fn missing() -> Value {
    json!({ "name": "lint", "severity": "error", "files": "\\.ts$", "run": ["no-such-tool", "{files}"] })
}

fn present() -> Value {
    json!({ "name": "true", "severity": "error", "files": "\\.ts$", "run": ["true"] })
}

// "is named as the turn starts, with why"
#[test]
fn is_named_as_the_turn_starts_with_why() {
    let _serial = serial();
    let t = turn();
    t.gates(&[missing(), present()]);
    assert_eq!(start(&t), vec![format!("lint: no-such-tool is not installed: {NOT_INSTALLED}")]);
}

// "never runs nor fails the turn, and the check names it when the turn concerned it"
#[test]
fn never_runs_nor_fails_the_turn_and_the_check_names_it_when_the_turn_concerned_it() {
    let _serial = serial();
    let t = turn();
    t.gates(&[missing(), present()]);
    start(&t);
    write_file(&t.repo, "a.ts", "1");
    let checked = check(&t);
    assert_eq!(
        checked.outcomes.iter().map(|outcome| (outcome.name.as_str(), outcome.ok)).collect::<Vec<_>>(),
        vec![("true", true)],
    );
    assert!(matches(note(&checked), r"^lint not run: no-such-tool is not installed", "m"), "note: {}", note(&checked));
}

// "is not named when the turn did not concern it"
#[test]
fn is_not_named_when_the_turn_did_not_concern_it() {
    let _serial = serial();
    let t = turn();
    t.gates(&[missing(), present()]);
    start(&t);
    write_file(&t.repo, "a.md", "1");
    assert_eq!(check(&t).note, None);
}

// describe: a gate that runs in each project, with a tool of node_modules

fn modules_gate() -> Value {
    json!({ "name": "each", "severity": "error", "files": "\\.ts$", "each": "project.json", "run": ["say-where"] })
}

/// Installs the tool in the node_modules of a folder: it says the folder it comes from.
fn install(repo: &str, dir: &str) {
    use std::os::unix::fs::PermissionsExt;
    let bin = join(&join(&join(repo, dir), "node_modules"), ".bin");
    std::fs::create_dir_all(&bin).expect("the bin folder");
    let tool = join(&bin, "say-where");
    std::fs::write(&tool, format!("#!/bin/sh\necho \"from {dir}\"\n")).expect("the tool");
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).expect("the tool runs");
}

fn modules_turn() -> Turn {
    let t = turn();
    write_file(&t.repo, ".gitignore", "node_modules\n");
    t.write(&["api/project.json", "api/a.ts", "jobs/project.json", "jobs/c.ts"]);
    t.gates(&[modules_gate()]);
    t
}

fn each_ran(t: &Turn) -> Option<Outcome> {
    find(&check(t), "each").cloned()
}

// "finds it in the project alone"
#[test]
fn finds_it_in_the_project_alone() {
    let _serial = serial();
    let t = modules_turn();
    install(&t.repo, "api");
    start(&t);
    t.write(&["api/a.ts"]);
    let ran = each_ran(&t);
    assert_eq!(ran.as_ref().map(|ran| (ran.ok, ran.output.as_str())), Some((true, "from api")));
}

// "finds it at the root of the repo alone"
#[test]
fn finds_it_at_the_root_of_the_repo_alone() {
    let _serial = serial();
    let t = modules_turn();
    install(&t.repo, ".");
    start(&t);
    t.write(&["api/a.ts"]);
    let ran = each_ran(&t);
    assert_eq!(ran.as_ref().map(|ran| (ran.ok, ran.output.as_str())), Some((true, "from .")));
}

// "takes the one of the project when the root has it too"
#[test]
fn takes_the_one_of_the_project_when_the_root_has_it_too() {
    let _serial = serial();
    let t = modules_turn();
    install(&t.repo, ".");
    install(&t.repo, "api");
    start(&t);
    t.write(&["api/a.ts", "jobs/c.ts"]);
    assert_eq!(each_ran(&t).map(|ran| ran.output), Some("from api\nfrom .".to_string()));
}

// "gives its tools the node_modules/.bin of the project, then the one of the root, first on the PATH"
#[test]
fn gives_its_tools_the_node_modules_bin_of_the_project_then_the_one_of_the_root_first_on_the_path() {
    let _serial = serial();
    let t = modules_turn();
    t.write(&["tools/path.mjs"]);
    let says = [
        r#"import { basename, delimiter, dirname } from "node:path";"#,
        "const [project, root] = process.env.PATH.split(delimiter);",
        // The folder that holds each node_modules/.bin.
        "console.log(...[project, root].map((bin) => basename(dirname(dirname(bin)))));",
    ]
    .join("\n");
    write_file(&t.repo, "tools/path.mjs", &says);
    t.gates(&[with(&modules_gate(), json!({ "run": ["tools/path.mjs"] }))]);
    start(&t);
    t.write(&["api/a.ts"]);
    let name = std::path::Path::new(&t.repo).file_name().expect("a name").to_string_lossy().into_owned();
    assert_eq!(each_ran(&t).map(|ran| ran.output), Some(format!("api {name}")));
}

// "runs the command of a package of the node_modules of the project"
#[test]
fn runs_the_command_of_a_package_of_the_node_modules_of_the_project() {
    let _serial = serial();
    let t = modules_turn();
    let dir = join(&join(&join(&t.repo, "api"), "node_modules"), "say-so");
    std::fs::create_dir_all(&dir).expect("the package folder");
    std::fs::write(join(&dir, "package.json"), json!({ "bin": "say.mjs" }).to_string()).expect("the manifest");
    std::fs::write(join(&dir, "say.mjs"), r#"console.log("the package of api")"#).expect("the command");
    t.gates(&[with(&modules_gate(), json!({ "run": ["say-so"] }))]);
    start(&t);
    t.write(&["api/a.ts"]);
    assert_eq!(each_ran(&t).map(|ran| ran.output), Some("the package of api".to_string()));
}

// "is off, and named as the turn starts, when neither a project nor the root has it"
#[test]
fn is_off_and_named_as_the_turn_starts_when_neither_a_project_nor_the_root_has_it() {
    let _serial = serial();
    let t = modules_turn();
    assert_eq!(start(&t), vec![format!("each: say-where is not installed: {NOT_INSTALLED}")]);
    t.write(&["api/a.ts"]);
    let checked = check(&t);
    assert!(checked.outcomes.is_empty(), "outcomes: {:?}", checked.outcomes);
    assert!(matches(note(&checked), r"^each not run: say-where is not installed", "m"), "note: {}", note(&checked));
}

// "is not named as the turn starts when a project has it, and the root does not"
#[test]
fn is_not_named_as_the_turn_starts_when_a_project_has_it_and_the_root_does_not() {
    let _serial = serial();
    let t = modules_turn();
    install(&t.repo, "jobs");
    assert_eq!(start(&t), Vec::<String>::new());
}

// "runs in the project that has it, and is broken in the one that does not, named with why"
#[test]
fn runs_in_the_project_that_has_it_and_is_broken_in_the_one_that_does_not_named_with_why() {
    let _serial = serial();
    let t = modules_turn();
    install(&t.repo, "api");
    start(&t);
    t.write(&["api/a.ts", "jobs/c.ts"]);
    let ran = each_ran(&t);
    assert_eq!(ran.as_ref().map(|ran| ran.ok), Some(false));
    assert_eq!(ran.as_ref().map(|ran| ran.broken), Some(true));
    assert_eq!(ran.as_ref().map(|ran| ran.projects.clone()), Some(strings(&["jobs"])));
    assert_eq!(
        blocks(ran.as_ref()),
        Some(vec![("jobs".to_string(), format!("say-where is not installed: {NOT_INSTALLED}"))]),
    );
}

// describe: a gate with a problem of its own

// "is left out and named, while the other gates of the file still run"
#[test]
fn is_left_out_and_named_while_the_other_gates_of_the_file_still_run() {
    let _serial = serial();
    let t = turn();
    t.gates(&[
        json!({ "name": "broken", "severity": "error", "files": "\\.ts$", "run": ["true"], "extra": 1 }),
        json!({ "name": "fine", "severity": "error", "files": "\\.ts$", "run": ["true"] }),
    ]);
    start(&t);
    write_file(&t.repo, "a.ts", "1");
    let checked = check(&t);
    assert_eq!(names(&checked), vec!["fine"]);
    assert!(
        matches(note(&checked), r"^broken not run, its entry is wrong: unknown field extra$", "m"),
        "note: {}",
        note(&checked)
    );
}

// describe: a gate given the folders the turn touched

// Says the folder it runs in and the arguments it is given.
const DIRS_TOOL: &str = r#"import { basename } from "node:path";
console.log(`${basename(process.cwd())}: ${process.argv.slice(2).join(" ")}`);"#;

fn dirs_gate() -> Value {
    json!({ "name": "dirs", "severity": "error", "files": "\\.ts$", "run": ["tools/tool.mjs", "--in", "{dirs}"] })
}

fn in_each() -> Value {
    with(&dirs_gate(), json!({ "each": "project.json" }))
}

/// What the dirs gate said, without the folder each line starts with: nothing when it did not run.
fn dirs_said(checked: &CheckedTurn) -> Option<String> {
    let pattern = deterministic_gates::js::regex_flags(r"^[^:]*: ", "gm").expect("a valid pattern");
    find(checked, "dirs").map(|outcome| deterministic_gates::js::remove_all(&pattern, &outcome.output))
}

fn dirs_turn() -> Turn {
    let t = turn();
    std::fs::create_dir(join(&t.repo, "tools")).expect("the tools folder");
    write_file(&t.repo, "tools/tool.mjs", DIRS_TOOL);
    t.write(&["api/project.json", "api/a.ts", "api/src/b.ts", "api/src/c.ts", "api/src/deep/d.ts", "api/notes.md"]);
    t.write(&["jobs/project.json", "jobs/lib/e.ts", "top.ts"]);
    t.gates(&[dirs_gate()]);
    t
}

// "is given each folder once, sorted, from the root of the repo"
#[test]
fn is_given_each_folder_once_sorted_from_the_root_of_the_repo() {
    let _serial = serial();
    let t = dirs_turn();
    start(&t);
    t.write(&["jobs/lib/e.ts", "api/src/c.ts", "api/src/b.ts", "api/a.ts"]);
    assert_eq!(dirs_said(&check(&t)).as_deref(), Some("--in ./api ./api/src ./jobs/lib"));
}

// "is given a dot for the folder it runs in, and a folder inside another next to it"
#[test]
fn is_given_a_dot_for_the_folder_it_runs_in_and_a_folder_inside_another_next_to_it() {
    let _serial = serial();
    let t = dirs_turn();
    start(&t);
    t.write(&["top.ts", "api/src/b.ts", "api/src/deep/d.ts"]);
    assert_eq!(dirs_said(&check(&t)).as_deref(), Some("--in . ./api/src ./api/src/deep"));
}

// "is given only the folders of the files it looks at"
#[test]
fn is_given_only_the_folders_of_the_files_it_looks_at() {
    let _serial = serial();
    let t = dirs_turn();
    start(&t);
    t.write(&["api/notes.md", "jobs/lib/e.ts"]);
    assert_eq!(dirs_said(&check(&t)).as_deref(), Some("--in ./jobs/lib"));
}

// "is given, in each project, the folders relative to that project"
#[test]
fn is_given_in_each_project_the_folders_relative_to_that_project() {
    let _serial = serial();
    let t = dirs_turn();
    t.gates(&[in_each()]);
    start(&t);
    t.write(&["api/a.ts", "api/src/b.ts", "jobs/lib/e.ts", "top.ts"]);
    assert_eq!(dirs_said(&check(&t)).as_deref(), Some("--in . ./src\n--in ./lib"));
}

// "is given the folder a file was deleted from, as long as the folder is there"
#[test]
fn is_given_the_folder_a_file_was_deleted_from_as_long_as_the_folder_is_there() {
    let _serial = serial();
    let t = dirs_turn();
    start(&t);
    remove(&join(&t.repo, "api/src/b.ts"));
    assert_eq!(dirs_said(&check(&t)).as_deref(), Some("--in ./api/src"));
}

// "is not given a folder that is gone"
#[test]
fn is_not_given_a_folder_that_is_gone() {
    let _serial = serial();
    let t = dirs_turn();
    start(&t);
    remove(&join(&t.repo, "jobs/lib"));
    t.write(&["api/a.ts"]);
    assert_eq!(dirs_said(&check(&t)).as_deref(), Some("--in ./api"));
}

// "does not run when no folder is left"
#[test]
fn does_not_run_when_no_folder_is_left() {
    let _serial = serial();
    let t = dirs_turn();
    start(&t);
    remove(&join(&t.repo, "jobs/lib"));
    let checked = check(&t);
    assert!(checked.outcomes.is_empty(), "outcomes: {:?}", checked.outcomes);
    assert_eq!(checked.skipped, strings(&["dirs"]));
}

// "leaves out a project with no folder left, and does not run when no project is"
#[test]
fn leaves_out_a_project_with_no_folder_left_and_does_not_run_when_no_project_is() {
    let _serial = serial();
    let t = dirs_turn();
    t.gates(&[in_each()]);
    start(&t);
    remove(&join(&t.repo, "jobs/lib"));
    assert_eq!(check(&t).skipped, strings(&["dirs"]));
    t.write(&["api/a.ts"]);
    assert_eq!(dirs_said(&check(&t)).as_deref(), Some("--in ."));
}

// "is given the files and the folders when it asks for both"
#[test]
fn is_given_the_files_and_the_folders_when_it_asks_for_both() {
    let _serial = serial();
    let t = dirs_turn();
    t.gates(&[with(&dirs_gate(), json!({ "run": ["tools/tool.mjs", "{files}", "--in", "{dirs}"] }))]);
    start(&t);
    t.write(&["api/a.ts", "api/src/b.ts"]);
    assert_eq!(dirs_said(&check(&t)).as_deref(), Some("api/a.ts api/src/b.ts --in ./api ./api/src"));
}

// "does not run with no file left for {files}, whatever folders are left"
#[test]
fn does_not_run_with_no_file_left_for_files_whatever_folders_are_left() {
    let _serial = serial();
    let t = dirs_turn();
    t.gates(&[with(&dirs_gate(), json!({ "run": ["tools/tool.mjs", "{files}", "--in", "{dirs}"] }))]);
    start(&t);
    remove(&join(&t.repo, "api/src/b.ts"));
    assert_eq!(check(&t).skipped, strings(&["dirs"]));
}

// "is given every folder that holds a file it looks at, by the whole check"
#[test]
fn is_given_every_folder_that_holds_a_file_it_looks_at_by_the_whole_check() {
    let _serial = serial();
    let t = dirs_turn();
    assert_eq!(dirs_said(&all(&t, None)).as_deref(), Some("--in . ./api ./api/src ./api/src/deep ./jobs/lib"));
}

// "keeps the token as it is inside a longer argument"
#[test]
fn keeps_the_token_as_it_is_inside_a_longer_argument() {
    let _serial = serial();
    let t = dirs_turn();
    t.gates(&[with(&dirs_gate(), json!({ "run": ["tools/tool.mjs", "{dirs}/..."] }))]);
    start(&t);
    t.write(&["api/a.ts"]);
    assert_eq!(dirs_said(&check(&t)).as_deref(), Some("{dirs}/..."));
}
