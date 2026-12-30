// What the tests of a turn that moves HEAD build again and again: the branches of their repo, and what was judged.
use super::*;

use deterministic_gates::check::{CheckedTurn, check_turn, start_turn};
use deterministic_gates::snapshot::Cli;
use serde_json::json;
use std::process::{Command, Stdio};

pub const AS: [&str; 4] = ["-c", "user.name=test", "-c", "user.email=test@test.invalid"];

/// Removes a folder a test made beside its repo, as the finally of the TypeScript test does.
pub struct Removed(pub String);

impl Drop for Removed {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

/// git with the identity of the tests before its arguments.
pub fn git_as(repo: &str, args: &[&str]) -> String {
    git(repo, &[&AS[..], args].concat())
}

/// True when git, run with the identity of the tests, fails: what assert.throws sees.
pub fn git_as_fails(repo: &str, args: &[&str]) -> bool {
    let ran =
        Command::new("git").args(AS).args(args).current_dir(repo).stdin(Stdio::null()).output().expect("git runs");
    !ran.status.success()
}

pub fn start(session: &str, repo: &str) {
    start_turn(&Cli, session, repo).expect("the turn starts");
}

pub fn check(session: &str, repo: &str) -> CheckedTurn {
    check_turn(&Cli, session, repo).expect("the turn is checked")
}

/// The checked turn, with what each gate said by its name.
pub struct Judged {
    pub turn: CheckedTurn,
}

impl Judged {
    /// The output of the gate, or None when it did not run: undefined in the TypeScript test.
    pub fn said(&self, name: &str) -> Option<&str> {
        self.turn.outcomes.iter().rfind(|outcome| outcome.name == name).map(|outcome| outcome.output.as_str())
    }
}

pub fn judged(t: &Turn) -> Judged {
    Judged { turn: check(&t.session, &t.repo) }
}
// On main, a.ts. On feature, b.ts and c.ts more. The lint gate names the files it is given, and fails.
pub fn before_each() -> Turn {
    let t = turn();
    let repo = &t.repo;
    write_file(repo, "lint.mjs", r#"console.log(process.argv.slice(2).join(" ")); process.exit(1)"#);
    t.gates(&[json!({ "name": "lint", "severity": "error", "files": "\\.ts$", "run": ["lint.mjs", "{files}"] })]);
    write_file(repo, "a.ts", "a");
    commit_all(repo, "main");
    git(repo, &["branch", "-M", "main"]);
    git(repo, &["checkout", "--quiet", "-b", "feature"]);
    write_file(repo, "b.ts", "b");
    write_file(repo, "c.ts", "c");
    commit_all(repo, "feature");
    git(repo, &["checkout", "--quiet", "main"]);
    t
}
