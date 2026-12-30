// The start of a session and of a turn: the watches started, the commit and the reports a turn is compared with.
use super::gates::at_once;
use super::tools::{missing_tools, runnable};
use crate::config::{Gate, gates_of, read_gates_files};
use crate::head::{Head, head_of, observed, there_of};
use crate::js::{Res, now_ms};
use crate::report_cache::{cache_reports, cached_reports};
use crate::run::whole_project;
use crate::snapshot::Git;
use crate::turn_state::{TurnState, read_there, read_turn, write_there, write_turn};
use crate::watch::{TURN_START_MS, kept, report, start_watch};

fn start_watches(git: &dyn Git, session: &str, root: &str, gates: &[Gate]) -> Res<()> {
    for gate in gates {
        if let Some(watch) = &gate.watch {
            start_watch(git, session, root, gate, watch)?;
        }
    }
    Ok(())
}

/** Starts the watches of the gates of a repo that are not running yet, so their first build runs before a turn. */
pub fn start_session(git: &dyn Git, session: &str, root: &str) -> Res<()> {
    let gates = gates_of(&read_gates_files(root)?)?.gates;
    start_watches(git, session, root, &runnable(&gates, &missing_tools(git, root, &gates)))
}

/**
 * Records the commit a turn starts from, and the reports its compared gates will compare with. After an interrupted
 * turn, the next one of the repo starts where it did, so its check also covers what the interrupted one changed.
 * Gives, gate by gate, the tools this machine misses to run the gates of the repo.
 */
pub fn start_turn(git: &dyn Git, session: &str, root: &str) -> Res<Vec<String>> {
    let config = read_gates_files(root)?;
    let gates = gates_of(&config)?.gates;
    let missing = missing_tools(git, root, &gates);
    let told: Vec<String> = missing.iter().map(|(at, why)| format!("{}: {why}", gates[*at].name)).collect();
    let ready = runnable(&gates, &missing);
    let compared: Vec<&Gate> = ready.iter().filter(|gate| gate.compared).collect();
    start_watches(git, session, root, &ready)?;
    let interrupted = read_turn(session, root);
    // The worktrees of a repo share its commits: what the session knows of them is of the repo, not of the folder.
    let shared = git.shared_dir(root);
    let there = read_there(session, &shared);
    if let Some(interrupted) = interrupted.filter(|turn| !turn.checked) {
        // What it committed so far stays the session's, and a commit older than this prompt is one a fetch may bring.
        if let Some(there) = &there {
            write_there(session, &shared, &observed(git, root, there, interrupted.at.unwrap_or_else(now_ms)))?;
        }
        write_turn(session, root, &TurnState { at: Some(now_ms()), ..interrupted })?;
        return Ok(told);
    }
    write_there(session, &shared, &there_of(git, root, there.as_ref()))?;
    let Head { head, at } = head_of(git, root);
    let (start, tree) = git.snapshot(root)?;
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
            Some(watch) => {
                report(&kept(git, session, root, gate, watch), gate, watch).map(|output| (output.is_some(), output))
            }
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
