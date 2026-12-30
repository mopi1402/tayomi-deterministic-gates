// Runs the gates of a check at once, each on the changed files it looks at.
use crate::config::Gate;
use crate::js::{Res, exists, join};
use crate::outcome::Outcome;
use crate::projects::{Project, dirs_of, projects_of};
use crate::run::{check, check_each, files_of, given_dirs, given_files};
use crate::snapshot::Git;
use crate::watch::{judge, kept};

/** A gate of the turn, with its outcome when it ran. */
pub(super) type Ran = (Gate, Option<Outcome>);

// Runs a task on each item at once, and gives what they returned in the order of the items.
pub(super) fn at_once<Item: Sync, Done: Send>(items: &[Item], run: impl Fn(&Item) -> Done + Sync) -> Vec<Done> {
    std::thread::scope(|scope| {
        let started: Vec<_> = items.iter().map(|item| scope.spawn(|| run(item))).collect();
        started.into_iter().map(|task| task.join().expect("a gate does not panic")).collect()
    })
}

/** The stop of a session the gates run at: where HEAD has left the code of the turn start, its reports are of other code. */
pub(super) struct Stop<'a> {
    pub session: &'a str,
    pub elsewhere: bool,
}

/**
 * Runs, in parallel, each gate that looks at a changed file. A deleted file counts as changed, since a gate that
 * reads the whole project may break on it, but is never named: a gate given {files} looks at the files left, and
 * is skipped when none is. A gate given {dirs} looks at the folders of the changed files that are left, and is
 * skipped when none is. At the end of a turn of a session, a gate that keeps a watch is judged on it instead of
 * running. Elsewhere, the reports of the turn start are of code HEAD has left since. A gate that runs in each
 * project looks at the files that have one, and is skipped when none has.
 */
pub(super) fn run_gates(
    git: &dyn Git,
    root: &str,
    gates: &[Gate],
    changed: &[String],
    turn: &str,
    baselines: &(dyn Fn(&Gate) -> Option<String> + Sync),
    stop: Option<&Stop>,
) -> Res<Vec<Ran>> {
    let session = stop.map(|stop| stop.session);
    let elsewhere = stop.is_some_and(|stop| stop.elsewhere);
    let ran: Vec<Res<Option<Outcome>>> = at_once(gates, |gate| {
        let matching = files_of(gate, changed);
        if let Some(each) = &gate.each {
            let projects = projects_in(root, gate, each, &matching);
            if projects.is_empty() {
                return Ok(None);
            }
            // At the stop, someone waits: the time of the gate is for all its projects together.
            return Ok(Some(check_each(root, gate, &projects, turn, session.is_some())));
        }
        let files: Vec<String> = if given_files(gate) {
            matching.iter().filter(|file| exists(&join(&[root, file]))).cloned().collect()
        } else {
            matching.clone()
        };
        let dirs = given_dirs(gate).then(|| dirs_of(root, &matching));
        if files.is_empty() || dirs.as_ref().is_some_and(Vec::is_empty) {
            return Ok(None);
        }
        let baseline = baselines(gate);
        if let (Some(session), Some(watch)) = (session, &gate.watch) {
            let watched = kept(git, session, root, gate, watch);
            return judge(&watched, gate, watch, &matching, baseline.as_deref(), elsewhere).map(Some);
        }
        let dirs = dirs.unwrap_or_default();
        Ok(Some(check(root, gate, &files, turn, baseline.as_deref(), elsewhere, &dirs)))
    });
    gates.iter().zip(ran).map(|(gate, outcome)| Ok((gate.clone(), outcome?))).collect()
}

// The projects a gate runs in: a gate given {files} looks at the files left, a gate given {dirs} at the folders
// left, and either leaves out a project with none.
fn projects_in(root: &str, gate: &Gate, marker: &str, matching: &[String]) -> Vec<Project> {
    projects_of(root, marker, matching)
        .into_iter()
        .map(|Project { dir, files, .. }| {
            let dirs = given_dirs(gate).then(|| dirs_of(&join(&[root, &dir]), &files));
            let files = if given_files(gate) {
                files.into_iter().filter(|file| exists(&join(&[root, &dir, file]))).collect()
            } else {
                files
            };
            Project { dir, files, dirs }
        })
        .filter(|project| !project.files.is_empty() && !project.dirs.as_ref().is_some_and(Vec::is_empty))
        .collect()
}
