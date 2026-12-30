// Starts the watch of a gate in the background, and starts it again when the files it lists as it starts changed.
use super::delays::{POLL_MS, STALE_START_MS, idle_ms, sleep};
use super::folder::{
    folder_of, leave_other_versions, lock_start, read_text, register, remove, state_of, stop, told, touch,
    unlock_start, write,
};
use super::settle::State;
use crate::command::{command_of, tool_env};
use crate::config::{Gate, Watch};
use crate::engine::program;
use crate::js::{Res, join, regex, test};
use crate::snapshot::Git;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

/**
 * Starts the watch of a gate in the background, unless it already runs, and records that the session uses it: it
 * outlives the hook that starts it, until no session uses it.
 */
pub fn start_watch(git: &dyn Git, session: &str, root: &str, gate: &Gate, watch: &Watch) -> Res<()> {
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
    let launched = if state_of(&folder) != State::Running { launch(git, &folder, root, watch) } else { Ok(()) };
    unlock_start(&folder);
    launched
}

/** The files of the repo the watch lists only as it starts, one per line. */
fn frozen_files(git: &dyn Git, root: &str, watch: &Watch) -> Res<String> {
    let Some(frozen) = &watch.frozen else { return Ok(String::new()) };
    let frozen = regex(frozen)?;
    Ok(git.list_files(root)?.into_iter().filter(|file| test(&frozen, file)).collect::<Vec<_>>().join("\n"))
}

fn launch(git: &dyn Git, folder: &str, root: &str, watch: &Watch) -> Res<()> {
    remove(&join(&[folder, "idle"]));
    // The first cycle of a watch reads every file there is: it owes a cycle for none.
    let _ = std::fs::remove_dir_all(join(&[folder, "owed"]));
    // What the watch before this one left of its cycles.
    for left in ["cycles", "cycle", "last"] {
        remove(&join(&[folder, left]));
    }
    let name = watch.run.first().map(String::as_str).unwrap_or_default();
    let command = command_of(root, name, root)?;
    // Listed before the watch starts: a file created in between counts as one it may not know, never the other way.
    write(&join(&[folder, "frozen"]), &frozen_files(git, root, watch)?)?;
    let log_file = join(&[folder, "output.log"]);
    let log = std::fs::File::create(&log_file).map_err(told(&log_file))?;
    let errors = log.try_clone().map_err(told(&log_file))?;
    // The supervisor is this program itself, run as one.
    let mut process = Command::new(program()?);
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

/**
 * Starts the watch again when a file it lists only as it starts was created or deleted since: its first cycle then
 * reads every file there is. Only one hook does, and only the watch it looked at: another session may be here too.
 */
pub(super) fn restart_on_frozen_change(
    git: &dyn Git,
    session: &str,
    root: &str,
    watch: &Watch,
    folder: &str,
) -> Res<()> {
    if watch.frozen.is_none() || state_of(folder) != State::Running {
        return Ok(());
    }
    let listed = join(&[folder, "frozen"]);
    if read_text(&listed) == frozen_files(git, root, watch)? || !lock_start(folder) {
        return Ok(());
    }
    let restarted = (|| -> Res<bool> {
        if state_of(folder) != State::Running || read_text(&listed) == frozen_files(git, root, watch)? {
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
            launch(git, folder, root, watch)?;
        }
        Ok(true)
    })();
    unlock_start(folder);
    if restarted? {
        register(folder, session)?;
    }
    Ok(())
}
