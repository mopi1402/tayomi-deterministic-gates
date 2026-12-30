// The check of a turn: a gate given the folders the turn touched.
mod common;
use common::check::*;
use common::*;

use deterministic_gates::check::CheckedTurn;
use serde_json::{Value, json};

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
    let t = turn_in_memory();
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
