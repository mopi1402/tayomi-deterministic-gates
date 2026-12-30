// A git that keeps its repos in memory, for the tests that are not about git: it answers the engine as the git of the
// machine does, which tests/snapshot_contract.rs holds it to, and starts no program. The files of a repo stay on the
// disk, where the gates read them: only its commits, its trees and its branch are kept here.
use super::repos::Repos;
use deterministic_gates::js::{Res, random_hex, sha16, sort16, unique};
use deterministic_gates::snapshot::{Commit, Git};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

/// The files of a tree, each with its content.
type Files = BTreeMap<String, String>;

struct Made {
    parents: Vec<String>,
    at: f64,
    tree: String,
}

/// What git keeps of one repo. A repo has one branch here, which HEAD is on.
#[derive(Default)]
struct Held {
    commits: HashMap<String, Made>,
    trees: HashMap<String, Files>,
    head: Option<String>,
}

#[derive(Default)]
pub struct Memory {
    repos: Mutex<HashMap<String, Held>>,
}

/// The path of a folder as git names a repo: with its links followed.
fn real(dir: &str) -> String {
    std::fs::canonicalize(dir).map(|path| path.to_string_lossy().into_owned()).unwrap_or_else(|_| dir.into())
}

/// The names a .gitignore at the root of a repo leaves out: a file or a folder of that name, wherever it is.
fn ignored(root: &str) -> Vec<String> {
    let listed = std::fs::read_to_string(Path::new(root).join(".gitignore")).unwrap_or_default();
    listed.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_string).collect()
}

fn walk(root: &Path, under: &str, ignored: &[String], files: &mut Files) {
    let Ok(entries) = std::fs::read_dir(root.join(under)) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if ignored.contains(&name) {
            continue;
        }
        let path = if under.is_empty() { name } else { format!("{under}/{name}") };
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => walk(root, &path, ignored, files),
            Ok(_) => {
                let text = std::fs::read(entry.path()).unwrap_or_default();
                files.insert(path, String::from_utf8_lossy(&text).into_owned());
            }
            Err(_) => {}
        }
    }
}

/// The files of a repo as they are on the disk, the ignored ones left out.
fn on_disk(root: &str) -> Files {
    let mut files = Files::new();
    walk(Path::new(root), "", &ignored(root), &mut files);
    files
}

/// The name of a tree: the same for the same files, as git names its trees.
fn tree_of(files: &Files) -> String {
    let listed: String = files.iter().map(|(path, text)| format!("{path}\0{text}\0")).collect();
    format!("{}{}", sha16(&listed), sha16(&format!("tree {listed}")))
}

fn now_s() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_secs() as f64).unwrap_or(0.0)
}

impl Held {
    fn keep(&mut self, files: Files) -> String {
        let tree = tree_of(&files);
        self.trees.insert(tree.clone(), files);
        tree
    }

    /// A commit of its own each time, as git gives two commits of the same tree made a second apart.
    fn commit(&mut self, tree: String, parents: Vec<String>) -> String {
        let hash = random_hex(20);
        self.commits.insert(hash.clone(), Made { parents, at: now_s(), tree });
        hash
    }

    /// The files of a commit or of a tree.
    fn files(&self, name: &str) -> Option<&Files> {
        self.trees.get(self.commits.get(name).map_or(name, |made| made.tree.as_str()))
    }

    /// A commit and every commit it holds, the nearest first.
    fn held_by(&self, tip: &str) -> Vec<String> {
        let mut seen = vec![];
        let mut left = std::collections::VecDeque::from([tip.to_string()]);
        while let Some(commit) = left.pop_front() {
            if let Some(made) = self.commits.get(&commit).filter(|_| !seen.contains(&commit)) {
                seen.push(commit);
                left.extend(made.parents.iter().cloned());
            }
        }
        seen
    }
}

impl Memory {
    fn repos(&self) -> MutexGuard<'_, HashMap<String, Held>> {
        self.repos.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn within<Read>(&self, root: &str, read: impl FnOnce(&mut Held) -> Res<Read>) -> Res<Read> {
        let mut repos = self.repos();
        let held = repos.get_mut(&real(root)).ok_or_else(|| format!("not a git repository: {root}"))?;
        read(held)
    }
}

impl Repos for Memory {
    fn init(&self, dir: &str) {
        self.repos().insert(real(dir), Held::default());
    }

    fn commit_all(&self, repo: &str, _message: &str) {
        let committed = self.within(repo, |held| {
            let tree = held.keep(on_disk(&real(repo)));
            let parents = held.head.iter().cloned().collect();
            held.head = Some(held.commit(tree, parents));
            Ok(())
        });
        committed.expect("a repo of this git");
    }

    fn git(&self) -> &dyn Git {
        self
    }
}

impl Git for Memory {
    fn repo_root(&self, cwd: &str) -> Option<String> {
        let cwd = real(cwd);
        let repos = self.repos();
        let above = Path::new(&cwd).ancestors().map(|dir| dir.to_string_lossy().into_owned());
        above.into_iter().find(|dir| repos.contains_key(dir))
    }

    fn list_files(&self, root: &str) -> Res<Vec<String>> {
        self.within(root, |_| Ok(on_disk(&real(root)).into_keys().collect()))
    }

    fn working_tree(&self, root: &str) -> Res<String> {
        self.within(root, |held| Ok(held.keep(on_disk(&real(root)))))
    }

    fn snapshot(&self, root: &str) -> Res<(String, String)> {
        self.within(root, |held| {
            let tree = held.keep(on_disk(&real(root)));
            Ok((held.commit(tree.clone(), Vec::new()), tree))
        })
    }

    fn empty_commit(&self, root: &str) -> Res<String> {
        self.within(root, |held| {
            let tree = held.keep(Files::new());
            Ok(held.commit(tree, Vec::new()))
        })
    }

    fn last_commit(&self, root: &str) -> Res<String> {
        match self.within(root, |held| Ok(held.head.clone()))? {
            Some(head) => Ok(head),
            None => self.empty_commit(root),
        }
    }

    fn commit_named(&self, root: &str, name: &str) -> Option<String> {
        let named = self.within(root, |held| {
            Ok(if name == "HEAD" { held.head.clone() } else { held.commits.contains_key(name).then(|| name.into()) })
        });
        named.ok().flatten()
    }

    fn has_commit(&self, root: &str, commit: &str) -> bool {
        self.within(root, |held| Ok(held.commits.contains_key(commit))).unwrap_or(false)
    }

    fn changed_since(&self, root: &str, start: &str, end: &str) -> Res<Vec<String>> {
        self.within(root, |held| {
            let files = |name: &str| held.files(name).ok_or_else(|| format!("bad object {name}"));
            let (before, after) = (files(start)?, files(end)?);
            let paths = before.keys().chain(after.keys()).filter(|path| before.get(*path) != after.get(*path));
            let mut changed = unique(paths.cloned());
            sort16(&mut changed);
            Ok(changed)
        })
    }

    fn branch_tips(&self, root: &str) -> (Option<String>, Vec<String>) {
        let head = self.within(root, |held| Ok(held.head.clone())).ok().flatten();
        (head.clone(), head.into_iter().collect())
    }

    fn shared_dir(&self, root: &str) -> String {
        format!("{}/.git", real(root))
    }

    fn is_in(&self, root: &str, commit: &str, other: &str) -> bool {
        self.within(root, |held| Ok(held.held_by(other).iter().any(|held| held == commit))).unwrap_or(false)
    }

    fn commits_past(&self, root: &str, tips: &[String], known: &[String]) -> Res<Vec<Commit>> {
        self.within(root, |held| {
            if let Some(gone) = tips.iter().chain(known).find(|commit| !held.commits.contains_key(*commit)) {
                return Err(format!("bad object {gone}"));
            }
            let known: HashSet<String> = known.iter().flat_map(|commit| held.held_by(commit)).collect();
            let mut past: Vec<Commit> = unique(tips.iter().flat_map(|tip| held.held_by(tip)))
                .into_iter()
                .filter(|hash| !known.contains(hash))
                .map(|hash| {
                    let made = &held.commits[&hash];
                    Commit { hash, parents: made.parents.clone(), at: made.at }
                })
                .collect();
            // The latest first, and a commit before the ones it holds when they were made in the same second.
            past.sort_by(|a, b| b.at.total_cmp(&a.at));
            Ok(past)
        })
    }

    fn files_as(&self, root: &str, commit: &str, files: &[String]) -> Res<Vec<Option<String>>> {
        self.within(root, |held| {
            let held = held.files(commit);
            Ok(files.iter().map(|file| held.and_then(|held| held.get(file)).cloned()).collect())
        })
    }
}
