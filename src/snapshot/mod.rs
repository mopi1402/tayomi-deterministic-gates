// What the engine asks git: the trees of a turn, the commits of a repo, and the files a commit holds.
mod cli;

pub use cli::{Cli, removed_since, working_tree_of};

use crate::js::Res;

/** A commit, with its parents, and when it was committed, in seconds. */
#[derive(Clone, Debug)]
pub struct Commit {
    pub hash: String,
    pub parents: Vec<String>,
    pub at: f64,
}

/**
 * A git the engine reads the repos through. The engine runs on the one of the machine: its tests run on one that
 * keeps its repos in memory, and the one of the machine is tested by itself.
 */
pub trait Git: Sync {
    fn repo_root(&self, cwd: &str) -> Option<String>;

    /** Every file of the repo, tracked or not, the ignored ones left out. */
    fn list_files(&self, root: &str) -> Res<Vec<String>>;

    /**
     * The tree of the working tree, untracked files included and ignored files left out, from the files given or every
     * file of the repo. It changes neither the index nor the files. A file gone since it was listed is left out: another
     * hook may write in the tree as the agent stops, and `git add` dies on a file it listed and cannot stat.
     */
    fn working_tree(&self, root: &str) -> Res<String>;

    /** Records the working tree as a commit that no branch points to, for the tools given the turn, with its tree. */
    fn snapshot(&self, root: &str) -> Res<(String, String)>;

    /**
     * A commit with no file: compared with it, every file of the repo is new. A commit rather than the bare empty tree,
     * since the tools given the turn, such as jscpd, resolve a commit and not a tree.
     */
    fn empty_commit(&self, root: &str) -> Res<String>;

    fn last_commit(&self, root: &str) -> Res<String>;

    /** The commit a name stands for, such as a branch, a tag or a hash, or nothing when git knows no such commit. */
    fn commit_named(&self, root: &str, name: &str) -> Option<String>;

    // A rewrite of the history lets git prune the snapshots no branch points to.
    fn has_commit(&self, root: &str, commit: &str) -> bool;

    /** The files that differ between two commits or trees, the deleted ones included. */
    fn changed_since(&self, root: &str, start: &str, end: &str) -> Res<Vec<String>>;

    /** The commit HEAD is on, and the tips of the branches: nothing in a repo with no commit. */
    fn branch_tips(&self, root: &str) -> (Option<String>, Vec<String>);

    /** The folder of git that the worktrees of a repo share: what tells that two of them are of the same repo. */
    fn shared_dir(&self, root: &str) -> String;

    /** Whether a commit is another one, or one it holds. */
    fn is_in(&self, root: &str, commit: &str, other: &str) -> bool;

    /** The commits these tips hold that none of the known commits does. It fails when git no longer has one of them. */
    fn commits_past(&self, root: &str, tips: &[String], known: &[String]) -> Res<Vec<Commit>>;

    /**
     * Files as a commit holds them, in the order given, each nothing when the commit does not have it or holds a folder
     * there. Read by one git, whatever their number: one git per file takes a minute on the files of a large repo. Git
     * answers each name with a line, `<hash> blob <size>` then that many bytes and a line break, or one line that says
     * the file is missing. It takes one name per line, so a name that holds a line break is read alone.
     */
    fn files_as(&self, root: &str, commit: &str, files: &[String]) -> Res<Vec<Option<String>>>;
}
