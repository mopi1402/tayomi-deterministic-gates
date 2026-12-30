// The end of a turn: what the turn changed, judged with the gates and the reports it started with.
use super::gates::{Ran, Stop, run_gates};
use super::tools::{missing_tools, runnable};
use super::{CheckedTurn, checked_turn, refused_notes};
use crate::compare::names_files;
use crate::config::{Gate, GatesFiles, changed_gates_files, gates_of, read_gates_files};
use crate::head::{Head, moved_since, observed};
use crate::js::{Res, now_ms};
use crate::report_cache::cache_reports;
use crate::run::files_of;
use crate::snapshot::Git;
use crate::turn_state::{TurnState, read_there, read_turn, write_there, write_turn};
use crate::watch::keep_watch;
use std::time::Instant;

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
pub fn check_turn(git: &dyn Git, session: &str, root: &str) -> Res<CheckedTurn> {
    let recorded = read_turn(session, root);
    let kept = recorded.clone().filter(|turn| git.has_commit(root, &turn.start));
    let start_note = match (&recorded, &kept) {
        (None, _) => Some("no turn start recorded: checked every change since the last commit"),
        (_, None) => Some("turn start lost (history rewritten?): checked every change since the last commit"),
        _ => None,
    };
    let now: GatesFiles = read_gates_files(root)?;
    let turn = TurnState {
        start: match &kept {
            Some(kept) => kept.start.clone(),
            None => git.last_commit(root)?,
        },
        baselines: recorded.as_ref().map(|turn| turn.baselines.clone()).unwrap_or_default(),
        config: recorded.as_ref().map(|turn| turn.config.clone()).unwrap_or_else(|| now.clone()),
        checked: false,
        head: kept.as_ref().and_then(|kept| kept.head.clone()),
        at: kept.as_ref().and_then(|kept| kept.at),
        // What the earlier stops of the turn told the agent goes on, so its send-backs and waivers add up.
        send_backs: recorded.as_ref().and_then(|turn| turn.send_backs.clone()),
    };
    let shared = git.shared_dir(root);
    let there = read_there(session, &shared);
    let moved = match (&kept, &there) {
        (Some(kept), Some(there)) => moved_since(git, root, &Head { head: kept.head.clone(), at: kept.at }, there),
        _ => None,
    };
    let started = Instant::now();
    let end = git.working_tree(root)?;
    let since = git.changed_since(root, &turn.start, &end)?;
    // A file like the one a commit under HEAD holds came with that commit: the turn did not write it.
    let mut changed = since.clone();
    for commit in moved.iter().flat_map(|moved| &moved.under) {
        let unlike = git.changed_since(root, commit, &end)?;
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
    let missing = missing_tools(git, root, &config.gates);
    for gate in config.gates.iter().filter(|gate| gate.watch.is_some()) {
        keep_watch(root, gate)?;
    }
    let ready = runnable(&config.gates, &missing);
    let mut results = run_gates(git, root, &ready, &changed, &from, &baselines, Some(&Stop { session, elsewhere }))?;
    let uncompared = not_compared(&mut results, &baselines, &of_turn);
    cache_reports(root, &end, &end_reports(&results, &baselines, elsewhere));
    write_turn(session, root, &TurnState { checked: true, ..turn.clone() })?;
    if let Some(there) = &there {
        let at = kept.as_ref().and_then(|kept| kept.at).unwrap_or_else(now_ms);
        write_there(session, &shared, &observed(git, root, there, at))?;
    }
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

/**
 * A compared gate with no report from the turn start can only count its exit code, and a watch has none: a green it
 * did not earn is marked, and each such gate is said, with why it had no report.
 */
fn not_compared(
    results: &mut [Ran],
    baselines: &dyn Fn(&Gate) -> Option<String>,
    of_turn: &dyn Fn(&Gate) -> Option<String>,
) -> Vec<String> {
    let mut said = Vec::new();
    for (gate, outcome) in results {
        let Some(outcome) = outcome.as_mut().filter(|_| gate.compared && baselines(gate).is_none()) else { continue };
        outcome.not_compared = outcome.ok;
        let name = &gate.name;
        said.push(if of_turn(gate).is_some() {
            format!(
                "{name} not compared: its report of the turn start is of the code HEAD left, and its lines name no file"
            )
        } else if gate.watch.is_some() {
            format!("{name} not judged: no report from the turn start to compare its cycle with")
        } else {
            format!("{name} not compared: no report from the turn start, only its exit code counted")
        });
    }
    said
}

fn config_note(changed_files: &[String]) -> Vec<String> {
    if changed_files.is_empty() {
        return Vec::new();
    }
    vec![format!("the turn changed {}: checked with the gates as the turn started", changed_files.join(" and "))]
}
