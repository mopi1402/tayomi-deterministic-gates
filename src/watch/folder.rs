// The folder a watch keeps outside the repo: its process, its cycles, the sessions that use it, the files it owes.
use super::delays::STALE_START_MS;
use super::settle::{Cycles, State};
use crate::config::Gate;
use crate::engine::engine_version;
use crate::js::{Res, changed_at, exists, join, now_ms, random_hex, sha16, tmpdir, unique, word_chars};

const PREFIX: &str = "gates-watch-";

pub(super) fn told(path: &str) -> impl Fn(std::io::Error) -> String + '_ {
    move |error| format!("{error}, {path}")
}

pub(super) fn write(path: &str, text: &str) -> Res<()> {
    std::fs::write(path, text).map_err(told(path))
}

pub(super) fn remove(path: &str) {
    let _ = std::fs::remove_file(path);
}

/** Records a prompt or a stop on the repo of a watch, which keeps it from stopping for idleness. */
pub(super) fn touch(folder: &str) -> Res<()> {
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
pub(super) fn folder_of(root: &str, gate: &Gate) -> String {
    join(&[&tmpdir(), &format!("{}{}", watches_of(root, gate), engine_version().unwrap_or_default())])
}

// A file per session that uses the watch: two hooks at once each write their own, and neither loses the other's.
fn session_file(folder: &str, session: &str) -> String {
    join(&[folder, "sessions", &word_chars(session)])
}

/** Records that the session uses the watch, and says whether it is the first time it does. */
pub(super) fn register(folder: &str, session: &str) -> Res<bool> {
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
pub(super) fn process_of(folder: &str) -> Option<String> {
    std::fs::read_to_string(join(&[folder, "pid"])).ok()
}

fn pid_of(recorded: &str) -> i32 {
    recorded.trim().parse::<i32>().unwrap_or(0)
}

/** Whether the watch runs, has stopped on its own, was stopped by the engine, or was never started. */
pub(super) fn state_of(folder: &str) -> State {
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
pub(super) fn lock_start(folder: &str) -> bool {
    let lock = join(&[folder, "starting"]);
    // Only a lock that is there and old is taken over: removing one on the word of a look that found none would remove
    // the lock another hook has just taken, and both would start a watch.
    let taken = changed_at(&lock);
    if taken != 0.0 && now_ms() as f64 - taken >= STALE_START_MS {
        remove(&lock);
    }
    std::fs::File::options().write(true).create_new(true).open(&lock).is_ok()
}

pub(super) fn unlock_start(folder: &str) {
    remove(&join(&[folder, "starting"]));
}

/**
 * The session leaves the watches other versions of the engine started for this gate of this repo, now that it uses
 * the one of this version. A session still on that version keeps its watch, and the watch of another repo, such as
 * another worktree, is not one of them.
 */
pub(super) fn leave_other_versions(session: &str, root: &str, gate: &Gate) {
    let tmp = tmpdir();
    let prefix = watches_of(root, gate);
    let own = format!("{prefix}{}", engine_version().unwrap_or_default());
    for entry in read_dir(&tmp) {
        if entry.starts_with(&prefix) && entry != own {
            leave(&join(&[&tmp, &entry]), session);
        }
    }
}

/**
 * The session no longer uses the watch, which stops once no session does: the watch and every process it started.
 * Its folder goes with it: nobody is left to read it, and the system empties its temporary folder late, or never.
 */
fn leave(folder: &str, session: &str) {
    remove(&session_file(folder, session));
    if read_dir(&join(&[folder, "sessions"])).is_empty() {
        stop(folder);
        let _ = std::fs::remove_dir_all(folder);
    }
}

// A watch whose supervisor has written nothing yet is in the cycle its start opens.
pub(super) fn cycles_of(folder: &str) -> Cycles {
    let text = read_text(&join(&[folder, "cycles"]));
    let mut words = text.split(' ');
    let opened = words.next().unwrap_or_default().trim();
    let opened = if opened.is_empty() { 0.0 } else { opened.parse::<f64>().unwrap_or(f64::NAN) };
    Cycles { opened, open: words.next() != Some("closed") }
}

pub(super) fn read_text(path: &str) -> String {
    std::fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
}

/** Writes a file at once, so that a hook reading it never finds half of it. */
pub(super) fn write_whole(path: &str, text: &str) {
    let new = format!("{path}.new");
    if std::fs::write(&new, text).is_ok() {
        let _ = std::fs::rename(&new, path);
    }
}

/**
 * The files the watch owes a cycle for: the ones of the stops it was out of time for, which no cycle is known to have
 * read. Each such stop writes a list of its own, so two sessions never lose the files of each other.
 */
pub(super) fn owed_files(folder: &str) -> (Vec<String>, Vec<String>) {
    let owed = join(&[folder, "owed"]);
    let lists: Vec<String> = read_dir(&owed).iter().map(|name| join(&[&owed, name])).collect();
    let files = lists.iter().flat_map(|list| {
        read_text(list).split('\0').filter(|file| !file.is_empty()).map(str::to_string).collect::<Vec<_>>()
    });
    let files = unique(files);
    (lists, files)
}

pub(super) fn owe(folder: &str, files: &[String]) -> Res<()> {
    let owed = join(&[folder, "owed"]);
    std::fs::create_dir_all(&owed).map_err(told(&owed))?;
    write(&join(&[&owed, &random_hex(16)]), &files.join("\0"))
}

fn read_dir(folder: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    entries.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect()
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

pub(super) fn stop(folder: &str) {
    if state_of(folder) != State::Running {
        return;
    }
    let pid = process_of(folder).map(|recorded| pid_of(&recorded)).unwrap_or(0);
    if pid != 0 {
        unsafe { libc::kill(-pid, libc::SIGTERM) };
    }
}
