// How the first word of a gate's command becomes a program to start, with what it runs in, and why it may be missing.
use crate::config::{ENGINE_PREFIX, Gate};
use crate::engine::{engine_script, program};
use crate::js::{Res, join, read_json_file, resolve};
use serde_json::Value;
use std::collections::HashMap;
use std::ffi::CString;
use std::process::{Command as Process, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/** Where a tool is looked up: the folder its command runs in, a project under `each`, then the root of the repo. */
fn homes<'a>(root: &'a str, dir: &'a str) -> Vec<&'a str> {
    if dir == root { vec![root] } else { vec![dir, root] }
}

/**
 * Set for every gate of a whole check, since a commit or not: no turn ends there, so nobody is kept from approving
 * their own change, and no waiver is read. A command that guards against the turn reads it to stand down.
 */
const NO_TURN: &str = "GATES_NO_TURN";
static WHOLE_CHECK: AtomicBool = AtomicBool::new(false);

/** Says that the gates run for a whole check, where no turn ends. */
pub fn whole_check() {
    WHOLE_CHECK.store(true, Ordering::SeqCst);
}

pub(crate) fn path_of(root: &str, dir: &str) -> String {
    let mut path: Vec<String> = homes(root, dir).iter().map(|home| join(&[home, "node_modules", ".bin"])).collect();
    path.extend(std::env::var("PATH").ok().filter(|path| !path.is_empty()));
    path.join(":")
}

/**
 * What a tool of a repo runs with: no colour, which some tools print anyway, and the commands of its node_modules
 * first on the PATH, as npx and the package managers run them, so that a tool finds the Node the repo pins. A tool
 * that runs in a project has the commands of that project before the ones of the root.
 */
pub fn tool_env(root: &str, dir: &str) -> Vec<(String, String)> {
    let mut env = vec![
        ("NO_COLOR".to_string(), "1".to_string()),
        ("FORCE_COLOR".to_string(), "0".to_string()),
        ("PATH".to_string(), path_of(root, dir)),
    ];
    if WHOLE_CHECK.load(Ordering::SeqCst) {
        env.push((NO_TURN.to_string(), "1".to_string()));
    }
    env
}

/** The Node a script runs on: the one the repo pins in its node_modules, as npx finds it, or the one on the PATH. */
fn repo_node(root: &str, dir: &str) -> String {
    homes(root, dir)
        .iter()
        .map(|home| join(&[home, "node_modules", ".bin", "node"]))
        .find(|node| executable(node, ""))
        .unwrap_or_else(|| "node".to_string())
}

/** How a gate's command starts: the program to execute, the arguments before the gate's own, and why it may be missing. */
#[derive(Clone, Debug)]
pub struct Command {
    pub file: String,
    pub args: Vec<String>,
    pub missing: String,
    /** Runs on Node as a script of the engine, which does nothing on a Node before 24.2. */
    pub needs_helper_node: bool,
}

// A script runs on the interpreter of its extension.
fn interpreter_of(root: &str, dir: &str, name: &str) -> Option<String> {
    if [".ts", ".js", ".mjs"].iter().any(|extension| name.ends_with(extension)) {
        return Some(repo_node(root, dir));
    }
    name.ends_with(".py").then(|| "python3".to_string())
}

/** The script of a package of the node_modules of a folder, or nothing when the folder does not have the package. */
fn package_script(home: &str, name: &str) -> Res<Option<String>> {
    let dir = resolve(&[home, "node_modules", name]);
    let Some(manifest) = read_json_file(&resolve(&[&dir, "package.json"])) else { return Ok(None) };
    let bin = manifest.as_object().and_then(|manifest| manifest.get("bin"));
    let script = match bin {
        Some(Value::String(script)) => Some(script.clone()),
        Some(Value::Object(commands)) => {
            let named = commands.get(name).filter(|script| !script.is_null());
            named.or_else(|| commands.values().next()).and_then(Value::as_str).map(str::to_string)
        }
        _ => None,
    };
    match script {
        Some(script) => Ok(Some(resolve(&[&dir, &script]))),
        None => Err(format!("{name} has no command.")),
    }
}

/**
 * Resolves the first word of a gate's command, in this order: a script of this engine under {engine}/, a script of the
 * repo by its extension, a package of the repo's node_modules, then a program: by its path in the repo, or by its name
 * on the PATH. For a command that runs in a project, a package and a program are looked up in the node_modules of the
 * project first, then in the ones of the root.
 */
pub fn command_of(root: &str, name: &str, dir: &str) -> Res<Command> {
    if let Some(script) = name.strip_prefix(ENGINE_PREFIX) {
        // The helpers were under src/ before 1.0.1: a gates file written then still names them there.
        let script = script.strip_prefix("src/").filter(|moved| moved.starts_with("helpers/")).unwrap_or(script);
        // A helper this program runs itself needs nothing installed: the gates of a repo with no Node name it.
        if let Some((_, helper)) = crate::helpers::BUILT_IN.iter().find(|(path, _)| *path == script) {
            let args = vec!["helper".to_string(), helper.to_string()];
            return Ok(Command { file: program()?, args, missing: String::new(), needs_helper_node: false });
        }
        // The helpers of the engine are scripts, where the engine itself is a program: only they need Node.
        let node = repo_node(root, dir);
        let missing = format!("{node} is not installed, and {name} needs it.");
        return Ok(Command { file: node, args: vec![engine_script(script)], missing, needs_helper_node: true });
    }
    if let Some(interpreter) = interpreter_of(root, dir, name) {
        let missing = format!("{interpreter} is not installed, and {name} needs it.");
        return Ok(Command {
            file: interpreter,
            args: vec![resolve(&[root, name])],
            missing,
            needs_helper_node: false,
        });
    }
    for home in homes(root, dir) {
        if let Some(script) = package_script(home, name)? {
            return Ok(Command {
                file: repo_node(root, dir),
                args: vec![script],
                missing: String::new(),
                needs_helper_node: false,
            });
        }
    }
    if name.contains('/') {
        let missing = format!("{name} does not exist.");
        return Ok(Command { file: resolve(&[root, name]), args: Vec::new(), missing, needs_helper_node: false });
    }
    Ok(Command {
        file: name.to_string(),
        args: Vec::new(),
        missing: format!("{name} is not installed: it is neither a package of node_modules nor a program on the PATH."),
        needs_helper_node: false,
    })
}

// A program by its path, or by its name on the PATH, where the system would execute it.
fn located(file: &str, path: &str) -> Option<String> {
    let candidates: Vec<String> = if file.starts_with('/') {
        vec![file.to_string()]
    } else {
        path.split(':').map(|dir| join(&[dir, file])).collect()
    };
    candidates.into_iter().find(|candidate| {
        CString::new(candidate.as_str()).is_ok_and(|path| unsafe { libc::access(path.as_ptr(), libc::X_OK) } == 0)
    })
}

fn executable(file: &str, path: &str) -> bool {
    located(file, path).is_some()
}

/** The Node the helpers of the engine need: they run on import.meta.main, which came with it. */
const HELPER_NODE: (u32, u32) = (24, 2);

/**
 * What each Node asked said, by its path: this process asks one once, whatever the count of its gates that run a
 * helper, and never again as long as it lives.
 */
static NODE_VERSIONS: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

/** How long a Node is given to say its version: it takes a few hundredths of a second, a busy machine a few tenths. */
const NODE_ANSWERS_WITHIN: Duration = Duration::from_secs(5);

/**
 * What a program prints when run with these words, or nothing when it cannot be run or has not ended in time: it is
 * then stopped. For a short answer only: what the program prints is read once it has ended.
 */
pub fn said_within(program: &str, args: &[&str], limit: Duration) -> Option<String> {
    let mut asked = Process::new(program);
    asked.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = asked.spawn().ok()?;
    let started = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if started.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Some(String::from_utf8_lossy(&child.wait_with_output().ok()?.stdout).into_owned())
}

/** The version a Node says it is, without the v it starts with, or nothing when it cannot be asked. */
fn node_version(node: &str, path: &str) -> Option<String> {
    let node = located(node, path)?;
    // Held while the Node answers: the gates of a check run at once, and the others wait for what the first is told.
    let mut versions = NODE_VERSIONS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let version = versions.get_or_insert_default().entry(node).or_insert_with_key(|node| {
        let said = said_within(node, &["--version"], NODE_ANSWERS_WITHIN)?.trim().to_string();
        Some(said.strip_prefix('v').unwrap_or(&said).to_string())
    });
    version.clone()
}

/**
 * Why a helper of the engine cannot run on the Node it would run on, or nothing when it can: before 24.2, it does
 * nothing and exits with 0, a green that judged nothing. A script of the repo is not asked: it runs on any Node.
 */
pub(crate) fn old_node(name: &str, command: &Command, path: &str) -> Option<String> {
    if !command.needs_helper_node {
        return None;
    }
    let version = node_version(&command.file, path)?;
    let mut numbers = version.split('.').map(|number| number.parse::<u32>().ok());
    let found = (numbers.next()??, numbers.next()??);
    let (major, minor) = HELPER_NODE;
    (found < HELPER_NODE).then(|| format!("{name} needs Node {major}.{minor} or later, {} is {version}.", command.file))
}

fn missing_program(root: &str, name: &str, dir: &str) -> Option<String> {
    let command = command_of(root, name, dir).ok()?;
    let path = path_of(root, dir);
    if !command.missing.is_empty() && !executable(&command.file, &path) {
        return Some(command.missing);
    }
    old_node(name, &command, &path)
}

/**
 * Why the program of a gate, or of its watch, cannot run on this machine, or nothing when they can: looked up as the
 * gate would start it, without starting it. A gate that runs in each project misses its program only when the root
 * and every project do: the folders of the projects are asked for when the root does not have it, never before.
 */
pub fn missing_tool(root: &str, gate: &Gate, projects: impl FnOnce() -> Vec<String>) -> Option<String> {
    let name = gate.run.first().map(String::as_str).unwrap_or_default();
    if let Some(why) = missing_program(root, name, root) {
        let found = projects().iter().any(|dir| missing_program(root, name, &join(&[root, dir])).is_none());
        return if found { None } else { Some(why) };
    }
    let watch = gate.watch.as_ref()?;
    missing_program(root, watch.run.first().map(String::as_str).unwrap_or_default(), root)
}
