// The check of a turn: which gates run, on which files, and what each says.
mod common;
use common::check::*;
use common::*;

use deterministic_gates::check::check_all;
use deterministic_gates::config::GatesFiles;
use deterministic_gates::turn_state::{TurnState, write_turn};
use serde_json::{Value, json};

// describe: a turn the owner interrupts

// "is checked with the next turn: the next one starts where it did"
#[test]
fn is_checked_with_the_next_turn_the_next_one_starts_where_it_did() {
    let _serial = serial();
    let t = turn_in_memory();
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
    let t = turn_in_memory();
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
    let t = turn_in_memory();
    let checked = check(&t);
    assert!(matches(note(&checked), r"no turn start recorded", ""), "note: {}", note(&checked));
    assert_eq!(state(&t).map(|turn| turn.checked), Some(true));
}

// "says which compared gates had no report to compare with, instead of a silent green"
#[test]
fn says_which_compared_gates_had_no_report_to_compare_with_instead_of_a_silent_green() {
    let _serial = serial();
    let t = compared(r#"console.log("old problem")"#);
    write_file(&t.repo, "a.ts", "1");
    let checked = check(&t);
    assert!(
        matches(note(&checked), r"dead not compared: no report from the turn start", ""),
        "note: {}",
        note(&checked)
    );
    assert_eq!(find(&checked, "dead").map(|outcome| (outcome.ok, outcome.not_compared)), Some((true, true)));
}

// describe: the gates a turn is checked with

// "are the ones it started with, even when the turn weakens .gates.json, and the check says so"
#[test]
fn are_the_ones_it_started_with_even_when_the_turn_weakens_gates_json_and_the_check_says_so() {
    let _serial = serial();
    let t = turn_in_memory();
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
    let t = turn_in_memory();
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
    let t = turn_in_memory();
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
    let t = turn_in_memory();
    write_file(&t.repo, "tool.mjs", "console.log(process.argv.slice(2).join(' ')); process.exit(1)");
    t.gates(&[json!({ "name": "list", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs", "{files}"] })]);
    write_file(&t.repo, "committed.ts", "1");
    t.commit_all("old");
    start(&t);
    write_file(&t.repo, "new.ts", "1");
    let checked = all(&t, None);
    assert_eq!(find(&checked, "list").map(|outcome| outcome.output.as_str()), Some("committed.ts new.ts"));
}

// "counts every line of a compared gate, not only the ones a turn added"
#[test]
fn counts_every_line_of_a_compared_gate_not_only_the_ones_a_turn_added() {
    let _serial = serial();
    let t = compared(r#"console.log("old problem")"#);
    write_file(&t.repo, "a.ts", "1");
    let checked = all(&t, None);
    assert_eq!(
        checked
            .outcomes
            .iter()
            .map(|outcome| (outcome.name.as_str(), outcome.ok, outcome.output.as_str()))
            .collect::<Vec<_>>(),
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
    let t = turn_in_memory();
    std::fs::create_dir(join(&t.repo, "tools")).expect("the tools folder");
    write_file(&t.repo, "tools/says.mjs", SAYS);
    t.write(&["old.ts", "gone.ts", "api/project.json", "api/a.ts", "jobs/project.json", "jobs/c.ts"]);
    t.commit_all("base");
    t
}

// "gives a gate that commit as the turn, and the files that differ from it, committed since or not"
#[test]
fn gives_a_gate_that_commit_as_the_turn_and_the_files_that_differ_from_it_committed_since_or_not() {
    let _serial = serial();
    let t = since_turn();
    t.gates(&[says_gate()]);
    let base = t.git().branch_tips(&t.repo).0.expect("a commit HEAD is on");
    t.write(&["committed.ts"]);
    remove(&join(&t.repo, "gone.ts"));
    t.commit_all("more");
    t.write(&["written.ts"]);
    let checked = all(&t, Some(&base));
    assert_eq!(checked.changed, strings(&[".gates.json", "committed.ts", "gone.ts", "written.ts"]));
    assert_eq!(first_output(&checked), Some(format!("{base} committed.ts written.ts").as_str()));
}

// "runs a gate in each project that changed since, and in no other"
#[test]
fn runs_a_gate_in_each_project_that_changed_since_and_in_no_other() {
    let _serial = serial();
    let t = since_turn();
    t.gates(&[with(&says_gate(), json!({ "each": "project.json", "run": ["tools/says.mjs", "{files}"] }))]);
    t.commit_all("gates");
    t.write(&["api/a.ts"]);
    assert_eq!(first_output(&all(&t, Some("HEAD"))), Some("a.ts"));
}

// "skips a gate that looks at no file changed since"
#[test]
fn skips_a_gate_that_looks_at_no_file_changed_since() {
    let _serial = serial();
    let t = since_turn();
    t.gates(&[says_gate()]);
    t.commit_all("gates");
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
    t.commit_all("gates");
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
    t.commit_all("gates");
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
    let refused = check_all(t.git(), &t.repo, Some("no-such-branch")).err().expect("no-such-branch is refused");
    assert!(matches(&refused, r"no-such-branch is not a commit of this repo", ""), "error: {refused}");
    let refused = check_all(t.git(), &t.repo, Some("--all")).err().expect("--all is refused");
    assert!(matches(&refused, r"--all is not a commit of this repo", ""), "error: {refused}");
}

// describe: a file the turn deleted

const PRINT: &str = r#"console.log(process.argv.slice(2).join(" ") || "no file")"#;

// "runs the gates that look at it, and is never named in {files}"
#[test]
fn runs_the_gates_that_look_at_it_and_is_never_named_in_files() {
    let _serial = serial();
    let t = turn_in_memory();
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
    let t = turn_in_memory();
    write_file(&t.repo, "tool.mjs", PRINT);
    write_file(&t.repo, "a.ts", "1");
    t.gates(&[whole(), named()]);
    start(&t);
    remove(&join(&t.repo, "a.ts"));
    let checked = check(&t);
    assert_eq!(names(&checked), vec!["whole"]);
    assert_eq!(checked.skipped, strings(&["named"]));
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
    let t = turn_in_memory();
    t.gates(&[missing(), present()]);
    assert_eq!(start(&t), vec![format!("lint: no-such-tool is not installed: {NOT_INSTALLED}")]);
}

// "never runs nor fails the turn, and the check names it when the turn concerned it"
#[test]
fn never_runs_nor_fails_the_turn_and_the_check_names_it_when_the_turn_concerned_it() {
    let _serial = serial();
    let t = turn_in_memory();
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
    let t = turn_in_memory();
    t.gates(&[missing(), present()]);
    start(&t);
    write_file(&t.repo, "a.md", "1");
    assert_eq!(check(&t).note, None);
}

// describe: a gate with a problem of its own

// "is left out and named, while the other gates of the file still run"
#[test]
fn is_left_out_and_named_while_the_other_gates_of_the_file_still_run() {
    let _serial = serial();
    let t = turn_in_memory();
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
