// What a test does to the repos of a git, whichever git it is: the one of the machine, or the one in memory.
use super::memory::Memory;
use super::{commit_all, git};
use deterministic_gates::snapshot::{Cli, Git};
use std::sync::LazyLock;

pub trait Repos: Sync {
    /// Makes a repo of a folder.
    fn init(&self, dir: &str);

    /// Commits every file of the repo.
    fn commit_all(&self, repo: &str, message: &str);

    /// The git the engine reads these repos through.
    fn git(&self) -> &dyn Git;
}

impl Repos for Cli {
    fn init(&self, dir: &str) {
        git(dir, &["init", "--quiet", "--template="]);
    }

    fn commit_all(&self, repo: &str, message: &str) {
        commit_all(repo, message);
    }

    fn git(&self) -> &dyn Git {
        self
    }
}

/// The git of the machine.
pub static REAL: Cli = Cli;

/// The git in memory, which the tests of a program share: each has repos of its own there.
pub static MEMORY: LazyLock<Memory> = LazyLock::new(Memory::default);
