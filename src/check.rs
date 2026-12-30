use crate::config::{Gate, Gates, GatesFiles, Prompts, changed_gates_files, gates_of, read_gates_files};
use crate::head::{Head, head_of, moved_since, observed, there_of};
use crate::js::{Res, basename, dirname, exists, join, now_ms};
use crate::projects::{Project, dirs_of, projects_of};
use crate::report_cache::{cache_reports, cached_reports};
use crate::run::{
    Outcome, check, check_each, files_of, given_dirs, given_files, missing_tool, names_files, whole_check,
    whole_project,
};
use crate::snapshot::{
    changed_since, commit_named, empty_commit, has_commit, last_commit, list_files, shared_dir, snapshot, working_tree,
};
use crate::turn_state::{TurnState, read_there, read_turn, write_there, write_turn};
use crate::watch::{TURN_START_MS, judge_watch, keep_watch, start_watch, watch_report};
use std::time::Instant;

/** What the repo says of what the agent is sent: the prompts of the whole check, and its gates, for their own. */
pub struct Wording {
    pub prompts: Prompts,
    pub gates: Vec<Gate>,
    /** The most characters the reports of a send-back hold, all together. */
    pub max_total_report_chars: f64,
}

/** What a turn checked nowhere says: no gate, the prompts of the engine, and reports of any length. */
impl Default for Wording {
    fn default() -> Self {
        Wording { prompts: Prompts::default(), gates: Vec::new(), max_total_report_chars: f64::INFINITY }
    }
}

#[derive(Default)]
pub struct CheckedTurn {
    pub changed: Vec<String>,
    pub outcomes: Vec<Outcome>,
    pub skipped: Vec<String>,
    /** The compared gates a check since a commit left out: they have no report as of that commit to compare with. */
    pub not_judged: Vec<String>,
    pub ms: f64,
    pub note: Option<String>,
    pub show_all_passes: bool,
    /** As the gates the check ran with word it. */
    pub wording: Wording,
}

/** A gate of the turn, with its outcome when it ran. */
type Ran = (Gate, Option<Outcome>);

/** A gate whose program this machine does not have, by its place among the gates, with why. It never runs. */
type Missing = (usize, String);

fn missing_tools(root: &str, gates: &[Gate]) -> Vec<Missing> {
    gates
        .iter()
        .enumerate()
        .filter_map(|(at, gate)| {
            let projects = || gate.each.as_deref().map(|marker| project_dirs(root, marker)).unwrap_or_default();
            missing_tool(root, gate, projects).map(|why| (at, why))
        })
        .collect()
}

/** The folders of the repo that hold the marker of a project, among the files git lists. */
fn project_dirs(root: &str, marker: &str) -> Vec<String> {
    let files = list_files(root).unwrap_or_default();
    files.iter().filter(|file| basename(file) == marker).map(|file| dirname(file)).collect()
}

fn runnable(gates: &[Gate], missing: &[Missing]) -> Vec<Gate> {
    let off = |at: usize| missing.iter().any(|(tool, _)| *tool == at);
    gates.iter().enumerate().filter(|(at, _)| !off(*at)).map(|(_, gate)| gate.clone()).collect()
}

fn start_watches(session: &str, root: &str, gates: &[Gate]) -> Res<()> {
    for gate in gates {
        if let Some(watch) = &gate.watch {
            start_watch(session, root, gate, watch)?;
        }
    }
    Ok(())
}

/** Starts the watches of the gates of a repo that are not running yet, so their first build runs before a turn. */
pub fn start_session(session: &str, root: &str) -> Res<()> {
    let gates = gates_of(&read_gates_files(root)?)?.gates;
    start_watches(session, root, &runnable(&gates, &missing_tools(root, &gates)))
}

// Runs a task on each item at once, and gives what they returned in the order of the items.
fn at_once<Item: Sync, Done: Send>(items: &[Item], run: impl Fn(&Item) -> Done + Sync) -> Vec<Done> {
    std::thread::scope(|scope| {
        let started: Vec<_> = items.iter().map(|item| scope.spawn(|| run(item))).collect();
        started.into_iter().map(|task| task.join().expect("a gate does not panic")).collect()
    })
}

/**
 * Records the commit a turn starts from, and the reports its compared gates will compare with. After an interrupted
 * turn, the next one of the repo starts where it did, so its check also covers what the interrupted one changed.
 * Gives, gate by gate, the tools this machine misses to run the gates of the repo.
 */
pub fn start_turn(session: &str, root: &str) -> Res<Vec<String>> {
    let config = read_gates_files(root)?;
    let gates = gates_of(&config)?.gates;
    let missing = missing_tools(root, &gates);
    let told: Vec<String> = missing.iter().map(|(at, why)| format!("{}: {why}", gates[*at].name)).collect();
    let ready = runnable(&gates, &missing);
    let compared: Vec<&Gate> = ready.iter().filter(|gate| gate.compared).collect();
    start_watches(session, root, &ready)?;
    let interrupted = read_turn(session, root);
    // The worktrees of a repo share its commits: what the session knows of them is of the repo, not of the folder.
    let shared = shared_dir(root);
    let there = read_there(session, &shared);
    if let Some(interrupted) = interrupted.filter(|turn| !turn.checked) {
        // What it committed so far stays the session's, and a commit older than this prompt is one a fetch may bring.
        if let Some(there) = &there {
            write_there(session, &shared, &observed(root, there, interrupted.at.unwrap_or_else(now_ms)))?;
        }
        write_turn(session, root, &TurnState { at: Some(now_ms()), ..interrupted })?;
        return Ok(told);
    }
    write_there(session, &shared, &there_of(root, there.as_ref()))?;
    let Head { head, at } = head_of(root);
    let (start, tree) = snapshot(root)?;
    // The turn starts before its reports are ready: a hook stopped for lack of time leaves it, never the turn before.
    let turn = TurnState { start, head, at, config, ..TurnState::default() };
    write_turn(session, root, &turn)?;
    let cached = cached_reports(root, &tree);
    let reports: Vec<Res<(bool, Option<String>)>> = at_once(&compared, |gate| {
        if let Some(report) = cached(gate) {
            return Ok((true, Some(report)));
        }
        match &gate.watch {
            None => Ok(whole_project(root, gate, TURN_START_MS)),
            Some(watch) => watch_report(session, root, gate, watch).map(|output| (output.is_some(), output)),
        }
    });
    let mut baselines: Vec<(&Gate, bool, Option<String>)> = Vec::new();
    for (gate, report) in compared.iter().zip(reports) {
        let (ok, output) = report?;
        baselines.push((gate, ok, output));
    }
    // A report from a command that broke still serves this turn, since checking too much beats leaving a hole, but it
    // is never kept for the next one.
    let kept: Vec<(&Gate, String)> = baselines
        .iter()
        .filter(|(_, ok, _)| *ok)
        .filter_map(|(gate, _, output)| output.clone().map(|output| (*gate, output)))
        .collect();
    cache_reports(root, &tree, &kept);
    let mut recorded: Vec<(String, String)> = Vec::new();
    for (gate, _, output) in &baselines {
        if let Some(output) = output {
            recorded.retain(|(name, _)| *name != gate.name);
            recorded.push((gate.name.clone(), output.clone()));
        }
    }
    write_turn(session, root, &TurnState { baselines: recorded, ..turn })?;
    Ok(told)
}

/**
 * Runs, in parallel, each gate that looks at a changed file. A deleted file counts as changed, since a gate that
 * reads the whole project may break on it, but is never named: a gate given {files} looks at the files left, and
 * is skipped when none is. A gate given {dirs} looks at the folders of the changed files that are left, and is
 * skipped when none is. At the end of a turn of a session, a gate that keeps a watch is judged on it instead of
 * running. Elsewhere, the reports of the turn start are of code HEAD has left since. A gate that runs in each
 * project looks at the files that have one, and is skipped when none has.
 */
fn run_gates(
    root: &str,
    gates: &[Gate],
    changed: &[String],
    turn: &str,
    baselines: &(dyn Fn(&Gate) -> Option<String> + Sync),
    session: Option<&str>,
    elsewhere: bool,
) -> Res<Vec<Ran>> {
    let ran: Vec<Res<Option<Outcome>>> = at_once(gates, |gate| {
        let matching = files_of(gate, changed);
        if let Some(each) = &gate.each {
            let projects = projects_in(root, gate, each, &matching);
            if projects.is_empty() {
                return Ok(None);
            }
            // At the stop, someone waits: the time of the gate is for all its projects together.
            return Ok(Some(check_each(root, gate, &projects, turn, session.is_some())));
        }
        let files: Vec<String> = if given_files(gate) {
            matching.iter().filter(|file| exists(&join(&[root, file]))).cloned().collect()
        } else {
            matching.clone()
        };
        let dirs = given_dirs(gate).then(|| dirs_of(root, &matching));
        if files.is_empty() || dirs.as_ref().is_some_and(Vec::is_empty) {
            return Ok(None);
        }
        let baseline = baselines(gate);
        if let (Some(session), Some(watch)) = (session, &gate.watch) {
            return judge_watch(session, root, gate, watch, &matching, baseline.as_deref(), elsewhere).map(Some);
        }
        let dirs = dirs.unwrap_or_default();
        Ok(Some(check(root, gate, &files, turn, baseline.as_deref(), elsewhere, &dirs)))
    });
    gates.iter().zip(ran).map(|(gate, outcome)| Ok((gate.clone(), outcome?))).collect()
}

// The projects a gate runs in: a gate given {files} looks at the files left, a gate given {dirs} at the folders
// left, and either leaves out a project with none.
fn projects_in(root: &str, gate: &Gate, marker: &str, matching: &[String]) -> Vec<Project> {
    projects_of(root, marker, matching)
        .into_iter()
        .map(|Project { dir, files, .. }| {
            let dirs = given_dirs(gate).then(|| dirs_of(&join(&[root, &dir]), &files));
            let files = if given_files(gate) {
                files.into_iter().filter(|file| exists(&join(&[root, &dir, file]))).collect()
            } else {
                files
            };
            Project { dir, files, dirs }
        })
        .filter(|project| !project.files.is_empty() && !project.dirs.as_ref().is_some_and(Vec::is_empty))
        .collect()
}

fn checked_turn(
    changed: Vec<String>,
    results: Vec<Ran>,
    started: Instant,
    notes: Vec<String>,
    config: Gates,
) -> CheckedTurn {
    let skipped = results.iter().filter(|(_, outcome)| outcome.is_none()).map(|(gate, _)| gate.name.clone()).collect();
    CheckedTurn {
        changed,
        skipped,
        outcomes: results.into_iter().filter_map(|(_, outcome)| outcome).collect(),
        not_judged: Vec::new(),
        ms: started.elapsed().as_secs_f64() * 1000.0,
        note: Some(notes.join("\n")).filter(|note| !note.is_empty()),
        show_all_passes: config.show_all_passes,
        wording: Wording {
            gates: config.gates,
            prompts: config.prompts,
            max_total_report_chars: config.max_total_report_chars,
        },
    }
}

/**
 * Runs each gate on every file of the repo, as if one turn had written it all: a compared gate counts every line
 * of its report, and a gate given the turn gets the empty tree. The state of the repo, for the owner or an agent
 * asked to clean it up, where the hook only ever judges a turn.
 *
 * Since a commit, it runs each gate on the files that differ between that commit and the working tree, with that
 * commit as the turn: what a branch brings, for a hook before a push or a CI, in a repo whose old problems would
 * fail the whole check. A compared gate is then not judged, and named: nothing holds its report as of that commit.
 */
pub fn check_all(root: &str, since: Option<&str>) -> Res<CheckedTurn> {
    let started = Instant::now();
    let from = match since {
        None => empty_commit(root)?,
        Some(since) => commit_named(root, since).ok_or_else(|| format!("{since} is not a commit of this repo."))?,
    };
    let files = changed_since(root, &from, &working_tree(root)?)?;
    let config = gates_of(&read_gates_files(root)?)?;
    let left_out = |gate: &Gate| since.is_some() && gate.compared && !files_of(gate, &files).is_empty();
    let unjudged: Vec<String> =
        config.gates.iter().filter(|gate| left_out(gate)).map(|gate| gate.name.clone()).collect();
    let judged: Vec<Gate> = config.gates.iter().filter(|gate| !left_out(gate)).cloned().collect();
    // Said through the environment of the command of each gate: a check runs alone in this process.
    whole_check();
    let results = run_gates(root, &judged, &files, &from, &|_| Some(String::new()), None, false)?;
    let mut notes: Vec<String> = unjudged
        .iter()
        .map(|name| format!("{name} not judged: a compared gate has no report as of the commit given to --since"))
        .collect();
    notes.extend(refused_notes(&config.refused));
    let checked = checked_turn(files, results, started, notes, config);
    Ok(CheckedTurn { not_judged: unjudged, ..checked })
}

// A report holds for the tree a turn ends on only if the gate ran clean on the whole project. A gate that failed
// keeps the report it started from, so what the turn added stays new until it is fixed, and a gate that did not run
// keeps none. Elsewhere, the report a failed gate started from is of code HEAD has left, and is not kept either.
fn end_reports<'a>(
    results: &'a [Ran],
    baselines: &dyn Fn(&Gate) -> Option<String>,
    elsewhere: bool,
) -> Vec<(&'a Gate, String)> {
    results
        .iter()
        .filter_map(|(gate, outcome)| {
            // A gate that could not run says nothing of the tree: the report it started from was a crash, or may be stale.
            let outcome = outcome.as_ref().filter(|outcome| gate.compared && !outcome.broken)?;
            let report = if outcome.ok {
                outcome.report.clone()
            } else if elsewhere {
                None
            } else {
                baselines(gate)
            };
            report.map(|report| (gate, report))
        })
        .collect()
}

/**
 * Runs each gate that looks at a file the turn changed, with the gates as the turn started: an agent that weakens
 * them mid-turn changes the next turn, never its own. Without a recorded start, the turn runs from the last commit
 * with the gates of now; with a start git no longer has, from the last commit with the gates and the reports it
 * started with: checking too much beats leaving a hole. When HEAD moved during the turn to code it did not write, as
 * a checkout or a pull does, the turn is only the files unlike the ones that code holds: the rest came with it.
 */
pub fn check_turn(session: &str, root: &str) -> Res<CheckedTurn> {
    let recorded = read_turn(session, root);
    let kept = recorded.clone().filter(|turn| has_commit(root, &turn.start));
    let start_note = match (&recorded, &kept) {
        (None, _) => Some("no turn start recorded: checked every change since the last commit"),
        (_, None) => Some("turn start lost (history rewritten?): checked every change since the last commit"),
        _ => None,
    };
    let now: GatesFiles = read_gates_files(root)?;
    let turn = TurnState {
        start: match &kept {
            Some(kept) => kept.start.clone(),
            None => last_commit(root)?,
        },
        baselines: recorded.as_ref().map(|turn| turn.baselines.clone()).unwrap_or_default(),
        config: recorded.as_ref().map(|turn| turn.config.clone()).unwrap_or_else(|| now.clone()),
        checked: false,
        head: kept.as_ref().and_then(|kept| kept.head.clone()),
        at: kept.as_ref().and_then(|kept| kept.at),
        // What the earlier stops of the turn told the agent goes on, so its send-backs and waivers add up.
        send_backs: recorded.as_ref().and_then(|turn| turn.send_backs.clone()),
    };
    let shared = shared_dir(root);
    let there = read_there(session, &shared);
    let moved = match (&kept, &there) {
        (Some(kept), Some(there)) => moved_since(root, &Head { head: kept.head.clone(), at: kept.at }, there),
        _ => None,
    };
    let started = Instant::now();
    let end = working_tree(root)?;
    let since = changed_since(root, &turn.start, &end)?;
    // A file like the one a commit under HEAD holds came with that commit: the turn did not write it.
    let mut changed = since.clone();
    for commit in moved.iter().flat_map(|moved| &moved.under) {
        let unlike = changed_since(root, commit, &end)?;
        changed.retain(|file| unlike.contains(file));
    }
    // Code came with a commit, or left with one: the tree the turn started on no longer tells what the turn wrote.
    let elsewhere = moved.as_ref().is_some_and(|moved| moved.arrived || changed.len() < since.len());
    // Where a gate given the turn starts from: then, the commit that brought the code.
    let brought = moved.as_ref().filter(|_| elsewhere).and_then(|moved| moved.to.clone());
    let from = brought.unwrap_or_else(|| turn.start.clone());
    let of_turn = |gate: &Gate| {
        turn.baselines.iter().rev().find(|(name, _)| *name == gate.name).map(|(_, report)| report.clone())
    };
    // A report of code HEAD has left serves a gate whose lines name their file, to count the ones of the turn's files.
    let baselines = |gate: &Gate| if elsewhere && !names_files(gate) { None } else { of_turn(gate) };
    let config = gates_of(&turn.config)?;
    let missing = missing_tools(root, &config.gates);
    for gate in config.gates.iter().filter(|gate| gate.watch.is_some()) {
        keep_watch(root, gate)?;
    }
    let ready = runnable(&config.gates, &missing);
    let results = run_gates(root, &ready, &changed, &from, &baselines, Some(session), elsewhere)?;
    cache_reports(root, &end, &end_reports(&results, &baselines, elsewhere));
    write_turn(session, root, &TurnState { checked: true, ..turn.clone() })?;
    if let Some(there) = &there {
        let at = kept.as_ref().and_then(|kept| kept.at).unwrap_or_else(now_ms);
        write_there(session, &shared, &observed(root, there, at))?;
    }
    // A compared gate with no report from the turn start can only count its exit code, and a watch has none: a green it
    // did not earn is said.
    let uncompared = results
        .iter()
        .filter(|(gate, outcome)| outcome.is_some() && gate.compared && baselines(gate).is_none())
        .map(|(gate, _)| {
            let name = &gate.name;
            if of_turn(gate).is_some() {
                format!("{name} not compared: its report of the turn start is of the code HEAD left, and its lines name no file")
            } else if gate.watch.is_some() {
                format!("{name} not judged: no report from the turn start to compare its cycle with")
            } else {
                format!("{name} not compared: no report from the turn start, only its exit code counted")
            }
        });
    // Only a gate the turn concerned is named: one that would not have run anyway costs nothing to miss.
    let not_run = missing
        .iter()
        .filter(|(at, _)| !files_of(&config.gates[*at], &changed).is_empty())
        .map(|(at, why)| format!("{} not run: {why}", config.gates[*at].name));
    let mut notes: Vec<String> = start_note.map(str::to_string).into_iter().collect();
    if elsewhere {
        notes.push("HEAD moved during the turn to code it did not write: only what the turn wrote is checked".into());
    }
    notes.extend(config_note(&changed_gates_files(&turn.config, &now)));
    notes.extend(uncompared);
    notes.extend(refused_notes(&config.refused));
    notes.extend(not_run);
    Ok(checked_turn(changed, results, started, notes, config))
}

fn refused_notes(refused: &[(String, String)]) -> Vec<String> {
    refused.iter().map(|(name, why)| format!("{name} not run, its entry is wrong: {why}")).collect()
}

fn config_note(changed_files: &[String]) -> Vec<String> {
    if changed_files.is_empty() {
        return Vec::new();
    }
    vec![format!("the turn changed {}: checked with the gates as the turn started", changed_files.join(" and "))]
}
