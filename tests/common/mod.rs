// What the tests of the engine build again and again: a repo of their own, its commits, its gates, a turn, and an
// agent session.
#![allow(dead_code)]

pub mod memory;
pub mod repos;

pub use repos::{MEMORY, REAL, Repos};

use deterministic_gates::check::CheckedTurn;
use deterministic_gates::hook::handle_hook;
use deterministic_gates::outcome::Outcome;
use deterministic_gates::snapshot::Git;
use serde_json::{Value, json};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};

static SERIAL: Mutex<()> = Mutex::new(());
static SUPERVISOR: Once = Once::new();

/// Names the program a watch is supervised by, which would otherwise be the test program itself.
pub fn supervised() {
    SUPERVISOR.call_once(|| {
        let _ = deterministic_gates::engine::SUPERVISOR.set(env!("CARGO_BIN_EXE_deterministic-gates").into());
    });
}

/// Held by a test for as long as it runs: the tests of a file run one after the other, as node --test runs them, since
/// some of them set the environment of the whole program.
pub fn serial() -> MutexGuard<'static, ()> {
    supervised();
    SERIAL.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn tmpdir() -> String {
    deterministic_gates::js::tmpdir()
}

pub fn uuid() -> String {
    deterministic_gates::js::random_hex(16)
}

pub fn join(dir: &str, file: &str) -> String {
    Path::new(dir).join(file).to_string_lossy().into_owned()
}

pub fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

pub fn git(repo: &str, args: &[&str]) -> String {
    let ran = Command::new("git").args(args).current_dir(repo).stdin(Stdio::null()).output().expect("git runs");
    assert!(ran.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&ran.stderr));
    String::from_utf8_lossy(&ran.stdout).trim().to_string()
}

/// A fresh folder in the temporary one, named as mkdtemp names it.
pub fn temp_dir(prefix: &str) -> String {
    let dir = join(&tmpdir(), &format!("{prefix}{}", &uuid()[..6]));
    std::fs::create_dir_all(&dir).expect("temporary folder");
    dir
}

/// A fresh git repo in a temporary folder, for the test to remove.
pub fn temp_repo() -> String {
    let repo = temp_dir("gates-test-");
    git(&repo, &["init", "--quiet", "--template="]);
    repo
}

/// Commits every file, with an identity git may not have on the machine.
pub fn commit_all(repo: &str, message: &str) {
    git(repo, &["add", "--all"]);
    git(repo, &["-c", "user.name=test", "-c", "user.email=test@test.invalid", "commit", "--quiet", "-m", message]);
}

pub fn write_file(repo: &str, file: &str, text: &str) {
    let path = join(repo, file);
    std::fs::create_dir_all(Path::new(&path).parent().expect("a parent")).expect("folders");
    std::fs::write(&path, text).expect("file written");
}

pub fn write_gates(repo: &str, gates: &[Value]) {
    write_file(repo, ".gates.json", &json!({ "gates": gates }).to_string());
}

pub fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

pub fn exists(path: &str) -> bool {
    Path::new(path).exists()
}

pub fn remove(path: &str) {
    let _ = std::fs::remove_dir_all(path).or_else(|_| std::fs::remove_file(path));
}

pub fn outcome(name: &str, ok: bool) -> Outcome {
    outcome_in(name, ok, 10.0)
}

/// The outcome of a gate, with the time it took. Its other fields keep their default.
pub fn outcome_in(name: &str, ok: bool, ms: f64) -> Outcome {
    Outcome {
        name: name.into(),
        ok,
        ms,
        output: format!("{name} report"),
        report: Some(format!("{name} report")),
        ..Default::default()
    }
}

pub fn ran(outcomes: Vec<Outcome>, skipped: &[&str], ms: f64) -> CheckedTurn {
    CheckedTurn {
        changed: vec!["src/a.ts".into()],
        outcomes,
        skipped: skipped.iter().map(|name| name.to_string()).collect(),
        ms,
        ..Default::default()
    }
}

/// What each test of a check has: a repo and a session of its own, the repo removed at the end.
pub struct Turn {
    pub repo: String,
    pub session: String,
    on: &'static dyn Repos,
}

/// A turn in a repo of the git of the machine, for the tests that are about git.
pub fn turn() -> Turn {
    turn_on(&REAL)
}

/// A turn in a repo of the git in memory.
pub fn turn_in_memory() -> Turn {
    turn_on(&*MEMORY)
}

fn turn_on(on: &'static dyn Repos) -> Turn {
    let repo = temp_dir("gates-test-");
    on.init(&repo);
    let made = Turn { repo, session: format!("test-{}", uuid()), on };
    made.gates(&[]);
    made
}

impl Turn {
    /// The git the engine reads the repo of the turn through.
    pub fn git(&self) -> &'static dyn Git {
        self.on.git()
    }

    /// Commits every file of the repo.
    pub fn commit_all(&self, message: &str) {
        self.on.commit_all(&self.repo, message);
    }

    pub fn gates(&self, list: &[Value]) {
        write_gates(&self.repo, list);
    }

    /// Writes files of the repo, each with a content of its own, with the folders above them.
    pub fn write(&self, paths: &[&str]) {
        for path in paths {
            write_file(&self.repo, path, &uuid());
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        remove(&self.repo);
    }
}

pub const FAILING_GATE: &str = r#"{"gates":[{"name":"fail","severity":"error","files":"\\.ts$","run":["false"]}]}"#;

/// One agent session over several folders, with the events as Codex sends them: Claude Code sends a subset of the
/// same fields. Its folders go when it does.
pub struct Agent {
    pub id: String,
    folders: Mutex<Vec<String>>,
    on: &'static dyn Repos,
}

/// A session over repos of the git of the machine, for the tests that are about git or keep a watch.
pub fn session() -> Agent {
    session_on(&REAL)
}

/// A session over repos of the git in memory.
pub fn session_in_memory() -> Agent {
    session_on(&*MEMORY)
}

fn session_on(on: &'static dyn Repos) -> Agent {
    Agent { id: format!("test-{}", uuid()), folders: Mutex::new(Vec::new()), on }
}

/// What a hook answered: the JSON it prints, or nothing. A hook that could not run fails the test.
pub type Answer = Option<Value>;

impl Agent {
    fn keep(&self, path: String) -> String {
        self.folders.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push(path.clone());
        path
    }

    pub fn folder(&self) -> String {
        self.keep(temp_dir("gates-hook-"))
    }

    /// Makes a repo of a folder, on the git of the session.
    pub fn init(&self, folder: &str) {
        self.on.init(folder);
    }

    /// A repo whose gate fails on any changed .ts file.
    pub fn repo(&self) -> String {
        self.repo_with(Some(FAILING_GATE))
    }

    pub fn repo_with(&self, gates: Option<&str>) -> String {
        let path = self.folder();
        self.init(&path);
        write_file(&path, "fail.mjs", "process.exit(1)");
        if let Some(gates) = gates {
            write_file(&path, ".gates.json", gates);
        }
        path
    }

    pub fn event(&self, name: &str, cwd: &str, fields: Value) -> String {
        let mut event = json!({
            "session_id": self.id,
            "transcript_path": "/t",
            "cwd": cwd,
            "hook_event_name": name,
            "model": "m",
            "turn_id": "t",
        });
        for (key, value) in fields.as_object().expect("fields") {
            event[key] = value.clone();
        }
        event.to_string()
    }

    /// The hook as the engine answers it, with the error of one that could not run.
    pub fn hook(&self, hook: &str, name: &str, cwd: &str, fields: Value) -> Result<Answer, String> {
        handle_hook(self.on.git(), hook, &self.event(name, cwd, fields))
    }

    pub fn start(&self, cwd: &str, source: &str) -> Answer {
        self.hook("session-start", "SessionStart", cwd, json!({ "source": source })).expect("session-start runs")
    }

    pub fn prompt(&self, cwd: &str) -> Answer {
        self.hook("turn-start", "UserPromptSubmit", cwd, json!({ "prompt": "hi" })).expect("turn-start runs")
    }

    pub fn stop(&self, cwd: &str) -> Answer {
        self.stop_as(cwd, false, "")
    }

    pub fn stop_as(&self, cwd: &str, retry: bool, said: &str) -> Answer {
        let fields = json!({ "stop_hook_active": retry, "last_assistant_message": said });
        self.hook("check", "Stop", cwd, fields).expect("check runs")
    }

    pub fn end(&self, cwd: &str) -> Answer {
        self.hook("session-end", "SessionEnd", cwd, json!({ "reason": "other" })).expect("session-end runs")
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        for path in self.folders.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).iter() {
            remove(path);
        }
    }
}

/// The field of an answer as it is, nothing when the hook said nothing or the field is not there: what the TypeScript
/// tests compare with undefined.
pub fn field(answer: &Answer, name: &str) -> Option<Value> {
    answer.as_ref().and_then(|value| value.get(name)).cloned()
}

/// What the hook shows the user, without the colours.
pub fn shown(answer: &Answer) -> String {
    deterministic_gates::js::strip_vt(&said(answer, "systemMessage"))
}

/// Holds that a stop let the agent go, and showed the user a line the pattern finds.
pub fn let_go_showing(stopped: &Answer, pattern: &str) {
    assert_eq!(field(stopped, "decision"), None);
    assert!(matches(&shown(stopped), pattern, ""), "shown: {}", shown(stopped));
}

/// A field of what a hook answered, as text: empty when the hook said nothing or the field is not there.
pub fn said(answer: &Answer, field: &str) -> String {
    answer.as_ref().and_then(|value| value.get(field)).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// True when the pattern, a JavaScript one, matches the text.
pub fn matches(text: &str, pattern: &str, flags: &str) -> bool {
    let pattern = deterministic_gates::js::regex_flags(pattern, flags).expect("a valid pattern");
    deterministic_gates::js::test(&pattern, text)
}

// The fake watch of the tests of a gate that keeps one.
// A watch of the .ts files of its folder, and of watch.sync, the file the engine touches to ask it for a cycle: each
// change opens a cycle, saying so twice as Angular does, that prints a FAIL line per file holding "broken", and a build failure with its errors after
// it for a file holding "syntax". It exits on a file holding "crash", and goes when its repo does. Given a file, it
// writes there when it starts and when it is stopped. Given a number of milliseconds after it, it looks for changes
// that seldom, as a watch slowed by a busy machine. Given a number of milliseconds after that, its first cycle reads
// the files, then takes that long to end, and the watch looks for changes only once it has ended, as Angular does: a
// change made in between is one it never sees by itself, since a cycle reads again only the files whose date changed
// since it last read them, as a watch that builds incrementally does. Given "known" after that, it reads only the files there
// were when it started, as ng test with a spec created since, and fails to build once one of them is gone, as ng test
// with a spec deleted since. Given a number of milliseconds after that, it looks for changes only that long after its
// first cycle has ended, as a watch that says it has built before it follows its files.
pub const WATCH: &str = r##"import { appendFileSync, existsSync, readdirSync, readFileSync, statSync } from "node:fs";
if (process.argv[2]) appendFileSync(process.argv[2], "started\n");
process.on("SIGTERM", () => {
  if (process.argv[2]) appendFileSync(process.argv[2], "stopped\n");
  process.exit(0);
});
const listed = () => readdirSync(".").filter((file) => file.endsWith(".ts")).sort();
const known = listed();
const sources = () => (process.argv[5] === "known" ? known : listed());
const dated = (file) => `${file}:${existsSync(file) ? statSync(file).mtimeMs : 0}`;
const state = () => [...sources(), "watch.sync"].map(dated).join("|");
const dates = new Map();
const texts = new Map();
const read = () =>
  sources().map((file) => {
    if (dates.get(file) !== dated(file)) {
      dates.set(file, dated(file));
      texts.set(file, existsSync(file) ? readFileSync(file, "utf8") : "syntax");
    }
    return [file, texts.get(file)];
  });
const report = (texts) => {
  const syntax = texts.filter(([, text]) => text.includes("syntax"));
  if (syntax.length) {
    console.log("build failed");
    for (const [file] of syntax) console.log(`error: ${file}`);
    return;
  }
  for (const [file, text] of texts)
    if (text.includes("crash")) {
      console.log(`crashing on ${file}`);
      process.exit(1);
    }
  for (const [file, text] of texts) if (text.includes("broken")) console.log(`FAIL ${file}`);
  console.log("done");
};
const look = () =>
  setInterval(() => {
    if (!existsSync(".git")) process.exit(0);
    const now = state();
    if (now === seen) return;
    seen = now;
    console.log("rebuilding\nrebuilding");
    setTimeout(() => report(read()), 100);
  }, Number(process.argv[3] ?? 300));
let seen = state();
const first = read();
setTimeout(() => {
  report(first);
  setTimeout(() => {
    for (const file of dates.keys()) dates.set(file, dated(file));
    seen = state();
    look();
  }, Number(process.argv[6] ?? 0));
}, Number(process.argv[4] ?? 0));"##;

/// The gate of the tests that keeps a watch: `watch_run` is the command of the watch, `watch` what to set over its
/// patterns, a null value taking a key away as undefined does in the TypeScript tests.
pub fn gate_with(watch_run: &[&str], watch: Value) -> Value {
    let mut kept = json!({
        "run": watch_run,
        "cycleStart": "^rebuilding$",
        "cycleEnd": "^done$|^build failed$",
        "failed": "^FAIL |^build failed$",
        "sync": "watch.sync",
    });
    for (key, value) in watch.as_object().expect("watch fields") {
        if value.is_null() {
            kept.as_object_mut().expect("an object").shift_remove(key);
        } else {
            kept[key] = value.clone();
        }
    }
    json!({ "name": "tests", "severity": "error", "files": "\\.ts$", "run": ["fail.mjs"], "watch": kept })
}

pub fn gate() -> Value {
    gate_with(&["watch.mjs"], json!({}))
}

pub fn watched(agent: &Agent) -> String {
    watched_with(agent, gate())
}

pub fn watched_with(agent: &Agent, entry: Value) -> String {
    let repo = agent.repo_with(Some(&json!({ "gates": [entry] }).to_string()));
    write_file(&repo, "watch.mjs", WATCH);
    write_file(&repo, "watch.sync", "");
    repo
}

/// The agent sent back by the watch gate, with the failure of the file in the last cycle.
pub fn assert_sent_back_for(stopped: &Answer, file: &str) {
    assert_eq!(said(stopped, "decision"), "block", "answer: {stopped:?}");
    let pattern = format!("^## tests\\nFAIL {}$", file.replace('.', "\\."));
    assert!(matches(&said(stopped, "reason"), &pattern, "m"), "reason: {}", said(stopped, "reason"));
}

/// A turn that breaks nothing, which the watch gate still fails, saying why.
pub fn assert_fails_a_clean_turn(agent: &Agent, repo: &str, why: &str) {
    agent.prompt(repo);
    write_file(repo, "a.ts", "fine");
    let stopped = agent.stop(repo);
    assert_eq!(said(&stopped, "decision"), "block");
    assert!(matches(&said(&stopped, "reason"), why, ""), "reason: {}", said(&stopped, "reason"));
}

/// A compared watch: no failed pattern, it fails on the lines its last cycle added to the one the turn started on.
pub fn compared() -> Value {
    let mut entry = gate_with(&["watch.mjs"], json!({ "failed": null }));
    entry["compare"] = json!("turn-start");
    entry
}

/// What the watch of the repo wrote of its life, once it wrote that many lines, and a while after for any other.
pub fn events(repo: &str, lines: usize) -> Vec<String> {
    events_within(repo, lines, 3000)
}

/// The same, for lines that may take longer than 3 s to come: waited for that many milliseconds at most.
pub fn events_within(repo: &str, lines: usize, ms: u64) -> Vec<String> {
    let file = join(repo, "events.log");
    let read = || read(&file).split('\n').filter(|line| !line.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let mut waited = 0;
    while waited < ms && read().len() < lines {
        sleep(50);
        waited += 50;
    }
    sleep(500);
    read()
}

/// A turn that changes a file the watch knows, which leaves it past its first cycle, then the prompt of the next turn.
pub fn past_first_cycle(agent: &Agent, repo: &str) {
    write_file(repo, "a.ts", "fine");
    agent.prompt(repo);
    write_file(repo, "a.ts", "still fine");
    agent.stop(repo);
    agent.prompt(repo);
}

/// Where the engine of a version keeps the watch of the tests gate of the repo: what a hook and the supervisor of the
/// watch tell each other goes through its files.
pub fn watch_folder(repo: &str, version: &str) -> String {
    let real = std::fs::canonicalize(repo).expect("the repo").to_string_lossy().into_owned();
    let key = deterministic_gates::js::sha16(&format!("{real}\0tests"));
    join(&tmpdir(), &format!("gates-watch-{key}-{version}"))
}

/// The watch another version of the engine started for the tests gate of the repo, which these sessions use: a process
/// that leads a group of its own, as the supervisor of a watch does.
pub struct OtherWatch {
    watch: Child,
    folder: String,
}

pub fn watch_of_another_version(repo: &str, sessions: &[&str]) -> OtherWatch {
    use std::os::unix::process::CommandExt;
    let folder = watch_folder(repo, "0.0.1");
    let watch = Command::new("node")
        .args(["-e", "setInterval(() => {}, 1000)"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("node runs");
    for id in sessions {
        write_file(&folder, &format!("sessions/{id}"), "");
    }
    std::fs::create_dir_all(join(&folder, "sessions")).expect("sessions folder");
    write_file(&folder, "pid", &watch.id().to_string());
    OtherWatch { watch, folder }
}

impl OtherWatch {
    pub fn stopped_within(&mut self, ms: u64) -> bool {
        let until = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < until {
            if matches!(self.watch.try_wait(), Ok(Some(_))) {
                return true;
            }
            sleep(20);
        }
        false
    }

    pub fn remove(&mut self) {
        let _ = self.watch.kill();
        let _ = self.watch.wait();
        remove(&self.folder);
    }
}

/// A plugin of its own in a temporary folder, which the engine takes for the one it is in until this goes: its
/// `package.json` gives that version, or none. The test holds serial().
pub struct Plugin {
    pub folder: String,
}

pub fn plugin_at(version: Option<&str>) -> Plugin {
    let plugin = Plugin { folder: temp_dir("gates-plugin-") };
    plugin.version(version);
    unsafe { std::env::set_var("GATES_ENGINE_DIR", &plugin.folder) };
    plugin
}

impl Plugin {
    /// The plugin as an update leaves it: the same folder, another version.
    pub fn version(&self, version: Option<&str>) {
        let manifest =
            version.map_or(json!({ "name": "plugin" }), |version| json!({ "name": "plugin", "version": version }));
        write_file(&self.folder, "package.json", &manifest.to_string());
    }
}

impl Drop for Plugin {
    fn drop(&mut self) {
        unsafe { std::env::remove_var("GATES_ENGINE_DIR") };
        remove(&self.folder);
    }
}
