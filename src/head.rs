use crate::js::{now_ms, unique};
use crate::snapshot::{Commit, Git};
use std::collections::{HashMap, HashSet};

// What tells the code a turn wrote from the code that came with a branch it checked out, pulled, merged or rebased on.
// Nothing here reads how HEAD moved, which git tells in too many ways: only which commits were there before.

/** What a turn records of HEAD as it starts: its commit, when the repo has one, and when, in milliseconds. */
#[derive(Clone, Debug, Default)]
pub struct Head {
    pub head: Option<String>,
    pub at: Option<i64>,
}

/**
 * What a session knows of the commits of a repo: the tips of its branches as its first turn there started, with the
 * commit each of its turns started on, and the commits it made since, as its stops saw them.
 */
#[derive(Clone, Debug, Default)]
pub struct There {
    pub known: Vec<String>,
    pub made: Vec<String>,
}

/** The code under HEAD that the session did not write, when it is not the one the turn started on. */
pub struct Moved {
    /** The commits that were there, nearest under HEAD: a file like the one any of them holds is not the turn's. */
    pub under: Vec<String>,
    /** The one of them the turn did not start on, when there is one: where a gate given the turn starts from. */
    pub to: Option<String>,
    /** Whether one of them holds code the turn did not start on, where the others only hold less of it. */
    pub arrived: bool,
}

pub fn head_of(git: &dyn Git, root: &str) -> Head {
    Head { head: git.branch_tips(root).0, at: Some(now_ms()) }
}

/**
 * What a session knows of a repo as a turn starts there, from what it knew: the commit HEAD is on was there, since
 * a turn that made it has been judged on it. Before its first turn, the tips of the branches were.
 */
pub fn there_of(git: &dyn Git, root: &str, before: Option<&There>) -> There {
    let (head, tips) = git.branch_tips(root);
    match before {
        None => There { known: tips, made: Vec::new() },
        Some(before) => There { known: unique(before.known.iter().cloned().chain(head)), made: before.made.clone() },
    }
}

/** The commits the session made, among the ones past what it knew: the ones it saw as its own, and the ones of the turn. */
fn made_of(past: Vec<Commit>, there: &There, at: i64) -> Vec<Commit> {
    let seen: HashSet<&String> = there.made.iter().collect();
    let started = at.div_euclid(1000) as f64;
    past.into_iter().filter(|commit| seen.contains(&commit.hash) || commit.at >= started).collect()
}

/**
 * What the session knows once a turn that started then stops: with the commits the turn made, on whatever branch, so
 * that they stay its own in the turns after. Less the known commits git no longer has, as after a deleted branch.
 */
pub fn observed(git: &dyn Git, root: &str, there: &There, at: i64) -> There {
    let seen = |known: Vec<String>| -> Result<There, Vec<String>> {
        match git.commits_past(root, &git.branch_tips(root).1, &known) {
            Ok(past) => {
                let mine = made_of(past, there, at).into_iter().map(|commit| commit.hash);
                Ok(There { made: unique(there.made.iter().cloned().chain(mine)), known })
            }
            Err(_) => Err(known),
        }
    };
    match seen(there.known.clone()) {
        Ok(there) => there,
        Err(known) => {
            let kept: Vec<String> = known.into_iter().filter(|commit| git.has_commit(root, commit)).collect();
            seen(kept).unwrap_or_else(|kept| There { known: kept, made: there.made.clone() })
        }
    }
}

/** The commits that were there, nearest under a commit: itself, or the ones under the commits the session made. */
fn under(tip: &str, made: &HashMap<String, Vec<String>>) -> Vec<String> {
    let mut there: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut left = vec![tip.to_string()];
    while let Some(commit) = left.pop() {
        if !seen.insert(commit.clone()) {
            continue;
        }
        match made.get(&commit) {
            None => {
                if !there.contains(&commit) {
                    there.push(commit);
                }
            }
            Some(parents) => left.extend(parents.iter().cloned()),
        }
    }
    there
}

/**
 * Whether the code under HEAD that the session did not write changed since the turn started, as after a checkout, a
 * pull, a merge, a rebase or a reset. Nothing when it did not, as after a commit of the turn, or a branch it left and
 * came back to; nor when nothing tells any more, where all the turn changed is checked.
 */
pub fn moved_since(git: &dyn Git, root: &str, turn: &Head, there: &There) -> Option<Moved> {
    let now = git.branch_tips(root).0?;
    let head = turn.head.clone()?;
    let at = turn.at?;
    if now == head {
        return None;
    }
    let past = git.commits_past(root, &[now.clone(), head.clone()], &there.known).ok()?;
    let made: HashMap<String, Vec<String>> =
        made_of(past, there, at).into_iter().map(|commit| (commit.hash, commit.parents)).collect();
    let before = under(&head, &made);
    let after = under(&now, &made);
    if after.len() == before.len() && after.iter().all(|commit| before.contains(commit)) {
        return None;
    }
    let brought = after.iter().find(|commit| !before.iter().any(|had| git.is_in(root, commit, had))).cloned();
    let to = brought.clone().or_else(|| after.iter().find(|commit| !before.contains(commit)).cloned());
    Some(Moved { arrived: brought.is_some(), under: after, to })
}
