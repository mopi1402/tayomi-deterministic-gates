// A check: the gates run on what changed, since a turn started, since a commit, or on the whole repo.
mod end;
mod gates;
mod start;
mod tools;

pub use end::check_turn;
pub use start::{start_session, start_turn};

use crate::command::whole_check;
use crate::config::{Gate, Gates, Prompts, gates_of, read_gates_files};
use crate::js::Res;
use crate::outcome::Outcome;
use crate::run::files_of;
use crate::snapshot::{changed_since, commit_named, empty_commit, working_tree};
use gates::{Ran, run_gates};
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

fn refused_notes(refused: &[(String, String)]) -> Vec<String> {
    refused.iter().map(|(name, why)| format!("{name} not run, its entry is wrong: {why}")).collect()
}
