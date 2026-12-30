// A helper of the engine runs only on Node 24.2 or later: below, it does nothing and exits with 0. The engine has no
// Node under it, so it asks the Node a helper would run on, and tells the gate as it tells one whose tool is missing.
mod common;
use common::*;

use deterministic_gates::check::{CheckedTurn, check_all, check_turn, start_turn};
use deterministic_gates::command::said_within;
use deterministic_gates::snapshot::Cli;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;

const HELPER: &str = "{engine}/helpers/new-clones.ts";

fn helper_gate(name: &str) -> Value {
    json!({ "name": name, "severity": "error", "files": "\\.ts$", "run": [HELPER] })
}

/// A `node` that says the version given, and writes in the log of its folder what it is asked and what it runs,
/// instead of running it.
fn fake_node(dir: &str, version: &str) {
    let log = join(dir, "node.log");
    let asked = format!("if [ \"$1\" = \"--version\" ]; then echo asked >> '{log}'; echo v{version}; exit 0; fi");
    let script = format!("#!/bin/sh\n{asked}\necho \"ran $1\" >> '{log}'\n");
    program(dir, "node", &script);
}

/// A script the system runs as a program.
fn program(dir: &str, name: &str, script: &str) -> String {
    write_file(dir, name, script);
    std::fs::set_permissions(join(dir, name), std::fs::Permissions::from_mode(0o755)).expect("a program");
    join(dir, name)
}

fn logged(dir: &str) -> Vec<String> {
    read(&join(dir, "node.log")).lines().map(str::to_string).collect()
}

/// A folder with a `node` of the version given, in front of the PATH until it is dropped. The test holds serial().
struct PathFront {
    dir: String,
    path: String,
}

fn node_in_front(version: &str) -> PathFront {
    let front = in_front();
    fake_node(&front.dir, version);
    front
}

/// An empty folder in front of the PATH until it is dropped.
fn in_front() -> PathFront {
    let dir = temp_dir("gates-node-");
    let path = std::env::var("PATH").unwrap_or_default();
    unsafe { std::env::set_var("PATH", format!("{dir}:{path}")) };
    PathFront { dir, path }
}

impl Drop for PathFront {
    fn drop(&mut self) {
        unsafe { std::env::set_var("PATH", &self.path) };
        remove(&self.dir);
    }
}

fn start(turn: &Turn) -> Vec<String> {
    start_turn(&Cli, &turn.session, &turn.repo).expect("the turn starts")
}

fn check(turn: &Turn) -> CheckedTurn {
    check_turn(&Cli, &turn.session, &turn.repo).expect("the turn is checked")
}

fn all(turn: &Turn) -> CheckedTurn {
    check_all(&Cli, &turn.repo, None).expect("the repo is checked")
}

/// Each gate that ran: whether it is green, whether it broke, and what it said.
fn told(checked: &CheckedTurn) -> Vec<(bool, bool, String)> {
    checked.outcomes.iter().map(|outcome| (outcome.ok, outcome.broken, outcome.output.clone())).collect()
}

fn ran(front: &PathFront) -> usize {
    logged(&front.dir).iter().filter(|line| line.starts_with("ran")).count()
}

fn old(node: &str, version: &str) -> String {
    format!("{HELPER} needs Node 24.2 or later, {node} is {version}.")
}

#[test]
fn a_gate_that_runs_a_helper_is_named_as_the_turn_starts_and_not_run_at_the_stop() {
    let _serial = serial();
    let front = node_in_front("24.1.0");
    let t = turn();
    t.gates(&[helper_gate("clones")]);
    assert_eq!(start(&t), vec![format!("clones: {}", old("node", "24.1.0"))]);
    t.write(&["a.ts"]);
    let checked = check(&t);
    assert_eq!(checked.outcomes.len(), 0);
    let note = checked.note.as_deref().unwrap_or_default();
    assert!(note.contains(&format!("clones not run: {}", old("node", "24.1.0"))), "{note}");
    assert_eq!(ran(&front), 0);
}

#[test]
fn a_gate_that_runs_a_helper_is_not_green_under_check_which_says_why_as_for_a_missing_tool() {
    let _serial = serial();
    let front = node_in_front("24.1.0");
    let t = turn();
    t.gates(&[helper_gate("clones")]);
    t.write(&["a.ts"]);
    let checked = all(&t);
    assert_eq!(told(&checked), vec![(false, true, old("node", "24.1.0"))]);
    assert_eq!(ran(&front), 0);
}

#[test]
fn the_version_is_asked_once_per_check_whatever_the_count_of_gates_that_run_a_helper() {
    let _serial = serial();
    let front = node_in_front("24.1.0");
    let t = turn();
    let mut gates = vec![helper_gate("clones"), helper_gate("crap"), helper_gate("types")];
    gates[1]["run"] = json!(["{engine}/helpers/new-crap.ts"]);
    gates[2]["run"] = json!(["{engine}/helpers/type-errors.ts"]);
    t.gates(&gates);
    t.write(&["a.ts"]);
    let checked = all(&t);
    assert_eq!(checked.outcomes.iter().filter(|outcome| outcome.broken).count(), 3, "{:?}", checked.outcomes);
    assert_eq!(logged(&front.dir), ["asked"]);
}

#[test]
fn the_node_asked_is_the_one_the_repo_pins_before_the_one_of_the_path() {
    let _serial = serial();
    let front = node_in_front("24.2.0");
    let t = turn();
    t.gates(&[helper_gate("clones")]);
    let pinned = join(&t.repo, "node_modules/.bin");
    fake_node(&pinned, "22.11.0");
    assert_eq!(start(&t), vec![format!("clones: {}", old(&join(&pinned, "node"), "22.11.0"))]);
    assert_eq!(logged(&front.dir).len(), 0);
}

#[test]
fn a_gate_that_runs_a_script_of_the_repo_runs_as_before() {
    let _serial = serial();
    let front = node_in_front("24.1.0");
    let t = turn();
    t.gates(&[json!({ "name": "script", "severity": "error", "files": "\\.ts$", "run": ["tool.mjs"] })]);
    write_file(&t.repo, "tool.mjs", "");
    assert_eq!(start(&t), Vec::<String>::new());
    t.write(&["a.ts"]);
    assert_eq!(told(&check(&t)), vec![(true, false, String::new())]);
    assert_eq!(logged(&front.dir), [format!("ran {}", join(&t.repo, "tool.mjs"))]);
}

#[test]
fn on_node_24_2_a_gate_that_runs_a_helper_runs() {
    let _serial = serial();
    let front = node_in_front("24.2.0");
    let t = turn();
    t.gates(&[helper_gate("clones")]);
    assert_eq!(start(&t), Vec::<String>::new());
    t.write(&["a.ts"]);
    assert_eq!(told(&check(&t)), vec![(true, false, String::new())]);
    assert_eq!(ran(&front), 1);
}

#[test]
fn with_no_node_at_all_a_gate_that_runs_a_helper_is_told_as_a_missing_tool() {
    let _serial = serial();
    let front = in_front();
    unsafe { std::env::set_var("PATH", &front.dir) };
    let gates = json!({ "gates": [helper_gate("clones")] }).to_string();
    let files = deterministic_gates::config::GatesFiles { shared: Some(gates), ..Default::default() };
    let gate = deterministic_gates::config::gates_of(&files).expect("the gates").gates.remove(0);
    let missing = deterministic_gates::command::missing_tool(&front.dir, &gate, Vec::new);
    assert_eq!(missing, Some(format!("node is not installed, and {HELPER} needs it.")));
}

// A Node that never answers would hold the hook, and every gate behind it, for as long as the host lets a hook last.
#[test]
fn gives_up_on_a_program_that_does_not_say_its_version_in_time_and_stops_it() {
    let _serial = serial();
    let front = in_front();
    let quick = program(&front.dir, "quick", "#!/bin/sh\necho v24.2.0\n");
    let stuck = program(&front.dir, "stuck", &format!("#!/bin/sh\necho $$ > '{}/pid'\nexec sleep 30\n", front.dir));
    let limit = std::time::Duration::from_millis(300);
    assert_eq!(said_within(&quick, &["--version"], limit), Some("v24.2.0\n".to_string()));
    let asked = std::time::Instant::now();
    assert_eq!(said_within(&stuck, &["--version"], limit), None);
    assert!(asked.elapsed() < std::time::Duration::from_secs(5), "waited {:?}", asked.elapsed());
    let pid = read(&join(&front.dir, "pid")).trim().parse::<i32>().expect("the process of the program");
    assert_ne!(unsafe { libc::kill(pid, 0) }, 0, "the program still runs");
}
