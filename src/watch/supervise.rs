// The supervisor of a watch: the process that runs it, counts its cycles and stops it when its repo is idle.
use super::cycles::{Counted, Turned};
use super::folder::write_whole;
use crate::js::{changed_at, join, now_ms};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/** What the supervisor knows of the watch it runs. */
struct Supervised {
    folder: String,
    counted: Counted,
}

impl Supervised {
    fn count(&self) {
        let state = if self.counted.open { "open" } else { "closed" };
        write_whole(&join(&[&self.folder, "cycles"]), &format!("{} {state}", self.counted.opened));
    }

    fn read(&mut self, line: String) {
        match self.counted.read(line) {
            Turned::Nothing => {}
            Turned::Closed => self.count(),
            // The lines of a cycle are written before the count that tells a hook of them.
            Turned::Opened(cycle) => {
                write_whole(&join(&[&self.folder, "cycle"]), &cycle);
                self.count();
            }
        }
    }

    fn end(&self, code: i32) -> ! {
        write_whole(&join(&[&self.folder, "last"]), &self.counted.last.join("\n"));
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
    let supervised =
        Arc::new(Mutex::new(Supervised { folder: folder.clone(), counted: Counted::new(&word(2), &word(3)) }));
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
            state.counted.last.push(why);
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
