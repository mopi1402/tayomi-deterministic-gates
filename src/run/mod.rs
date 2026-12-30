// Runs a gate on a turn, once or in each project, and judges what its command said.
mod execute;

pub use execute::cleaned;

use crate::compare::added_lines;
use crate::config::{DIRS, FILES, Gate, TURN};
use crate::js::{join, regex, test};
use crate::outcome::{Block, Outcome, ROOT, failed, not_judged, under_folder};
use crate::projects::Project;
use execute::{Executed, execute, out_of_time, since};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

pub fn arguments_of(gate: &Gate, files: &[String], turn: &str, dirs: &[String]) -> Vec<String> {
    gate.run[1..]
        .iter()
        .flat_map(|argument| {
            if argument == FILES {
                files.to_vec()
            } else if argument == DIRS {
                dirs.to_vec()
            } else {
                vec![argument.replace(TURN, turn)]
            }
        })
        .collect()
}

/** Whether the gate is given the changed files, where another reads the whole project. */
pub fn given_files(gate: &Gate) -> bool {
    gate.run.iter().any(|word| word == FILES)
}

/** Whether the gate is given the folders of the changed files. */
pub fn given_dirs(gate: &Gate) -> bool {
    gate.run.iter().any(|word| word == DIRS)
}

pub fn files_of(gate: &Gate, changed: &[String]) -> Vec<String> {
    match regex(&gate.files) {
        Ok(pattern) => changed.iter().filter(|file| test(&pattern, file)).cloned().collect(),
        Err(_) => Vec::new(),
    }
}

/**
 * Runs a compared gate on the whole project, as the turn starts, in the time the gate has or less: nothing when it
 * runs out of it, since its lines would all be new at the stop.
 */
pub fn whole_project(root: &str, gate: &Gate, ms: f64) -> (bool, Option<String>) {
    let timeout_seconds = gate.timeout_seconds.min(ms / 1000.0);
    let executed = execute(root, gate, timeout_seconds, &gate.run[1..], root);
    if executed.timed_out { (false, None) } else { (executed.ok, Some(executed.output)) }
}

/**
 * Runs a gate on the turn. A compared gate fails on the lines of output the turn added, and is broken on any exit
 * code but 0: the same crash at the start and at the end of a turn prints no new line. Another gate is broken on the
 * exit codes it names as such. A gate out of time is neither.
 */
pub fn check(
    root: &str,
    gate: &Gate,
    files: &[String],
    turn: &str,
    baseline: Option<&str>,
    elsewhere: bool,
    dirs: &[String],
) -> Outcome {
    let outcome = ran_in(root, gate, gate.timeout_seconds, files, turn, dirs, root);
    if !outcome.ok || !gate.compared {
        return outcome;
    }
    let (ok, output) = added_lines(gate, &outcome.output, baseline, files, elsewhere);
    Outcome { ok, output, ..outcome }
}

/** What the command of a gate says of the files given, run once in a folder: by its exit code alone. */
fn ran_in(
    root: &str,
    gate: &Gate,
    timeout_seconds: f64,
    files: &[String],
    turn: &str,
    dirs: &[String],
    cwd: &str,
) -> Outcome {
    let executed = execute(root, gate, timeout_seconds, &arguments_of(gate, files, turn, dirs), cwd);
    let Executed { ok, output, ms, timed_out, cannot_start, exit_code } = executed;
    let ran =
        Outcome { name: gate.name.clone(), ms, report: ok.then(|| output.clone()), ok, output, ..Outcome::default() };
    if timed_out {
        return Outcome { timed_out, ..ran };
    }
    // A compared gate exits with 0 when it finds problems: any other code is its command that broke.
    let named = gate.broken_exit_codes.as_ref().is_some_and(|codes| codes.contains(&exit_code.unwrap_or(0)));
    let broke = cannot_start || gate.compared || named;
    Outcome { broken: !ok && broke, ..ran }
}

// Runs a task on each item, at most so many at once, and gives what they returned in the order of the items.
fn pooled<Item: Sync, Ran: Send>(items: &[Item], limit: usize, run: impl Fn(&Item) -> Ran + Sync) -> Vec<Ran> {
    let results: Mutex<Vec<Option<Ran>>> = Mutex::new(items.iter().map(|_| None).collect());
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..limit.min(items.len()) {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::SeqCst);
                    let Some(item) = items.get(at) else { break };
                    let ran = run(item);
                    results.lock().unwrap_or_else(|poisoned| poisoned.into_inner())[at] = Some(ran);
                }
            });
        }
    });
    results.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner()).into_iter().flatten().collect()
}

/**
 * Runs a gate once in each project given, from the folder of the project, and gives one outcome for them all: the
 * gate stays one gate, with one name to report under and to waive. It is red when a project failed, with the report
 * of each failed project under its folder, broken when one broke, and out of time when none failed and one ran out
 * of it. As many projects run at once as the machine has cores. With a shared time, as at the stop, the time of the
 * gate is for all its projects, and one whose turn comes too late is not started; otherwise each has it whole.
 */
pub fn check_each(root: &str, gate: &Gate, projects: &[Project], turn: &str, shared_time: bool) -> Outcome {
    let started = Instant::now();
    let cores = std::thread::available_parallelism().map(|cores| cores.get()).unwrap_or(1);
    let ran: Vec<(String, Outcome)> = pooled(projects, cores, |project| {
        let left = if shared_time { gate.timeout_seconds - since(started) / 1000.0 } else { gate.timeout_seconds };
        if left <= 0.0 {
            let late = Outcome { name: gate.name.clone(), timed_out: true, ..Outcome::default() };
            return (project.dir.clone(), late);
        }
        let dirs = project.dirs.clone().unwrap_or_default();
        let cwd = join(&[root, &project.dir]);
        (project.dir.clone(), ran_in(root, gate, left, &project.files, turn, &dirs, &cwd))
    });
    let merged = Outcome { name: gate.name.clone(), ms: since(started), ..Outcome::default() };
    let named = |outcomes: &[&(String, Outcome)]| -> Vec<String> {
        outcomes.iter().map(|(dir, _)| dir.clone()).filter(|dir| dir != ROOT).collect()
    };
    let red: Vec<&(String, Outcome)> = ran.iter().filter(|(_, outcome)| failed(outcome)).collect();
    let late: Vec<&(String, Outcome)> = ran.iter().filter(|(_, outcome)| outcome.timed_out).collect();
    if !red.is_empty() {
        let blocks: Vec<Block> =
            red.iter().map(|(dir, outcome)| Block { dir: dir.clone(), output: outcome.output.clone() }).collect();
        // The root is named here, where nothing else would say a project was left.
        let unjudged: Vec<String> = late.iter().map(|(dir, _)| dir.clone()).collect();
        let mut said: Vec<String> = blocks.iter().map(under_folder).collect();
        if !unjudged.is_empty() {
            said.push(not_judged(&unjudged));
        }
        return Outcome {
            ok: false,
            output: said.join("\n\n"),
            blocks: Some(blocks),
            broken: red.iter().any(|(_, outcome)| outcome.broken),
            projects: named(&red),
            unjudged,
            ..merged
        };
    }
    if !late.is_empty() {
        return Outcome {
            ok: false,
            output: out_of_time(gate.timeout_seconds),
            timed_out: true,
            projects: named(&late),
            ..merged
        };
    }
    let output: Vec<&str> =
        ran.iter().map(|(_, outcome)| outcome.output.as_str()).filter(|output| !output.is_empty()).collect();
    Outcome { ok: true, output: output.join("\n"), ..merged }
}
