// The run of one gate: its command, its files, its report.
mod common;
use common::*;

use deterministic_gates::command::{Command, command_of, missing_tool};
use deterministic_gates::compare::new_lines;
use deterministic_gates::config::Gate;
use deterministic_gates::outcome::failed;
use deterministic_gates::run::{arguments_of, check, files_of, whole_project};
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::process::Stdio;
use std::sync::OnceLock;

fn lint() -> Gate {
    gate_of("lint", "\\.tsx?$", &["eslint", "--max-warnings", "0", "{files}"], false, 60.0)
}

// The lint gate with another command.
fn lint_running(run: &[&str]) -> Gate {
    Gate { run: strings(run), ..lint() }
}

fn compared() -> Gate {
    gate_of("dead", "", &["tool.mjs"], true, 5.0)
}

// The folder each test runs in, made before it and removed after it.
struct Root {
    path: String,
}

fn root() -> Root {
    Root { path: temp_dir("gates-run-") }
}

impl Root {
    fn tool(&self, code: &str) {
        write_file(&self.path, "tool.mjs", code);
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        remove(&self.path);
    }
}

fn alive(pid: i32) -> bool {
    unsafe { libc::kill(pid, 0) == 0 }
}

// Whether the process is gone within that many milliseconds.
fn gone_within(pid: i32, ms: u64) -> bool {
    let mut waited = 0;
    while waited < ms && alive(pid) {
        sleep(50);
        waited += 50;
    }
    !alive(pid)
}

fn pick(command: Command) -> Vec<String> {
    let mut picked = vec![command.file];
    picked.extend(command.args);
    picked
}

// The Node of this machine, by its path, as process.execPath says it.
fn exec_path() -> String {
    static NODE: OnceLock<String> = OnceLock::new();
    NODE.get_or_init(|| {
        let ran = std::process::Command::new("node")
            .args(["-p", "process.execPath"])
            .stdin(Stdio::null())
            .output()
            .expect("node runs");
        String::from_utf8_lossy(&ran.stdout).trim().to_string()
    })
    .clone()
}

fn no_project() -> Vec<String> {
    Vec::new()
}

// "keeps the changed files the gate looks at"
#[test]
fn keeps_the_changed_files_the_gate_looks_at() {
    let _serial = serial();
    assert_eq!(files_of(&lint(), &strings(&["README.md", "src/a.ts", "src/b.tsx"])), ["src/a.ts", "src/b.tsx"]);
}

// "expands {files} into the files and {turn} into the commit"
#[test]
fn expands_files_into_the_files_and_turn_into_the_commit() {
    let _serial = serial();
    assert_eq!(arguments_of(&lint(), &strings(&["a.ts", "b.ts"]), "abc", &[]), ["--max-warnings", "0", "a.ts", "b.ts"]);
    let clones = lint_running(&["jscpd", "--baseline-from-ref", "{turn}"]);
    assert_eq!(arguments_of(&clones, &strings(&["a.ts"]), "abc", &[]), ["--baseline-from-ref", "abc"]);
}

#[test]
fn runs_a_helper_a_gates_file_still_names_under_src_where_the_helpers_were_before() {
    let _serial = serial();
    let root = root();
    let named_now = command_of(&root.path, "{engine}/helpers/new-clones.ts", &root.path).expect("a command");
    let named_before = command_of(&root.path, "{engine}/src/helpers/new-clones.ts", &root.path).expect("a command");
    assert_eq!(pick(named_before), pick(named_now));
    let own = command_of(&root.path, "{engine}/src/helpers/new-suppressions.ts", &root.path).expect("a command");
    assert_eq!(own.args, ["helper", "new-suppressions"]);
}

#[test]
fn runs_the_script_of_the_engine_stripped_of_its_types_where_the_engine_holds_no_other() {
    let _serial = serial();
    let root = root();
    // An engine installed as a package holds its scripts as JavaScript: Node strips no type under node_modules.
    let package = plugin_at(Some("1.0.0"));
    write_file(&package.folder, "helpers/new-clones.js", "");
    write_file(&package.folder, "helpers/tsc.ts", "");
    write_file(&package.folder, "helpers/tsc.js", "");
    let script = |name: &str| command_of(&root.path, name, &root.path).expect("a command").args.concat();
    assert!(script("{engine}/helpers/new-clones.ts").ends_with("/helpers/new-clones.js"));
    assert!(script("{engine}/helpers/tsc.ts").ends_with("/helpers/tsc.ts"));
    assert!(script("{engine}/helpers/new-crap.ts").ends_with("/helpers/new-crap.ts"));
}

// "runs a script of the engine and a script of the repo on Node"
#[test]
fn runs_a_script_of_the_engine_and_a_script_of_the_repo_on_node() {
    let _serial = serial();
    let root = root();
    let engine = command_of(&root.path, "{engine}/helpers/new-clones.ts", &root.path).expect("a command");
    // The engine is a program with no Node under it: it names `node`, for the PATH of the gate to find, when the repo
    // pins none.
    assert_eq!(engine.file, "node");
    let script = engine.args.first().cloned().unwrap_or_default();
    assert!(matches(&script, r"[/\\]helpers[/\\]new-clones\.ts$", ""), "{script}");
    assert!(!script.contains("src"), "{script}");
    assert_eq!(
        pick(command_of(&root.path, "scripts/tool.mjs", &root.path).expect("a command")),
        ["node".to_string(), join(&root.path, "scripts/tool.mjs")]
    );
}

// "runs a Python script of the repo on python3"
#[test]
fn runs_a_python_script_of_the_repo_on_python3() {
    let _serial = serial();
    let root = root();
    assert_eq!(
        pick(command_of(&root.path, "scripts/check.py", &root.path).expect("a command")),
        ["python3".to_string(), join(&root.path, "scripts/check.py")]
    );
}

// "runs the command of a package of node_modules on Node"
#[test]
fn runs_the_command_of_a_package_of_node_modules_on_node() {
    let _serial = serial();
    let root = root();
    let bin = json!({ "tsc": "./bin/tsc", "tsserver": "./bin/tsserver" });
    write_file(&root.path, "node_modules/typescript/package.json", &json!({ "bin": bin }).to_string());
    let tsc = join(&root.path, "node_modules/typescript/bin/tsc");
    assert_eq!(pick(command_of(&root.path, "typescript", &root.path).expect("a command")), ["node".to_string(), tsc]);
}

// "runs any other name from the PATH, a path from the repo, and an absolute path as it is"
#[test]
fn runs_any_other_name_from_the_path_a_path_from_the_repo_and_an_absolute_path_as_it_is() {
    let _serial = serial();
    let root = root();
    assert_eq!(pick(command_of(&root.path, "gofmt", &root.path).expect("a command")), ["gofmt"]);
    assert_eq!(
        pick(command_of(&root.path, ".venv/bin/ruff", &root.path).expect("a command")),
        [join(&root.path, ".venv/bin/ruff")]
    );
    assert_eq!(pick(command_of(&root.path, "/usr/bin/env", &root.path).expect("a command")), ["/usr/bin/env"]);
}

// "finds a program on the PATH, a package of node_modules, a script of the engine, and Node for a script"
#[test]
fn finds_a_program_on_the_path_a_package_of_node_modules_a_script_of_the_engine_and_node_for_a_script() {
    let _serial = serial();
    let root = root();
    write_file(&root.path, "node_modules/eslint/package.json", &json!({ "bin": "./bin/eslint.js" }).to_string());
    for name in ["git", "eslint", "{engine}/helpers/new-clones.ts", "scripts/tool.mjs"] {
        assert_eq!(missing_tool(&root.path, &lint_running(&[name]), no_project), None, "{name}");
    }
}

// "says why a program is missing from the PATH, or from its path in the repo"
#[test]
fn says_why_a_program_is_missing_from_the_path_or_from_its_path_in_the_repo() {
    let _serial = serial();
    let root = root();
    let missing = |name: &str| missing_tool(&root.path, &lint_running(&[name]), no_project).unwrap_or_default();
    assert!(matches(&missing("no-such-tool"), "no-such-tool is not installed", ""));
    assert!(matches(&missing(".venv/bin/ruff"), r"\.venv\/bin\/ruff does not exist", ""));
}

// "keeps only the lines the turn added, less the ignored ones"
#[test]
fn keeps_only_the_lines_the_turn_added_less_the_ignored_ones() {
    let _serial = serial();
    let before = "Unused exports (1)\nsrc/a.ts: old";
    let after = "Unused exports (2)\nsrc/a.ts: old\nsrc/b.ts: fresh\n";
    assert_eq!(new_lines(before, after, Some("\\(\\d+\\)$"), None, &[]), ["src/b.ts: fresh"]);
}

const KEY: &str = "^[^\\t]*";

// "tells a line by its key when the gate gives one, whatever the rest of it says"
#[test]
fn tells_a_line_by_its_key_when_the_gate_gives_one_whatever_the_rest_of_it_says() {
    let _serial = serial();
    let before = "src/a.ts: TS1 at `x`\tType 'A | B'";
    let after = "src/a.ts: TS1 at `x`\tType 'B | A'\nsrc/a.ts: TS1 at `y`\tType 'C'";
    assert_eq!(new_lines(before, after, None, Some(KEY), &[]), ["src/a.ts: TS1 at `y`\tType 'C'"]);
}

// "keeps as old a line of a new key that says the same as a line of the turn start whose key went"
#[test]
fn keeps_as_old_a_line_of_a_new_key_that_says_the_same_as_a_line_of_the_turn_start_whose_key_went() {
    let _serial = serial();
    let before = "src/a.ts: TS2 at `for (x of a)`\tNot iterable\nsrc/a.ts: TS1 at `z`\tOld";
    let after = [
        "src/b.ts: TS2 at `for (y of b)`\tNot iterable",
        "src/a.ts: TS1 at `z`\tOld",
        "src/c.ts: TS2 at `for (w of c)`\tNot iterable",
    ]
    .join("\n");
    assert_eq!(new_lines(before, &after, None, Some(KEY), &[]), ["src/c.ts: TS2 at `for (w of c)`\tNot iterable"]);
}

// "keeps as old a line of a new key whose place, the first group of the key, lost a line, one for one"
#[test]
fn keeps_as_old_a_line_of_a_new_key_whose_place_the_first_group_of_the_key_lost_a_line_one_for_one() {
    let _serial = serial();
    const PLACE: &str = "^(.+?: TS\\d+) at [^\\t]*";
    let before = "src/a.ts: TS1 at `let x = a;`\tType '{ a: 1; b: 2; }'\nsrc/b.ts: TS2 at `for (v of b)`\tNot iterable";
    let after = [
        "src/a.ts: TS1 at `let y = a;`\tType '{ b: 2; a: 1; }'",
        "src/a.ts: TS1 at `let z = b;`\tType 'B'",
        "src/a.ts: TS2 at `for (w of a)`\tNot iterable",
        "src/b.ts: TS2 at `for (u of b)`\tNot what it was",
    ]
    .join("\n");
    assert_eq!(
        new_lines(before, &after, None, Some(PLACE), &[]),
        ["src/a.ts: TS1 at `let z = b;`\tType 'B'", "src/b.ts: TS2 at `for (u of b)`\tNot what it was"]
    );
}

// "never keeps as reported elsewhere a line of a file the turn changed, which the file group of the key names"
#[test]
fn never_keeps_as_reported_elsewhere_a_line_of_a_file_the_turn_changed_which_the_file_group_of_the_key_names() {
    let _serial = serial();
    const FILE: &str = "^((?<file>.+?): TS\\d+) at [^\\t]*";
    let before = "src/a.ts: TS1 at `let x = a;`\tMaybe undefined\nsrc/c.ts: TS2 at `for (v of c)`\tNot iterable";
    let after = "src/b.ts: TS1 at `let y = b;`\tMaybe undefined\nsrc/d.ts: TS2 at `for (w of d)`\tNot iterable";
    assert_eq!(
        new_lines(before, after, None, Some(FILE), &strings(&["src/a.ts", "src/b.ts"])),
        ["src/b.ts: TS1 at `let y = b;`\tMaybe undefined"]
    );
}

// "runs a Python script of the repo"
#[test]
fn runs_a_python_script_of_the_repo() {
    let _serial = serial();
    let root = root();
    write_file(&root.path, "check.py", "import sys\nprint(\"bad: \" + sys.argv[1])\nsys.exit(1)\n");
    let python = lint_running(&["check.py", "{files}"]);
    let outcome = check(&root.path, &python, &strings(&["a.py"]), "abc", None, false, &[]);
    assert!(!outcome.ok);
    assert_eq!(outcome.output, "bad: a.py");
}

// "runs a program of the PATH"
#[test]
fn runs_a_program_of_the_path() {
    let _serial = serial();
    let root = root();
    let git = lint_running(&["git", "--version"]);
    let outcome = check(&root.path, &git, &strings(&["a.go"]), "abc", None, false, &[]);
    assert!(outcome.ok);
    assert!(matches(&outcome.output, "^git version", ""), "{}", outcome.output);
}

// "strips the colours a tool prints despite NO_COLOR, and the root from the paths it names"
#[test]
fn strips_the_colours_a_tool_prints_despite_no_color_and_the_root_from_the_paths_it_names() {
    let _serial = serial();
    let root = root();
    let coloured = format!("\x1b[31m{}\x1b[0m: bad\n", join(&root.path, "src/a.ts"));
    root.tool(&format!("process.stdout.write({}); process.exit(1)", json!(coloured)));
    let outcome = check(&root.path, &lint_running(&["tool.mjs"]), &strings(&["a.ts"]), "abc", None, false, &[]);
    assert!(!outcome.ok);
    assert_eq!(outcome.output, format!("{}: bad", "src/a.ts"));
}

// "runs a package and a script of the repo on the Node the repo pins, and its tools with node_modules/.bin first"
#[test]
fn runs_a_package_and_a_script_of_the_repo_on_the_node_the_repo_pins_and_its_tools_with_node_modules_bin_first() {
    let _serial = serial();
    let root = root();
    // A repo may pin its Node as a package, which npx finds first: here one that says it was used.
    let node = join(&root.path, "node_modules/.bin/node");
    write_file(
        &root.path,
        "node_modules/.bin/node",
        &format!("#!/bin/sh\nPINNED=yes exec \"{}\" \"$@\"\n", exec_path()),
    );
    std::fs::set_permissions(&node, std::fs::Permissions::from_mode(0o755)).expect("an executable");
    write_file(&root.path, "node_modules/say/package.json", &json!({ "bin": "say.mjs" }).to_string());
    let says = "import { delimiter } from \"node:path\"; console.log(process.env.PINNED, process.env.PATH.split(delimiter)[0])";
    write_file(&root.path, "node_modules/say/say.mjs", says);
    root.tool(says);
    let bin = "node_modules/.bin";
    for name in ["say", "tool.mjs"] {
        let outcome = check(&root.path, &lint_running(&[name]), &strings(&["a.ts"]), "abc", None, false, &[]);
        assert_eq!(outcome.output, format!("yes {bin}"), "{name}");
    }
}

// "fails when its command is not installed, instead of breaking the whole check"
#[test]
fn fails_when_its_command_is_not_installed_instead_of_breaking_the_whole_check() {
    let _serial = serial();
    let root = root();
    let missing = lint_running(&["no-such-tool", "{files}"]);
    let outcome = check(&root.path, &missing, &strings(&["a.ts"]), "abc", None, false, &[]);
    assert!(!outcome.ok);
    assert!(outcome.broken);
    assert!(matches(&outcome.output, "no-such-tool is not installed", ""), "{}", outcome.output);
}

// "broke rather than found a problem when it exits with a code the gate names as such"
#[test]
fn broke_rather_than_found_a_problem_when_it_exits_with_a_code_the_gate_names_as_such() {
    let _serial = serial();
    let root = root();
    let files = strings(&["a.ts"]);
    root.tool("console.log(\"Cannot find module\"); process.exit(2)");
    let lint = Gate { broken_exit_codes: Some(vec![2]), ..lint_running(&["tool.mjs"]) };
    assert!(check(&root.path, &lint, &files, "abc", None, false, &[]).broken);
    root.tool("console.log(\"a.ts: no-console\"); process.exit(1)");
    assert!(!check(&root.path, &lint, &files, "abc", None, false, &[]).broken);
    root.tool("console.log(\"Cannot find module\"); process.exit(2)");
    assert!(!check(&root.path, &lint_running(&["tool.mjs"]), &files, "abc", None, false, &[]).broken);
}

// "says the exit code of a gate that fails without a word, instead of an empty report"
#[test]
fn says_the_exit_code_of_a_gate_that_fails_without_a_word_instead_of_an_empty_report() {
    let _serial = serial();
    let root = root();
    root.tool("process.exit(3)");
    let outcome = check(&root.path, &lint_running(&["tool.mjs"]), &strings(&["a.ts"]), "abc", None, false, &[]);
    assert!(!outcome.ok);
    assert_eq!(outcome.output, "exit code 3, no output");
}

// "fails on a report too long to read, and says so instead of a timeout"
#[test]
fn fails_on_a_report_too_long_to_read_and_says_so_instead_of_a_timeout() {
    let _serial = serial();
    let root = root();
    root.tool("process.stdout.write(\"x\".repeat(17 * 1024 * 1024))");
    let outcome = check(&root.path, &compared(), &[], "abc", None, false, &[]);
    assert!(!outcome.ok);
    assert!(matches(&outcome.output, "more than 16 MB", ""), "{}", outcome.output);
}

// "fails on the lines the turn added only, and keeps the whole report"
#[test]
fn fails_on_the_lines_the_turn_added_only_and_keeps_the_whole_report() {
    let _serial = serial();
    let root = root();
    root.tool("console.log(\"old\\nfresh\")");
    let outcome = check(&root.path, &compared(), &[], "abc", Some("old"), false, &[]);
    assert!(!outcome.ok);
    assert_eq!(outcome.output, "fresh");
    assert_eq!(outcome.report.as_deref(), Some("old\nfresh"));
    assert!(!outcome.broken);
}

// "fails when the command breaks, even with the output it printed as the turn started"
#[test]
fn fails_when_the_command_breaks_even_with_the_output_it_printed_as_the_turn_started() {
    let _serial = serial();
    let root = root();
    root.tool("console.log(\"boom\"); process.exit(2)");
    let outcome = check(&root.path, &compared(), &[], "abc", Some("boom"), false, &[]);
    assert!(!outcome.ok);
    assert_eq!(outcome.output, "boom");
    assert_eq!(outcome.report, None);
    assert!(outcome.broken);
}

// "neither passes nor fails when the command runs out of time, even if it did as the turn started"
#[test]
fn neither_passes_nor_fails_when_the_command_runs_out_of_time_even_if_it_did_as_the_turn_started() {
    let _serial = serial();
    let root = root();
    root.tool("setTimeout(() => {}, 10_000)");
    let slow = Gate { timeout_seconds: 0.2, ..compared() };
    let (_, baseline) = whole_project(&root.path, &slow, slow.timeout_seconds * 1000.0);
    let outcome = check(&root.path, &slow, &[], "abc", baseline.as_deref(), false, &[]);
    assert!(!outcome.ok);
    assert!(outcome.timed_out);
    assert!(!failed(&outcome));
    assert!(matches(&outcome.output, r"Out of time after 0\.2 s, so not judged", ""), "{}", outcome.output);
}

// "stops every process the command started when it runs out of time, not the command alone"
#[test]
fn stops_every_process_the_command_started_when_it_runs_out_of_time_not_the_command_alone() {
    let _serial = serial();
    let root = root();
    // A command that starts a process of its own and waits on it, as a helper that runs a test runner does.
    root.tool(
        &[
            "import { spawn } from \"node:child_process\";",
            "import { writeFileSync } from \"node:fs\";",
            "const started = spawn(process.execPath, [\"-e\", \"setInterval(() => {}, 1000)\"], { stdio: \"ignore\" });",
            "writeFileSync(\"started\", String(started.pid));",
            "setInterval(() => {}, 1000);",
        ]
        .join("\n"),
    );
    let slow = Gate { compared: false, timeout_seconds: 1.0, ..compared() };
    let outcome = check(&root.path, &slow, &[], "abc", None, false, &[]);
    assert!(outcome.timed_out);
    let started: i32 = read(&join(&root.path, "started")).trim().parse().expect("the process the command started");
    let gone = gone_within(started, 2000);
    if alive(started) {
        unsafe { libc::kill(started, libc::SIGKILL) };
    }
    assert!(gone);
}

// "heads the list of a helper with its own line, unless the repo replaces the prompt of the gate"
#[test]
fn heads_the_list_of_a_helper_with_its_own_line_unless_the_repo_replaces_the_prompt_of_the_gate() {
    let _serial = serial();
    // The environment of the TypeScript test is the answer it gives here: empty, then with GATES_PROMPT_REPLACED set.
    assert_eq!(
        deterministic_gates::helpers::headed("New clones: factor out.", &["a ~ b"], false),
        "New clones: factor out.\na ~ b"
    );
    assert_eq!(deterministic_gates::helpers::headed("New clones: factor out.", &["a ~ b"], true), "a ~ b");
}
