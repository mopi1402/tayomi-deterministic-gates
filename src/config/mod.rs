// The gates of a repo: its two gates files read, merged, and each gate judged on its own.
mod file;
mod gate;
mod prompt;
mod values;
mod watch;

pub use gate::{DIRS, ENGINE_PREFIX, FILES, Gate, TURN};
pub use prompt::{Prompt, Prompts};
pub use watch::Watch;

use crate::js::{Res, exists, join};
use crate::snapshot::Git;
use file::{
    Entry, file_of, max_report_chars_of, max_send_backs_of, max_timeout_of, max_total_report_chars_of,
    show_all_passes_of,
};
use gate::to_gate;
use prompt::prompts_of;
use serde_json::Value;

const GATES_FILE: &str = ".gates.json";
const LOCAL_GATES_FILE: &str = ".gates.local.json";

/**
 * The gates a check runs, the ones it leaves out for a problem of their own, with why, how passes show, and the most
 * times a turn sends the agent back.
 */
#[derive(Clone, Debug)]
pub struct Gates {
    pub gates: Vec<Gate>,
    pub refused: Vec<(String, String)>,
    pub show_all_passes: bool,
    pub max_send_backs: f64,
    pub max_total_report_chars: f64,
    pub prompts: Prompts,
}

/**
 * Reads the shared gates and the developer's own. A local entry named like a shared one changes only the fields it
 * gives. Any other local entry adds a gate. A gate with a problem of its own is left out, and the others still run:
 * only a file that cannot be read stops them all.
 */
pub fn read_gates(shared: Option<&str>, local: Option<&str>) -> Res<Gates> {
    let shared_file = file_of(shared, GATES_FILE)?;
    let local_file = file_of(local, LOCAL_GATES_FILE)?;
    let max = max_timeout_of(&shared_file, &local_file)?;
    let report_chars = max_report_chars_of(&shared_file, &local_file)?;
    let name_of = |entry: &Entry| entry.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
    let mut merged: Vec<(String, Entry)> = Vec::new();
    for entry in &shared_file.entries {
        let name = name_of(entry);
        match merged.iter_mut().find(|(known, _)| *known == name) {
            Some((_, kept)) => *kept = entry.clone(),
            None => merged.push((name, entry.clone())),
        }
    }
    for entry in &local_file.entries {
        let name = name_of(entry);
        match merged.iter_mut().find(|(known, _)| *known == name) {
            Some((_, kept)) => {
                for (key, value) in entry {
                    kept.insert(key.clone(), value.clone());
                }
            }
            None => merged.push((name, entry.clone())),
        }
    }
    let show_all_passes = show_all_passes_of(&shared_file, &local_file)?;
    let max_send_backs = max_send_backs_of(&shared_file, &local_file)?;
    let max_total_report_chars = max_total_report_chars_of(&shared_file, &local_file)?;
    // The local file's own prompt wins, key by key.
    let shared_prompts = prompts_of(shared_file.prompts.as_ref())?;
    let local_prompts = prompts_of(local_file.prompts.as_ref())?;
    let mut read = Gates {
        gates: Vec::new(),
        refused: Vec::new(),
        show_all_passes,
        max_send_backs,
        max_total_report_chars,
        prompts: Prompts {
            send_back: local_prompts.send_back.or(shared_prompts.send_back),
            missing_tools: local_prompts.missing_tools.or(shared_prompts.missing_tools),
            broken_gate: local_prompts.broken_gate.or(shared_prompts.broken_gate),
        },
    };
    for (name, entry) in &merged {
        if entry.get("severity").and_then(Value::as_str) == Some("off") {
            continue;
        }
        match to_gate(entry, max, report_chars) {
            Ok(gate) => read.gates.push(gate),
            Err(why) => read.refused.push((name.clone(), why)),
        }
    }
    Ok(read)
}

fn read_if_present(path: &str) -> Res<Option<String>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{error}, read {path}")),
    }
}

/** The text of the two gates files, each absent when the repo does not have it. */
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GatesFiles {
    pub shared: Option<String>,
    pub local: Option<String>,
}

pub fn read_gates_files(root: &str) -> Res<GatesFiles> {
    Ok(GatesFiles {
        shared: read_if_present(&join(&[root, GATES_FILE]))?,
        local: read_if_present(&join(&[root, LOCAL_GATES_FILE]))?,
    })
}

pub fn gates_of(files: &GatesFiles) -> Res<Gates> {
    read_gates(files.shared.as_deref(), files.local.as_deref())
}

/** The gates files a turn changed, by name: a turn is checked with the gates it started with, whatever it did to them. */
pub fn changed_gates_files(before: &GatesFiles, after: &GatesFiles) -> Vec<String> {
    let mut changed = Vec::new();
    if before.shared != after.shared {
        changed.push(GATES_FILE.to_string());
    }
    if before.local != after.local {
        changed.push(LOCAL_GATES_FILE.to_string());
    }
    changed
}

/** The repo to check from a working directory, or nothing outside git or in a repo with no gates file. */
pub fn configured_root(git: &dyn Git, cwd: &str) -> Option<String> {
    let root = git.repo_root(cwd)?;
    [GATES_FILE, LOCAL_GATES_FILE].iter().any(|file| exists(&join(&[&root, file]))).then_some(root)
}
