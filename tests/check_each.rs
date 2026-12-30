// The check of a turn: a gate that runs in each project the turn touched.
mod common;
use common::check::*;
use common::*;

use deterministic_gates::check::CheckedTurn;
use deterministic_gates::outcome::Outcome;
use serde_json::{Value, json};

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
    let t = turn_in_memory();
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
    let t = turn_in_memory();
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
