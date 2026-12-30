// Judges a turn on a cycle of the watch of a gate: asks the watch for one that read the files of the turn, and waits.
mod cycles;
mod delays;
mod folder;
mod kept;
mod settle;
mod start;
mod supervise;

pub use cycles::{Counted, Turned};
pub use delays::TURN_START_MS;
pub use folder::{end_session, keep_watch};
pub use settle::{Cycles, Look, State, Watched};
pub use start::start_watch;
pub use supervise::supervise;

use crate::compare::added_lines;
use crate::config::{Gate, Watch};
use crate::js::{Res, regex, test, unique};
use crate::outcome::Outcome;
use kept::Kept;
use settle::{Settled, settle};

/**
 * Judges a turn on a cycle of the watch of a gate that read the files of the turn the gate looks at: on its failed
 * lines, or for a compared gate, on the lines it added to the report of the turn start. No such cycle in the time of
 * the gate: out of time, neither green nor red, never judged on an older cycle. The watch then owes a cycle for these
 * files, which the next stop it answers asks for with its own. Only a stop pays that debt, never the report of a turn
 * start. A watch that stopped is a broken gate, with the last lines it printed.
 */
pub fn judge(
    watched: &dyn Watched,
    gate: &Gate,
    watch: &Watch,
    files: &[String],
    baseline: Option<&str>,
    elsewhere: bool,
) -> Res<Outcome> {
    let (lists, owed) = watched.owed();
    let asked = unique(files.iter().cloned().chain(owed));
    let settled = settle(watched, watch, &asked, gate.timeout_seconds * 1000.0)?;
    let name = gate.name.clone();
    match settled {
        Settled::Stopped(ms, output) => Ok(Outcome { name, ms, output, broken: true, ..Outcome::default() }),
        Settled::TimedOut(ms) => {
            watched.owe(files)?;
            let output = format!(
                "The watch opened no cycle for the turn within {} s, so not judged. Make it faster, or move it to CI.",
                gate.timeout_seconds
            );
            Ok(Outcome { name, ms, output, timed_out: true, ..Outcome::default() })
        }
        Settled::Cycle(ms, cycle) => {
            // Paid, less what a stop out of time meanwhile added: only the lists this stop asked for.
            watched.paid(&lists);
            let (ok, output) = judge_cycle(gate, watch, &cycle, baseline, &asked, elsewhere);
            Ok(Outcome { name, ms, ok, output, report: ok.then_some(cycle), ..Outcome::default() })
        }
    }
}

/** Judges a turn on the watch the engine keeps for the gate. */
pub fn judge_watch(
    session: &str,
    root: &str,
    gate: &Gate,
    watch: &Watch,
    files: &[String],
    baseline: Option<&str>,
    elsewhere: bool,
) -> Res<Outcome> {
    judge(&Kept::new(session, root, gate, watch), gate, watch, files, baseline, elsewhere)
}

/** The verdict of a cycle: its failed lines, or for a compared gate, the lines it added to the report of the turn start. */
fn judge_cycle(
    gate: &Gate,
    watch: &Watch,
    cycle: &str,
    baseline: Option<&str>,
    files: &[String],
    elsewhere: bool,
) -> (bool, String) {
    if gate.compared {
        return added_lines(gate, cycle, baseline, files, elsewhere);
    }
    let fails = watch.failed.as_deref().and_then(|pattern| regex(pattern).ok());
    let failed = cycle.split('\n').any(|line| fails.as_ref().is_some_and(|fails| test(fails, line)));
    (!failed, cycle.to_string())
}

/**
 * The report a compared watch gives the turn start: a cycle it opens once asked, in the time a prompt can wait.
 * Nothing when it does not, and the turn then counts nothing as new.
 */
pub fn report(watched: &dyn Watched, gate: &Gate, watch: &Watch) -> Res<Option<String>> {
    let limit = (gate.timeout_seconds * 1000.0).min(TURN_START_MS);
    Ok(match settle(watched, watch, &[], limit)? {
        Settled::Cycle(_, cycle) => Some(cycle),
        _ => None,
    })
}

/** The report the watch the engine keeps for a compared gate gives the turn start. */
pub fn watch_report(session: &str, root: &str, gate: &Gate, watch: &Watch) -> Res<Option<String>> {
    report(&Kept::new(session, root, gate, watch), gate, watch)
}
