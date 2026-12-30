// Asks a watch for a cycle that read the files of a turn, and waits for it: the watch, the files and the clock are
// behind an interface, so that the wait is tested with none of them.
use super::delays::{POLL_MS, RESYNC_MS, SYNC_TOUCHES};
use crate::config::Watch;
use crate::js::Res;

/** Whether a watch runs, has stopped on its own, was stopped by the engine, or was never started. */
#[derive(PartialEq, Clone, Copy, Debug)]
pub enum State {
    Running,
    Stopped,
    Idle,
    Absent,
}

/** The cycles of a watch since it started, as its supervisor counts them. */
pub struct Cycles {
    /** How many cycles the watch opened, the one its start opens left out. */
    pub opened: f64,
    /** Whether the last cycle is still open. */
    pub open: bool,
}

/** What a look at a watch finds: whether it runs, as which process, and where its cycles are. */
pub struct Look {
    pub state: State,
    /** The process of the watch, as recorded when it started, or nothing when it never did. */
    pub process: Option<String>,
    pub cycles: Cycles,
}

/**
 * The watch of a gate of a repo, with the files of the repo and the clock, as the wait for a cycle needs them: the one
 * the engine keeps, in a folder and a process, or the one of a test.
 */
pub trait Watched {
    /** The time, in milliseconds. */
    fn now_ms(&self) -> f64;
    fn wait(&self, ms: u64);
    /** Whether the repo has the file. */
    fn has(&self, file: &str) -> bool;
    /** Gives the files of the repo their date again, as a change of nothing else, for a watch that looks at their date. */
    fn touch(&self, files: &[String]);
    fn look(&self) -> Look;
    /** Starts the watch, unless it runs. */
    fn start(&self) -> Res<()>;
    /** Starts the watch again when a file it lists only as it starts was created or deleted since. */
    fn restart_on_frozen_change(&self) -> Res<()>;
    /** Records that the watch is in use, which keeps it from stopping for idleness. */
    fn keep(&self) -> Res<()>;
    /** The lines of the last cycle that ended. */
    fn cycle(&self) -> String;
    /** The last lines of a watch that stopped. */
    fn last_lines(&self) -> String;
    /** The files the watch owes a cycle for, with the lists that hold them. */
    fn owed(&self) -> (Vec<String>, Vec<String>);
    /** Records files the watch owes a cycle for. */
    fn owe(&self, files: &[String]) -> Res<()>;
    /** Removes the lists of owed files a cycle has paid. */
    fn paid(&self, lists: &[String]);
}

/** Where a watch is once it has answered, with the lines of the cycle that judges, or once it no longer can. */
pub(super) enum Settled {
    Cycle(f64, String),
    Stopped(f64, String),
    TimedOut(f64),
}

/**
 * Asks the watch of a gate for a cycle that read the files of the turn, and waits for it, with no guess on how long a
 * watch takes to see a change. Each round touches files, then waits for the watch to open a cycle after the touch,
 * which only a watch that saw the touch does:
 * 1. the sync file alone. The cycle that follows proves the watch now looks for changes, whoever made it open;
 * 2. the files of the turn, so that a change it missed reaches it, then the sync file;
 * 3. the sync file, once that cycle has closed: the cycle of round 2 may have been on its way before the touch, and
 *    this one opens after every change the watch then had waiting;
 * 4. the sync file once more, since the cycle it opens ends the one of round 3, the one that judges, whose last lines
 *    may come after the line that closes it.
 *
 * A watch that opens no cycle however often it is touched does not look at its sync file, and is said so. A watch no
 * hook started starts now, and so does one the engine stopped, for idleness or to start it again. One another session
 * starts again meanwhile is asked again from the first round.
 */
pub(super) fn settle(watched: &dyn Watched, watch: &Watch, files: &[String], limit_ms: f64) -> Res<Settled> {
    let started = watched.now_ms();
    let sync = watch.sync.clone();
    if !watched.has(&sync) {
        let stopped = format!("The watch cannot be asked for a cycle: its watch.sync, {sync}, does not exist.");
        return Ok(Settled::Stopped(0.0, stopped));
    }
    watched.restart_on_frozen_change()?;
    let turn: Vec<String> = files.iter().filter(|file| watched.has(file)).cloned().collect();
    let mut rounds: Vec<Vec<String>> = vec![vec![sync.clone()]];
    if !turn.is_empty() {
        rounds.push(turn.iter().cloned().chain([sync.clone()]).collect());
    }
    rounds.push(vec![sync.clone()]);
    rounds.push(vec![sync.clone()]);
    let mut asked: Option<String> = None;
    let mut round = 0;
    // The cycles the watch had opened when the round touched its files, when it last did, and how many times: none
    // before its first touch.
    let mut touched: Option<(f64, f64, u32)> = None;
    loop {
        let Look { state, process: running, cycles } = watched.look();
        if state == State::Absent || state == State::Idle {
            watched.start()?;
        }
        // Waiting on the watch is using it: it does not stop for idleness under a stop that waits.
        watched.keep()?;
        let ms = watched.now_ms() - started;
        if state == State::Stopped {
            let last = watched.last_lines();
            let stopped = if last.is_empty() {
                "The watch stopped, with no output.".to_string()
            } else {
                format!("The watch stopped. Its last lines:\n{last}")
            };
            return Ok(Settled::Stopped(ms, stopped));
        }
        if running != asked {
            asked = running;
            round = 0;
            touched = None;
        }
        match touched {
            None if state == State::Running => {
                // A round starts once the cycle before it has closed.
                if !cycles.open {
                    watched.touch(&rounds[round]);
                    touched = Some((cycles.opened, watched.now_ms(), 1));
                }
            }
            Some((opened, _, _)) if cycles.opened > opened => {
                // Written before the count of the cycle that ended it: the cycle read is that one, or a later one.
                if round == rounds.len() - 1 {
                    return Ok(Settled::Cycle(ms, watched.cycle()));
                }
                round += 1;
                touched = None;
                continue;
            }
            Some((opened, at, times)) if watched.now_ms() - at >= RESYNC_MS * 2f64.powi(times as i32 - 1) => {
                if times == SYNC_TOUCHES {
                    let stopped = format!(
                        "The watch opens no cycle when the date of its watch.sync, {sync}, changes: give it a file the watch rebuilds for, such as a source file it reads."
                    );
                    return Ok(Settled::Stopped(ms, stopped));
                }
                watched.touch(&rounds[round]);
                touched = Some((opened, watched.now_ms(), times + 1));
            }
            _ => {}
        }
        if ms >= limit_ms {
            return Ok(Settled::TimedOut(ms));
        }
        watched.wait(POLL_MS);
    }
}
