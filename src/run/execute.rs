// Starts the command of a gate, and stops it when it runs out of time or prints too much.
use crate::command::{command_of, old_node, path_of, tool_env};
use crate::config::Gate;
use crate::helpers::PROMPT_REPLACED;
use crate::js::{strip_vt, trim};
use std::io::Read;
use std::process::{Command as Process, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const MAX_OUTPUT_MB: usize = 16;

pub(crate) struct Executed {
    pub ok: bool,
    pub output: String,
    pub ms: f64,
    pub timed_out: bool,
    /** The command was never started: it is missing, or the engine cannot resolve it. */
    pub cannot_start: bool,
    /** The code the command exited with, when it ran to its end. */
    pub exit_code: Option<i64>,
}

pub(crate) fn since(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

fn drain(mut stream: impl Read, pid: u32, too_much: Arc<AtomicBool>, killed: Arc<AtomicBool>) -> Vec<u8> {
    let mut read = Vec::new();
    let mut buffer = [0u8; 65536];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return read,
            Ok(count) => {
                if too_much.load(Ordering::SeqCst) {
                    continue;
                }
                read.extend_from_slice(&buffer[..count]);
                if read.len() > MAX_OUTPUT_MB * 1024 * 1024 {
                    too_much.store(true, Ordering::SeqCst);
                    killed.store(true, Ordering::SeqCst);
                    stop(pid as i32);
                }
            }
        }
    }
}

/** Starts the command of a gate in the folder given, the root or a project, found from that folder then the root. */
pub(crate) fn execute(root: &str, gate: &Gate, timeout_seconds: f64, args: &[String], cwd: &str) -> Executed {
    let started = Instant::now();
    let name = gate.run.first().map(String::as_str).unwrap_or_default();
    let cannot_start = |output: String| Executed {
        ok: false,
        output,
        ms: since(started),
        timed_out: false,
        cannot_start: true,
        exit_code: None,
    };
    // A gate that cannot start fails alone: the other gates of the turn still report.
    let command = match command_of(root, name, cwd) {
        Ok(command) => command,
        Err(error) => return cannot_start(error),
    };
    if let Some(why) = old_node(name, &command, &path_of(root, cwd)) {
        return cannot_start(why);
    }
    let mut process = Process::new(&command.file);
    process.args(&command.args).args(args).current_dir(cwd);
    process.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    process.envs(tool_env(root, cwd));
    if gate.prompt.as_ref().is_some_and(|prompt| prompt.replace) {
        process.env(PROMPT_REPLACED, "1");
    }
    let mut child = match process.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return cannot_start(command.missing),
        Err(error) => {
            let code =
                if error.kind() == std::io::ErrorKind::PermissionDenied { "EACCES".into() } else { error.to_string() };
            return Executed {
                ok: false,
                output: format!("exit code {code}, no output"),
                ms: since(started),
                timed_out: false,
                cannot_start: false,
                exit_code: None,
            };
        }
    };
    let pid = child.id();
    let too_much = Arc::new(AtomicBool::new(false));
    let killed = Arc::new(AtomicBool::new(false));
    // Left open for as long as the command runs, as the engine always left it.
    let stdin = child.stdin.take();
    let readers: Vec<_> = [
        child.stdout.take().map(|stream| Box::new(stream) as Box<dyn Read + Send>),
        child.stderr.take().map(|stream| Box::new(stream) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .map(|stream| {
        let (too_much, killed) = (too_much.clone(), killed.clone());
        std::thread::spawn(move || stream.map(|stream| drain(stream, pid, too_much, killed)).unwrap_or_default())
    })
    .collect();
    // Out of time, the command is stopped with every process it started: a helper waits on a tool of its own, which
    // went on running without it.
    let (done, wait) = mpsc::channel::<()>();
    let timer = {
        let killed = killed.clone();
        let limit = Duration::from_millis((timeout_seconds * 1000.0).ceil().max(0.0) as u64);
        std::thread::spawn(move || {
            if wait.recv_timeout(limit).is_err() {
                for started in started_by(pid as i32) {
                    stop(started);
                }
                if stop(pid as i32) {
                    killed.store(true, Ordering::SeqCst);
                }
            }
        })
    };
    let status = child.wait();
    let printed: Vec<Vec<u8>> = readers.into_iter().map(|reader| reader.join().unwrap_or_default()).collect();
    let _ = done.send(());
    let _ = timer.join();
    drop(stdin);
    let code = status.ok().and_then(|status| status.code()).map(i64::from);
    let too_much = too_much.load(Ordering::SeqCst);
    let killed = killed.load(Ordering::SeqCst);
    let error = too_much || code != Some(0);
    let said = format!("{}{}", String::from_utf8_lossy(&printed[0]), String::from_utf8_lossy(&printed[1]));
    let output = if too_much {
        format!(
            "Printed more than {MAX_OUTPUT_MB} MB: too much for the end of a turn. Make it quieter, or move it to CI."
        )
    } else if error && killed {
        out_of_time(timeout_seconds)
    } else {
        let said = cleaned(root, &said, cwd);
        if !said.is_empty() || !error {
            said
        } else {
            format!("exit code {}, no output", code.map(|code| code.to_string()).unwrap_or_else(|| "null".into()))
        }
    };
    Executed {
        ok: !error,
        output,
        ms: since(started),
        timed_out: error && killed && !too_much,
        cannot_start: false,
        exit_code: if error && !too_much { code } else { None },
    }
}

/** Every process the one given started, directly or not, where the machine has ps to list them. */
fn started_by(pid: i32) -> Vec<i32> {
    let Ok(listed) = Process::new("ps").args(["-A", "-o", "pid=,ppid="]).stdin(Stdio::null()).output() else {
        return Vec::new();
    };
    let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
    let mut children: Vec<(i32, i32)> = Vec::new();
    for line in listed.split('\n') {
        let mut words = line.split_whitespace().map(|word| word.parse::<i32>().unwrap_or(0));
        let (child, parent) = (words.next().unwrap_or(0), words.next().unwrap_or(0));
        if child != 0 && parent != 0 {
            children.push((parent, child));
        }
    }
    let mut found = Vec::new();
    let mut todo = vec![pid];
    while let Some(parent) = todo.pop() {
        let started: Vec<i32> = children.iter().filter(|(of, _)| *of == parent).map(|(_, child)| *child).collect();
        found.extend(&started);
        todo.extend(&started);
    }
    found
}

/** Asks a process to stop, and says whether it could be asked. */
fn stop(pid: i32) -> bool {
    pid > 1 && unsafe { libc::kill(pid, libc::SIGTERM) == 0 } // Never 0, 1 or less: those name whole groups of processes.
}

/**
 * What a tool printed, for the agent: some tools colour despite NO_COLOR, and absolute paths only cost it tokens. A
 * tool that ran in a project loses the path of that folder first, so its files read as the relative paths it prints.
 */
pub fn cleaned(root: &str, printed: &str, cwd: &str) -> String {
    let text = [cwd, root].iter().fold(strip_vt(printed), |text, dir| text.replace(&format!("{dir}/"), ""));
    trim(&text).to_string()
}

pub(crate) fn out_of_time(timeout_seconds: f64) -> String {
    format!("Out of time after {timeout_seconds} s, so not judged. Make it faster, or move it to CI.")
}
