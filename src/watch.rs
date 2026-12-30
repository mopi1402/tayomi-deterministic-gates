use crate::config::{Gate, Watch};
use crate::js::{
    Res, changed_at, exists, join, now_ms, random_hex, regex, sha16, test, tmpdir, trim_end, unique, word_chars,
};
use crate::run::{Outcome, added_lines, cleaned, command_of, engine_version, tool_env};
use crate::snapshot::list_files;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

// A watch that has not opened a cycle this long after the engine touched its sync file is touched again: it may look
// for changes only once its first cycle is over, as Angular and tsc do, and never see a touch made before. Each wait
// is twice the one before. The wait changes no verdict, which only ever comes from a cycle the watch opened after a
// touch. The tests of the engine shorten it.
const RESYNC_MS: f64 = 1000.0;
// A watch that opens no cycle after this many touches, 31 s after the first, does not look at its sync file.
const SYNC_TOUCHES: u32 = 5;
const POLL_MS: u64 = 100;
// What a watch that stopped leaves the agent: enough to see the error, not the whole history of the session.
const LAST_LINES: usize = 20;
// A prompt waits this long at most for the reports of its compared gates, under the 60 s its hook has.
pub const TURN_START_MS: f64 = 45_000.0;

const PREFIX: &str = "gates-watch-";
// A start that holds its lock longer than this died on the way: the next hook takes the lock over.
const STALE_START_MS: f64 = 10_000.0;
// A watch stops by itself after this long without a prompt nor a stop on its repo, as for a session left open.
const IDLE_MS: f64 = 30.0 * 60.0 * 1000.0;

fn number_of(name: &str, otherwise: f64) -> f64 {
    let said = std::env::var(name).ok().and_then(|value| value.trim().parse::<f64>().ok());
    said.filter(|value| *value != 0.0 && !value.is_nan()).unwrap_or(otherwise)
}

fn idle_ms() -> f64 {
    number_of("GATES_WATCH_IDLE_MS", IDLE_MS)
}

fn resync_ms() -> f64 {
    number_of("GATES_WATCH_RESYNC_MS", RESYNC_MS)
}

fn told(path: &str) -> impl Fn(std::io::Error) -> String + '_ {
    move |error| format!("{error}, {path}")
}

fn write(path: &str, text: &str) -> Res<()> {
    std::fs::write(path, text).map_err(told(path))
}

fn remove(path: &str) {
    let _ = std::fs::remove_file(path);
}

/** Records a prompt or a stop on the repo of a watch, which keeps it from stopping for idleness. */
fn touch(folder: &str) -> Res<()> {
    write(&join(&[folder, "activity"]), "")
}

/** Records a stop on the repo of the watch of a gate, if it has one, whether the stop judges it or not. */
pub fn keep_watch(root: &str, gate: &Gate) -> Res<()> {
    let folder = folder_of(root, gate);
    if exists(&folder) { touch(&folder) } else { Ok(()) }
}

// What the folders of the watches of a gate of a repo start with, whatever version of the engine started them.
fn watches_of(root: &str, gate: &Gate) -> String {
    format!("{PREFIX}{}-", sha16(&format!("{root}\0{}", gate.name)))
}

/**
 * Where a watch keeps its process, its output and the sessions that use it, outside the repo: one per repo, gate and
 * engine version, since a helper of the engine may print its cycles otherwise from one version to the next.
 */
fn folder_of(root: &str, gate: &Gate) -> String {
    join(&[&tmpdir(), &format!("{}{}", watches_of(root, gate), engine_version().unwrap_or_default())])
}

// A file per session that uses the watch: two hooks at once each write their own, and neither loses the other's.
fn session_file(folder: &str, session: &str) -> String {
    join(&[folder, "sessions", &word_chars(session)])
}

/** Records that the session uses the watch, and says whether it is the first time it does. */
fn register(folder: &str, session: &str) -> Res<bool> {
    let file = session_file(folder, session);
    if exists(&file) {
        return Ok(false);
    }
    let sessions = join(&[folder, "sessions"]);
    std::fs::create_dir_all(&sessions).map_err(told(&sessions))?;
    write(&file, "")?;
    Ok(true)
}

/** The process of the watch, as the engine recorded it when it started it, or nothing when it never did. */
fn process_of(folder: &str) -> Option<String> {
    std::fs::read_to_string(join(&[folder, "pid"])).ok()
}

#[derive(PartialEq, Clone, Copy)]
enum State {
    Running,
    Stopped,
    Idle,
    Absent,
}

fn pid_of(recorded: &str) -> i32 {
    recorded.trim().parse::<i32>().unwrap_or(0)
}

/** Whether the watch runs, has stopped on its own, was stopped by the engine, or was never started. */
fn state_of(folder: &str) -> State {
    let Some(recorded) = process_of(folder) else { return State::Absent };
    let pid = pid_of(&recorded);
    if pid == 0 {
        return State::Stopped;
    }
    if unsafe { libc::kill(pid, 0) } == 0 {
        State::Running
    } else if exists(&join(&[folder, "idle"])) {
        State::Idle
    } else {
        State::Stopped
    }
}

// Two hooks at once, such as two sessions starting, start one watch: only the one that holds the lock does.
fn lock_start(folder: &str) -> bool {
    let lock = join(&[folder, "starting"]);
    // Only a lock that is there and old is taken over: removing one on the word of a look that found none would remove
    // the lock another hook has just taken, and both would start a watch.
    let taken = changed_at(&lock);
    if taken != 0.0 && now_ms() as f64 - taken >= STALE_START_MS {
        remove(&lock);
    }
    std::fs::File::options().write(true).create_new(true).open(&lock).is_ok()
}

fn unlock_start(folder: &str) {
    remove(&join(&[folder, "starting"]));
}

/**
 * Starts the watch of a gate in the background, unless it already runs, and records that the session uses it: it
 * outlives the hook that starts it, until no session uses it.
 */
pub fn start_watch(session: &str, root: &str, gate: &Gate, watch: &Watch) -> Res<()> {
    let folder = folder_of(root, gate);
    std::fs::create_dir_all(&folder).map_err(told(&folder))?;
    touch(&folder)?;
    // The sessions of a watch that starts again still use it.
    if register(&folder, session)? {
        leave_other_versions(session, root, gate);
    }
    if state_of(&folder) == State::Running || !lock_start(&folder) {
        return Ok(());
    }
    // Another hook may have started it between the look above and the lock.
    let launched = if state_of(&folder) != State::Running { launch(&folder, root, watch) } else { Ok(()) };
    unlock_start(&folder);
    launched
}

/**
 * The session leaves the watches other versions of the engine started for this gate of this repo, now that it uses
 * the one of this version. A session still on that version keeps its watch, and the watch of another repo, such as
 * another worktree, is not one of them.
 */
fn leave_other_versions(session: &str, root: &str, gate: &Gate) {
    let tmp = tmpdir();
    let prefix = watches_of(root, gate);
    let own = format!("{prefix}{}", engine_version().unwrap_or_default());
    for entry in read_dir(&tmp) {
        if entry.starts_with(&prefix) && entry != own {
            leave(&join(&[&tmp, &entry]), session);
        }
    }
}

/** The session no longer uses the watch, which stops once no session does: the watch and every process it started. */
fn leave(folder: &str, session: &str) {
    remove(&session_file(folder, session));
    if read_dir(&join(&[folder, "sessions"])).is_empty() {
        stop(folder);
    }
}

/** The files of the repo the watch lists only as it starts, one per line. */
fn frozen_files(root: &str, watch: &Watch) -> Res<String> {
    let Some(frozen) = &watch.frozen else { return Ok(String::new()) };
    let frozen = regex(frozen)?;
    Ok(list_files(root)?.into_iter().filter(|file| test(&frozen, file)).collect::<Vec<_>>().join("\n"))
}

fn launch(folder: &str, root: &str, watch: &Watch) -> Res<()> {
    remove(&join(&[folder, "idle"]));
    // The first cycle of a watch reads every file there is: it owes a cycle for none.
    let _ = std::fs::remove_dir_all(join(&[folder, "owed"]));
    // What the watch before this one left of its cycles.
    for left in ["cycles", "cycle", "last"] {
        remove(&join(&[folder, left]));
    }
    let name = watch.run.first().map(String::as_str).unwrap_or_default();
    let command = command_of(root, name, root)?;
    // The supervisor is this program itself, run as one.
    let supervisor = match SUPERVISOR.get() {
        Some(program) => program.clone(),
        None => std::env::current_exe().map_err(|error| error.to_string())?,
    };
    // Listed before the watch starts: a file created in between counts as one it may not know, never the other way.
    write(&join(&[folder, "frozen"]), &frozen_files(root, watch)?)?;
    let log_file = join(&[folder, "output.log"]);
    let log = std::fs::File::create(&log_file).map_err(told(&log_file))?;
    let errors = log.try_clone().map_err(told(&log_file))?;
    let mut process = Command::new(supervisor);
    process.arg("supervise").arg(folder).arg(idle_ms().to_string()).arg(&watch.cycle_start).arg(&watch.cycle_end);
    process.arg(&command.file).args(&command.args).args(&watch.run[1..]);
    process.current_dir(root).stdin(Stdio::null()).stdout(log).stderr(errors).envs(tool_env(root, root));
    // It leads a session of its own, so it outlives the hook, and stopping its group stops the tools under it.
    unsafe {
        process.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let pid = match process.spawn() {
        Ok(mut child) => {
            let pid = child.id().to_string();
            // Waited for, as Node does for the processes it starts: one that has exited and that nobody waited for
            // still answers a signal, so a watch that stopped would read as one that runs.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            pid
        }
        Err(_) => String::new(),
    };
    write(&join(&[folder, "pid"]), &pid)
}

/** The cycles of a watch since it started, as its supervisor counts them. */
struct Cycles {
    /** How many cycles the watch opened, the one its start opens left out. */
    opened: f64,
    /** Whether the last cycle is still open. */
    open: bool,
}

// A watch whose supervisor has written nothing yet is in the cycle its start opens.
fn cycles_of(folder: &str) -> Cycles {
    let text = read_text(&join(&[folder, "cycles"]));
    let mut words = text.split(' ');
    let opened = words.next().unwrap_or_default().trim();
    let opened = if opened.is_empty() { 0.0 } else { opened.parse::<f64>().unwrap_or(f64::NAN) };
    Cycles { opened, open: words.next() != Some("closed") }
}

/** Gives the files their date again, as a change of nothing else, for a watch that looks at their date. */
fn touch_again(paths: &[String]) {
    let now = SystemTime::now();
    let times = std::fs::FileTimes::new().set_accessed(now).set_modified(now);
    for path in paths {
        let _ = std::fs::File::open(path).and_then(|file| file.set_times(times));
    }
}

fn read_text(path: &str) -> String {
    std::fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
}

/** Writes a file at once, so that a hook reading it never finds half of it. */
fn write_whole(path: &str, text: &str) {
    let new = format!("{path}.new");
    if std::fs::write(&new, text).is_ok() {
        let _ = std::fs::rename(&new, path);
    }
}

/** Where a watch is once it has answered, with the lines of the cycle that judges, or once it no longer can. */
enum Settled {
    Cycle(f64, String),
    Stopped(f64, String),
    TimedOut(f64),
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/**
 * Starts the watch again when a file it lists only as it starts was created or deleted since: its first cycle then
 * reads every file there is. Only one hook does, and only the watch it looked at: another session may be here too.
 */
fn restart_on_frozen_change(session: &str, root: &str, watch: &Watch, folder: &str) -> Res<()> {
    if watch.frozen.is_none() || state_of(folder) != State::Running {
        return Ok(());
    }
    let listed = join(&[folder, "frozen"]);
    if read_text(&listed) == frozen_files(root, watch)? || !lock_start(folder) {
        return Ok(());
    }
    let restarted = (|| -> Res<bool> {
        if state_of(folder) != State::Running || read_text(&listed) == frozen_files(root, watch)? {
            return Ok(false);
        }
        // Stopped by the engine, so that another session waiting on the watch does not take it for one that broke.
        write(&join(&[folder, "idle"]), "")?;
        stop(folder);
        let mut waited = 0.0;
        while state_of(folder) == State::Running && waited < STALE_START_MS / 2.0 {
            sleep(POLL_MS);
            waited += POLL_MS as f64;
        }
        if state_of(folder) != State::Running {
            launch(folder, root, watch)?;
        }
        Ok(true)
    })();
    unlock_start(folder);
    if restarted? {
        register(folder, session)?;
    }
    Ok(())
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
fn settle(session: &str, root: &str, gate: &Gate, watch: &Watch, files: &[String], limit_ms: f64) -> Res<Settled> {
    let started = Instant::now();
    let folder = folder_of(root, gate);
    let sync = join(&[root, &watch.sync]);
    if !exists(&sync) {
        let stopped = format!("The watch cannot be asked for a cycle: its watch.sync, {}, does not exist.", watch.sync);
        return Ok(Settled::Stopped(0.0, stopped));
    }
    restart_on_frozen_change(session, root, watch, &folder)?;
    let turn: Vec<String> = files.iter().map(|file| join(&[root, file])).filter(|path| exists(path)).collect();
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
    let mut touched: Option<(f64, i64, u32)> = None;
    loop {
        let state = state_of(&folder);
        if state == State::Absent || state == State::Idle {
            start_watch(session, root, gate, watch)?;
        }
        // Waiting on the watch is using it: it does not stop for idleness under a stop that waits.
        touch(&folder)?;
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        if state == State::Stopped {
            // Read once the watch is known stopped, so its last lines are in: the ones its supervisor kept, or what the
            // supervisor itself printed when it broke.
            let kept = read_text(&join(&[&folder, "last"]));
            let printed = if kept.is_empty() { read_text(&join(&[&folder, "output.log"])) } else { kept };
            let lines: Vec<&str> = trim_end(&printed).split('\n').collect();
            let last = cleaned(root, &lines[lines.len().saturating_sub(LAST_LINES)..].join("\n"), root);
            let stopped = if last.is_empty() {
                "The watch stopped, with no output.".to_string()
            } else {
                format!("The watch stopped. Its last lines:\n{last}")
            };
            return Ok(Settled::Stopped(ms, stopped));
        }
        let running = process_of(&folder);
        if running != asked {
            asked = running;
            round = 0;
            touched = None;
        }
        let cycles = cycles_of(&folder);
        match touched {
            None if state == State::Running => {
                // A round starts once the cycle before it has closed.
                if !cycles.open {
                    touch_again(&rounds[round]);
                    touched = Some((cycles.opened, now_ms(), 1));
                }
            }
            Some((opened, _, _)) if cycles.opened > opened => {
                // Written before the count of the cycle that ended it: the cycle read is that one, or a later one.
                if round == rounds.len() - 1 {
                    return Ok(Settled::Cycle(ms, cleaned(root, &read_text(&join(&[&folder, "cycle"])), root)));
                }
                round += 1;
                touched = None;
                continue;
            }
            Some((opened, at, times)) if (now_ms() - at) as f64 >= resync_ms() * 2f64.powi(times as i32 - 1) => {
                if times == SYNC_TOUCHES {
                    let stopped = format!(
                        "The watch opens no cycle when the date of its watch.sync, {}, changes: give it a file the watch rebuilds for, such as a source file it reads.",
                        watch.sync
                    );
                    return Ok(Settled::Stopped(ms, stopped));
                }
                touch_again(&rounds[round]);
                touched = Some((opened, now_ms(), times + 1));
            }
            _ => {}
        }
        if ms >= limit_ms {
            return Ok(Settled::TimedOut(ms));
        }
        sleep(POLL_MS);
    }
}

/**
 * The files the watch owes a cycle for: the ones of the stops it was out of time for, which no cycle is known to have
 * read. Each such stop writes a list of its own, so two sessions never lose the files of each other.
 */
fn owed_files(folder: &str) -> (Vec<String>, Vec<String>) {
    let owed = join(&[folder, "owed"]);
    let lists: Vec<String> = read_dir(&owed).iter().map(|name| join(&[&owed, name])).collect();
    let files = lists.iter().flat_map(|list| {
        read_text(list).split('\0').filter(|file| !file.is_empty()).map(str::to_string).collect::<Vec<_>>()
    });
    let files = unique(files);
    (lists, files)
}

fn owe(folder: &str, files: &[String]) -> Res<()> {
    let owed = join(&[folder, "owed"]);
    std::fs::create_dir_all(&owed).map_err(told(&owed))?;
    write(&join(&[&owed, &random_hex(16)]), &files.join("\0"))
}

fn read_dir(folder: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    entries.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect()
}

/**
 * Judges a turn on a cycle of the watch of a gate that read the files of the turn the gate looks at: on its failed
 * lines, or for a compared gate, on the lines it added to the report of the turn start. No such cycle in the time of
 * the gate: out of time, neither green nor red, never judged on an older cycle. The watch then owes a cycle for these
 * files, which the next stop it answers asks for with its own. Only a stop pays that debt, never the report of a turn
 * start. A watch that stopped is a broken gate, with the last lines it printed.
 */
pub fn judge_watch(
    session: &str,
    root: &str,
    gate: &Gate,
    watch: &Watch,
    files: &[String],
    baseline: Option<&str>,
    elsewhere: bool,
) -> Res<Outcome> {
    let folder = folder_of(root, gate);
    let (lists, owed) = owed_files(&folder);
    let asked = unique(files.iter().cloned().chain(owed));
    let settled = settle(session, root, gate, watch, &asked, gate.timeout_seconds * 1000.0)?;
    let name = gate.name.clone();
    match settled {
        Settled::Stopped(ms, output) => Ok(Outcome { name, ms, output, broken: true, ..Outcome::default() }),
        Settled::TimedOut(ms) => {
            owe(&folder, files)?;
            let output = format!(
                "The watch opened no cycle for the turn within {} s, so not judged. Make it faster, or move it to CI.",
                gate.timeout_seconds
            );
            Ok(Outcome { name, ms, output, timed_out: true, ..Outcome::default() })
        }
        Settled::Cycle(ms, cycle) => {
            // Paid, less what a stop out of time meanwhile added: only the lists this stop asked for.
            for list in lists {
                remove(&list);
            }
            let (ok, output) = judge_cycle(gate, watch, &cycle, baseline, &asked, elsewhere);
            Ok(Outcome { name, ms, ok, output, report: ok.then_some(cycle), ..Outcome::default() })
        }
    }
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
pub fn watch_report(session: &str, root: &str, gate: &Gate, watch: &Watch) -> Res<Option<String>> {
    let limit = (gate.timeout_seconds * 1000.0).min(TURN_START_MS);
    Ok(match settle(session, root, gate, watch, &[], limit)? {
        Settled::Cycle(_, cycle) => Some(cycle),
        _ => None,
    })
}

/** Stops each watch the session was the last to use, in any repo: the watch and every process it started. */
pub fn end_session(session: &str) {
    let tmp = tmpdir();
    for entry in read_dir(&tmp) {
        if !entry.starts_with(PREFIX) {
            continue;
        }
        let folder = join(&[&tmp, &entry]);
        if exists(&session_file(&folder, session)) {
            leave(&folder, session);
        }
    }
}

fn stop(folder: &str) {
    if state_of(folder) != State::Running {
        return;
    }
    let pid = process_of(folder).map(|recorded| pid_of(&recorded)).unwrap_or(0);
    if pid != 0 {
        unsafe { libc::kill(-pid, libc::SIGTERM) };
    }
}

/** What the supervisor knows of the watch it runs. */
struct Supervised {
    folder: String,
    opens: regress::Regex,
    closes: regress::Regex,
    opened: u64,
    open: bool,
    /** The lines of the cycle in progress, less the ones that say it opened, which tell the agent nothing. */
    lines: Vec<String>,
    /** What a watch that stopped leaves the agent. */
    last: Vec<String>,
}

impl Supervised {
    fn count(&self) {
        let state = if self.open { "open" } else { "closed" };
        write_whole(&join(&[&self.folder, "cycles"]), &format!("{} {state}", self.opened));
    }

    // The start of the watch opens the first cycle, and lines after the one that closes a cycle still belong to it. A
    // line that opens a cycle while one is open belongs to that one: Angular says it rebuilds as it starts to, and
    // again once it has, and counting both would end a cycle before its first line.
    fn read(&mut self, line: String) {
        self.last.push(line.clone());
        if self.last.len() > LAST_LINES {
            self.last.remove(0);
        }
        let opens = test(&self.opens, &line);
        if test(&self.closes, &line) {
            if self.open {
                self.open = false;
                self.count();
            }
        } else if !self.open && opens {
            // Nothing is printed in a cycle any more once the next one has opened: its lines are whole, and written
            // before the count that tells a hook of them.
            write_whole(&join(&[&self.folder, "cycle"]), &self.lines.join("\n"));
            self.lines.clear();
            self.opened += 1;
            self.open = true;
            self.count();
        }
        if !opens {
            self.lines.push(line);
        }
    }

    fn end(&self, code: i32) -> ! {
        write_whole(&join(&[&self.folder, "last"]), &self.last.join("\n"));
        std::process::exit(code);
    }
}

// The lines of a stream, as Node reads them: ended by a line feed, a carriage return, or both.
fn each_line(mut stream: impl Read, mut read: impl FnMut(String)) {
    let mut line: Vec<u8> = Vec::new();
    let mut after_return = false;
    let mut buffer = [0u8; 65536];
    loop {
        let count = match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(count) => count,
        };
        for byte in &buffer[..count] {
            match byte {
                b'\n' if after_return => after_return = false,
                b'\n' | b'\r' => {
                    after_return = *byte == b'\r';
                    read(String::from_utf8_lossy(&line).into_owned());
                    line.clear();
                }
                other => {
                    after_return = false;
                    line.push(*other);
                }
            }
        }
    }
    if !line.is_empty() {
        read(String::from_utf8_lossy(&line).into_owned());
    }
}

/**
 * The supervisor of a watch, which this program runs as when the engine starts one: it runs the watch and stops it
 * with every process it started once its repo has had no prompt nor stop for the idle delay. Started in a session of
 * its own, it leads a process group, so stopping the group stops the watch and the tools under it. It counts the
 * cycles of the watch as it prints them, and keeps only the lines a hook reads.
 */
pub fn supervise(args: &[String]) -> ! {
    let word = |at: usize| args.get(at).cloned().unwrap_or_default();
    let folder = word(0);
    let idle = word(1).trim().parse::<f64>().unwrap_or(f64::NAN);
    let pattern = |text: String| regex(&text).unwrap_or_else(|_| regex("(?!)").expect("a pattern"));
    let supervised = Arc::new(Mutex::new(Supervised {
        folder: folder.clone(),
        opens: pattern(word(2)),
        closes: pattern(word(3)),
        opened: 0,
        open: true,
        lines: Vec::new(),
        last: Vec::new(),
    }));
    let state = || supervised.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let file = word(4);
    let mut command = Command::new(&file);
    command.args(args.iter().skip(5)).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    state().count();
    let mut watch = match command.spawn() {
        Ok(watch) => watch,
        Err(error) => {
            let why = if error.kind() == std::io::ErrorKind::NotFound {
                format!("spawn {file} ENOENT")
            } else {
                format!("spawn {file}: {error}")
            };
            let mut state = state();
            state.last.push(why);
            state.end(1);
        }
    };
    {
        let folder = folder.clone();
        std::thread::spawn(move || {
            let every = (idle / 4.0).clamp(1.0, 10_000.0);
            loop {
                std::thread::sleep(Duration::from_millis(if every.is_nan() { 1 } else { every as u64 }));
                if (now_ms() as f64 - changed_at(&join(&[&folder, "activity"]))) < idle {
                    continue;
                }
                let _ = std::fs::write(join(&[&folder, "idle"]), "");
                unsafe { libc::kill(-(std::process::id() as i32), libc::SIGTERM) };
            }
        });
    }
    let readers: Vec<_> = [
        watch.stdout.take().map(|stream| Box::new(stream) as Box<dyn Read + Send>),
        watch.stderr.take().map(|stream| Box::new(stream) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .map(|stream| {
        let supervised = supervised.clone();
        std::thread::spawn(move || {
            each_line(stream, |line| supervised.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).read(line));
        })
    })
    .collect();
    for reader in readers {
        let _ = reader.join();
    }
    let code = watch.wait().ok().and_then(|status| status.code()).unwrap_or(1);
    state().end(code)
}

/** The program run as the supervisor of a watch, when it is not the running one: a test runs as its own program. */
pub static SUPERVISOR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
