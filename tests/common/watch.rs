// What the tests of a gate that keeps a watch share: a watch program that writes its life in the repo, the gates
// that run it, and what is read of it.

use super::*;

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
