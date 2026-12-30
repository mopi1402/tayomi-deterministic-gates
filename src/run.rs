use crate::config::{DIRS, ENGINE_PREFIX, FILES, Gate, TURN};
use crate::js::{Res, join, read_json_file, regex, resolve, strip_vt, test, trim};
use crate::projects::Project;
use serde_json::Value;
use std::collections::HashMap;
use std::ffi::CString;
use std::io::Read;
use std::process::{Command as Process, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub name: String,
    pub ok: bool,
    pub ms: f64,
    pub output: String,
    pub report: Option<String>,
    /** Stopped for lack of time: neither green nor red, since nobody knows what it would have said. */
    pub timed_out: bool,
    /**
     * The gate did not report: its command is missing or broke, its watch stopped. It still fails the turn, but the
     * agent is told to repair it.
     */
    pub broken: bool,
    /** For a gate that runs in each project: the folders of the ones it failed in, the root of the repo left out. */
    pub projects: Vec<String>,
    /** For a gate that runs in each project: what each of the ones it failed in said, which its output holds too. */
    pub blocks: Option<Vec<Block>>,
    /** For such a gate that failed: the folders of the projects it ran out of time for, so did not judge. */
    pub unjudged: Vec<String>,
}

/** What a gate said in one project, by the folder of the project: a dot for the root of the repo. */
#[derive(Clone, Debug)]
pub struct Block {
    pub dir: String,
    pub output: String,
}

/** A gate that judged the turn and found a problem, or that broke: the only kinds that send the agent back. */
pub fn failed(outcome: &Outcome) -> bool {
    !outcome.ok && !outcome.timed_out
}

/**
 * The version of the plugin this engine is in, read in its `package.json` when asked: what the helpers print, so what
 * a report holds, may change from one version to the next. Nothing when that file gives none. The engine holds no
 * version of its own, so a release that changes no Rust code changes no build.
 */
pub fn engine_version() -> Option<String> {
    let manifest = read_json_file(&join(&[&engine_dir(), "package.json"]))?;
    manifest.get("version")?.as_str().filter(|version| !version.is_empty()).map(str::to_string)
}

/** The folder this program is in, with the helpers of the engine and the manifest that says its version. */
fn own_folder(program: &std::path::Path) -> Option<&std::path::Path> {
    program.ancestors().skip(1).find(|dir| dir.join("helpers").is_dir() && dir.join("package.json").is_file())
}

/** The folder of the engine, which holds its helpers: said by the environment, or found above this program. */
fn engine_dir() -> String {
    if let Ok(dir) = std::env::var("GATES_ENGINE_DIR")
        && !dir.is_empty()
    {
        return dir;
    }
    let program = std::env::current_exe().and_then(|program| program.canonicalize()).unwrap_or_default();
    own_folder(&program)
        .or(program.parent())
        .map(|dir| dir.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".into())
}

/**
 * The launcher of the plugin the agent names, when this program is not in that plugin. The link a hook starts the
 * engine by is kept in a folder every version of the plugin shares, so after an update it still names the build of
 * the version before: that build hands over to the launcher of the plugin in use, which leaves the link anew.
 */
pub fn launcher_of_another_plugin() -> Option<String> {
    let named = std::env::var("GATES_PLUGIN_ROOT").ok().filter(|dir| !dir.is_empty())?;
    let named = std::path::Path::new(&named).canonicalize().ok()?;
    let program = std::env::current_exe().and_then(|program| program.canonicalize()).ok()?;
    let own = own_folder(&program)?;
    let launcher = named.join("hooks").join("launcher.sh");
    (own != named && launcher.is_file()).then(|| launcher.to_string_lossy().into_owned())
}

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

fn path_of(root: &str, dir: &str) -> String {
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

/** Set for a gate whose prompt the repo replaces: its command leaves out the line it would tell the agent itself. */
const PROMPT_REPLACED: &str = "GATES_PROMPT_REPLACED";

/** The report of an engine helper: its own line for the agent, unless the repo says another instead, then its list. */
pub fn headed(own: &str, lines: &[&str], replaced: bool) -> String {
    let own = if replaced { None } else { Some(own) };
    own.into_iter().chain(lines.iter().copied()).collect::<Vec<_>>().join("\n")
}

/** Whether the repo replaces the prompt of the gate that runs, as the environment of its command says. */
pub fn prompt_replaced() -> bool {
    std::env::var(PROMPT_REPLACED).is_ok_and(|said| !said.is_empty())
}

const MAX_OUTPUT_MB: usize = 16;

/** A script of this engine, by its path in the folder of the engine. */
fn engine_script(name: &str) -> String {
    resolve(&[&engine_dir(), name])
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

/** This program, to run again as a watch supervisor or as a helper: a test names the built one, being another. */
pub fn program() -> Res<String> {
    match crate::watch::SUPERVISOR.get() {
        Some(program) => Ok(program.to_string_lossy().into_owned()),
        None => {
            std::env::current_exe().map(|path| path.to_string_lossy().into_owned()).map_err(|error| error.to_string())
        }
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

/** The version a Node says it is, without the v it starts with, or nothing when it cannot be asked. */
fn node_version(node: &str, path: &str) -> Option<String> {
    let node = located(node, path)?;
    // Held while the Node answers: the gates of a check run at once, and the others wait for what the first is told.
    let mut versions = NODE_VERSIONS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let version = versions.get_or_insert_default().entry(node).or_insert_with_key(|node| {
        let asked = Process::new(node).arg("--version").stdin(Stdio::null()).stderr(Stdio::null()).output();
        let said = String::from_utf8_lossy(&asked.ok()?.stdout).trim().to_string();
        Some(said.strip_prefix('v').unwrap_or(&said).to_string())
    });
    version.clone()
}

/**
 * Why a helper of the engine cannot run on the Node it would run on, or nothing when it can: before 24.2, it does
 * nothing and exits with 0, a green that judged nothing. A script of the repo is not asked: it runs on any Node.
 */
fn old_node(name: &str, command: &Command, path: &str) -> Option<String> {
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

pub fn arguments_of(gate: &Gate, files: &[String], turn: &str, dirs: &[String]) -> Vec<String> {
    gate.run[1..]
        .iter()
        .flat_map(|argument| {
            if argument == FILES {
                files.to_vec()
            } else if argument == DIRS {
                dirs.to_vec()
            } else {
                vec![argument.replace(TURN, turn)]
            }
        })
        .collect()
}

/** Whether the gate is given the changed files, where another reads the whole project. */
pub fn given_files(gate: &Gate) -> bool {
    gate.run.iter().any(|word| word == FILES)
}

/** Whether the gate is given the folders of the changed files. */
pub fn given_dirs(gate: &Gate) -> bool {
    gate.run.iter().any(|word| word == DIRS)
}

pub fn files_of(gate: &Gate, changed: &[String]) -> Vec<String> {
    match regex(&gate.files) {
        Ok(pattern) => changed.iter().filter(|file| test(&pattern, file)).cloned().collect(),
        Err(_) => Vec::new(),
    }
}

/**
 * The lines of output a turn added, less the ignored ones. With a key, a line is told by the part the key matches. A
 * line of a new key is still an old one, each line of the turn start whose key went standing for one line only: first
 * when it says the same as such a line, that problem reported elsewhere, unless the group of the key named file names
 * a file the turn changed, where the agent may have written it; then when the first group of the key, its place, is
 * the one of such a line, that problem changed where it is.
 */
pub fn new_lines(
    before: &str,
    after: &str,
    ignore: Option<&str>,
    key: Option<&str>,
    changed: &[String],
) -> Vec<String> {
    let ignored = ignore.and_then(|pattern| regex(pattern).ok());
    let keyed = key.and_then(|pattern| regex(pattern).ok());
    let lines = |text: &str| -> Vec<String> {
        text.split('\n').map(trim).filter(|line| !line.is_empty()).map(str::to_string).collect()
    };
    let found = |line: &str| keyed.as_ref().and_then(|keyed| keyed.find(line));
    let key_of =
        |line: &str| found(line).map(|found| line[found.range()].to_string()).unwrap_or_else(|| line.to_string());
    let place_of = |line: &str| found(line).and_then(|found| found.group(1)).map(|place| line[place].to_string());
    let written = |line: &str| {
        let file = found(line).and_then(|found| found.named_group("file")).map(|file| line[file].to_string());
        changed.contains(&file.unwrap_or_default())
    };
    let rest_of = |line: &str| trim(&line.replacen(&key_of(line), "", 1)).to_string();
    let old = lines(before);
    let now = lines(after);
    let old_keys: Vec<String> = old.iter().map(|line| key_of(line)).collect();
    let now_keys: Vec<String> = now.iter().map(|line| key_of(line)).collect();
    let mut gone: Vec<String> = old.into_iter().filter(|line| !now_keys.contains(&key_of(line))).collect();
    let mut still_old = |same: &dyn Fn(&str) -> bool| -> bool {
        match gone.iter().position(|was| same(was)) {
            Some(at) => {
                gone.remove(at);
                true
            }
            None => false,
        }
    };
    let fresh: Vec<String> = now
        .into_iter()
        .filter(|line| {
            !old_keys.contains(&key_of(line)) && !ignored.as_ref().is_some_and(|ignored| test(ignored, line))
        })
        .collect();
    let elsewhere: Vec<String> = fresh
        .into_iter()
        .filter(|line| {
            let rest = rest_of(line);
            rest.is_empty() || written(line) || !still_old(&|was| rest_of(was) == rest)
        })
        .collect();
    elsewhere
        .into_iter()
        .filter(|line| match place_of(line) {
            None => true,
            Some(place) => !still_old(&|was| place_of(was).as_deref() == Some(place.as_str())),
        })
        .collect()
}

struct Executed {
    ok: bool,
    output: String,
    ms: f64,
    timed_out: bool,
    /** The command was never started: it is missing, or the engine cannot resolve it. */
    cannot_start: bool,
    /** The code the command exited with, when it ran to its end. */
    exit_code: Option<i64>,
}

fn since(started: Instant) -> f64 {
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
fn execute(root: &str, gate: &Gate, timeout_seconds: f64, args: &[String], cwd: &str) -> Executed {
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

/**
 * Runs a compared gate on the whole project, as the turn starts, in the time the gate has or less: nothing when it
 * runs out of it, since its lines would all be new at the stop.
 */
pub fn whole_project(root: &str, gate: &Gate, ms: f64) -> (bool, Option<String>) {
    let timeout_seconds = gate.timeout_seconds.min(ms / 1000.0);
    let executed = execute(root, gate, timeout_seconds, &gate.run[1..], root);
    if executed.timed_out { (false, None) } else { (executed.ok, Some(executed.output)) }
}

/** The file a line of a compared gate names, by the group of its key named file. */
fn file_of(gate: &Gate, line: &str) -> Option<String> {
    let found = regex(gate.line_key.as_deref()?).ok()?.find(line)?;
    found.named_group("file").map(|file| line[file].to_string())
}

/** Whether the lines of a compared gate name their file, so that they can be told from the ones of other files. */
pub fn names_files(gate: &Gate) -> bool {
    gate.line_key.as_deref().unwrap_or_default().contains("(?<file>")
}

/**
 * Runs a gate on the turn. A compared gate fails on the lines of output the turn added, and is broken on any exit
 * code but 0: the same crash at the start and at the end of a turn prints no new line. Another gate is broken on the
 * exit codes it names as such. A gate out of time is neither.
 */
pub fn check(
    root: &str,
    gate: &Gate,
    files: &[String],
    turn: &str,
    baseline: Option<&str>,
    elsewhere: bool,
    dirs: &[String],
) -> Outcome {
    let outcome = ran_in(root, gate, gate.timeout_seconds, files, turn, dirs, root);
    if !outcome.ok || !gate.compared {
        return outcome;
    }
    let (ok, output) = added_lines(gate, &outcome.output, baseline, files, elsewhere);
    Outcome { ok, output, ..outcome }
}

/** What the command of a gate says of the files given, run once in a folder: by its exit code alone. */
fn ran_in(
    root: &str,
    gate: &Gate,
    timeout_seconds: f64,
    files: &[String],
    turn: &str,
    dirs: &[String],
    cwd: &str,
) -> Outcome {
    let executed = execute(root, gate, timeout_seconds, &arguments_of(gate, files, turn, dirs), cwd);
    let Executed { ok, output, ms, timed_out, cannot_start, exit_code } = executed;
    let ran =
        Outcome { name: gate.name.clone(), ms, report: ok.then(|| output.clone()), ok, output, ..Outcome::default() };
    if timed_out {
        return Outcome { timed_out, ..ran };
    }
    // A compared gate exits with 0 when it finds problems: any other code is its command that broke.
    let named = gate.broken_exit_codes.as_ref().is_some_and(|codes| codes.contains(&exit_code.unwrap_or(0)));
    let broke = cannot_start || gate.compared || named;
    Outcome { broken: !ok && broke, ..ran }
}

const ROOT: &str = ".";

/** What a project said, under its folder: a tool prints its paths from where it runs. The root needs no telling. */
pub fn under_folder(block: &Block) -> String {
    if block.dir == ROOT {
        block.output.clone()
    } else {
        format!("in {}, paths relative to it:\n{}", block.dir, block.output)
    }
}

/** What a failed gate says last of the projects it ran out of time for. */
pub fn not_judged(dirs: &[String]) -> String {
    format!("out of time, so not judged: {}", dirs.join(", "))
}

fn out_of_time(timeout_seconds: f64) -> String {
    format!("Out of time after {timeout_seconds} s, so not judged. Make it faster, or move it to CI.")
}

// Runs a task on each item, at most so many at once, and gives what they returned in the order of the items.
fn pooled<Item: Sync, Ran: Send>(items: &[Item], limit: usize, run: impl Fn(&Item) -> Ran + Sync) -> Vec<Ran> {
    let results: Mutex<Vec<Option<Ran>>> = Mutex::new(items.iter().map(|_| None).collect());
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..limit.min(items.len()) {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::SeqCst);
                    let Some(item) = items.get(at) else { break };
                    let ran = run(item);
                    results.lock().unwrap_or_else(|poisoned| poisoned.into_inner())[at] = Some(ran);
                }
            });
        }
    });
    results.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner()).into_iter().flatten().collect()
}

/**
 * Runs a gate once in each project given, from the folder of the project, and gives one outcome for them all: the
 * gate stays one gate, with one name to report under and to waive. It is red when a project failed, with the report
 * of each failed project under its folder, broken when one broke, and out of time when none failed and one ran out
 * of it. As many projects run at once as the machine has cores. With a shared time, as at the stop, the time of the
 * gate is for all its projects, and one whose turn comes too late is not started; otherwise each has it whole.
 */
pub fn check_each(root: &str, gate: &Gate, projects: &[Project], turn: &str, shared_time: bool) -> Outcome {
    let started = Instant::now();
    let cores = std::thread::available_parallelism().map(|cores| cores.get()).unwrap_or(1);
    let ran: Vec<(String, Outcome)> = pooled(projects, cores, |project| {
        let left = if shared_time { gate.timeout_seconds - since(started) / 1000.0 } else { gate.timeout_seconds };
        if left <= 0.0 {
            let late = Outcome { name: gate.name.clone(), timed_out: true, ..Outcome::default() };
            return (project.dir.clone(), late);
        }
        let dirs = project.dirs.clone().unwrap_or_default();
        let cwd = join(&[root, &project.dir]);
        (project.dir.clone(), ran_in(root, gate, left, &project.files, turn, &dirs, &cwd))
    });
    let merged = Outcome { name: gate.name.clone(), ms: since(started), ..Outcome::default() };
    let named = |outcomes: &[&(String, Outcome)]| -> Vec<String> {
        outcomes.iter().map(|(dir, _)| dir.clone()).filter(|dir| dir != ROOT).collect()
    };
    let red: Vec<&(String, Outcome)> = ran.iter().filter(|(_, outcome)| failed(outcome)).collect();
    let late: Vec<&(String, Outcome)> = ran.iter().filter(|(_, outcome)| outcome.timed_out).collect();
    if !red.is_empty() {
        let blocks: Vec<Block> =
            red.iter().map(|(dir, outcome)| Block { dir: dir.clone(), output: outcome.output.clone() }).collect();
        // The root is named here, where nothing else would say a project was left.
        let unjudged: Vec<String> = late.iter().map(|(dir, _)| dir.clone()).collect();
        let mut said: Vec<String> = blocks.iter().map(under_folder).collect();
        if !unjudged.is_empty() {
            said.push(not_judged(&unjudged));
        }
        return Outcome {
            ok: false,
            output: said.join("\n\n"),
            blocks: Some(blocks),
            broken: red.iter().any(|(_, outcome)| outcome.broken),
            projects: named(&red),
            unjudged,
            ..merged
        };
    }
    if !late.is_empty() {
        return Outcome {
            ok: false,
            output: out_of_time(gate.timeout_seconds),
            timed_out: true,
            projects: named(&late),
            ..merged
        };
    }
    let output: Vec<&str> =
        ran.iter().map(|(_, outcome)| outcome.output.as_str()).filter(|output| !output.is_empty()).collect();
    Outcome { ok: true, output: output.join("\n"), ..merged }
}

/**
 * Judges the output of a compared gate that ran clean: it fails on the lines the turn added to the report of the turn
 * start. Without that report, nothing counts but the exit code. With a report of code HEAD has left since, elsewhere,
 * only the lines that name a file the turn changed count: the others came with the code HEAD moved to.
 */
pub fn added_lines(
    gate: &Gate,
    output: &str,
    baseline: Option<&str>,
    changed: &[String],
    elsewhere: bool,
) -> (bool, String) {
    let Some(baseline) = baseline else { return (true, String::new()) };
    let added: Vec<String> =
        new_lines(baseline, output, gate.ignore_lines.as_deref(), gate.line_key.as_deref(), changed)
            .into_iter()
            .filter(|line| !elsewhere || changed.contains(&file_of(gate, line).unwrap_or_default()))
            .collect();
    (added.is_empty(), added.join("\n"))
}
