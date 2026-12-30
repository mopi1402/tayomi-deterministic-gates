// The gates this machine cannot run, for lack of their program, and the ones it can.
use crate::command::missing_tool;
use crate::config::Gate;
use crate::js::{basename, dirname};
use crate::snapshot::list_files;

/** A gate whose program this machine does not have, by its place among the gates, with why. It never runs. */
pub(super) type Missing = (usize, String);

pub(super) fn missing_tools(root: &str, gates: &[Gate]) -> Vec<Missing> {
    gates
        .iter()
        .enumerate()
        .filter_map(|(at, gate)| {
            let projects = || gate.each.as_deref().map(|marker| project_dirs(root, marker)).unwrap_or_default();
            missing_tool(root, gate, projects).map(|why| (at, why))
        })
        .collect()
}

/** The folders of the repo that hold the marker of a project, among the files git lists. */
fn project_dirs(root: &str, marker: &str) -> Vec<String> {
    let files = list_files(root).unwrap_or_default();
    files.iter().filter(|file| basename(file) == marker).map(|file| dirname(file)).collect()
}

pub(super) fn runnable(gates: &[Gate], missing: &[Missing]) -> Vec<Gate> {
    let off = |at: usize| missing.iter().any(|(tool, _)| *tool == at);
    gates.iter().enumerate().filter(|(at, _)| !off(*at)).map(|(_, gate)| gate.clone()).collect()
}
