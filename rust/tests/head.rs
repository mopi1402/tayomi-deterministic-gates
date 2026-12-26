// The port of src/core/head.test.ts, test for test.
mod common;
use common::*;

use deterministic_gates::head::{Head, There, moved_since, observed, there_of};
use deterministic_gates::js::now_ms;

/// What beforeEach and afterEach give each test: a repo of its own, removed at the end.
struct Repo {
    repo: String,
}

// The session starts on main, then a commit is made on a branch of its own.
fn start() -> Repo {
    let repo = temp_repo();
    write_file(&repo, "a.ts", "a");
    commit_all(&repo, "main");
    git(&repo, &["branch", "-M", "main"]);
    Repo { repo }
}

impl Drop for Repo {
    fn drop(&mut self) {
        remove(&self.repo);
    }
}

fn head(repo: &str) -> String {
    git(repo, &["rev-parse", "HEAD"])
}

fn later() -> i64 {
    now_ms() + 60_000
}

// describe("a commit no branch held as the session started")

// "is one the session made when it was committed since the turn started, on whatever branch"
#[test]
fn is_one_the_session_made_when_it_was_committed_since_the_turn_started_on_whatever_branch() {
    let _serial = serial();
    let Repo { repo } = &start();
    let there = there_of(repo, None);
    let started = now_ms();
    git(repo, &["checkout", "--quiet", "-b", "side"]);
    write_file(repo, "b.ts", "b");
    commit_all(repo, "side");
    git(repo, &["checkout", "--quiet", "main"]);
    assert_eq!(observed(repo, &there, started).made, [git(repo, &["rev-parse", "side"])]);
}

// "was there when it was committed before the turn started, as one a fetch brought"
#[test]
fn was_there_when_it_was_committed_before_the_turn_started_as_one_a_fetch_brought() {
    let _serial = serial();
    let later = later();
    let Repo { repo } = &start();
    let there = there_of(repo, None);
    let start = head(repo);
    write_file(repo, "b.ts", "b");
    commit_all(repo, "fetched");
    assert_eq!(observed(repo, &there, later).made, Vec::<String>::new());
    let moved = moved_since(repo, &Head { head: Some(start), at: Some(later) }, &there).expect("the head moved");
    assert_eq!(moved.under, [head(repo)]);
    assert_eq!(moved.to, Some(head(repo)));
    assert_eq!(moved.arrived, true);
}

// "stays one the session made in the turns after, once a stop saw it as its own"
#[test]
fn stays_one_the_session_made_in_the_turns_after_once_a_stop_saw_it_as_its_own() {
    let _serial = serial();
    let later = later();
    let Repo { repo } = &start();
    let there = there_of(repo, None);
    let start = head(repo);
    write_file(repo, "b.ts", "b");
    commit_all(repo, "agent");
    let seen = observed(repo, &there, now_ms() - 1000);
    assert!(moved_since(repo, &Head { head: Some(start), at: Some(later) }, &seen).is_none());
}

// describe("what a session knows of a repo")

// "still gains the commits of the turn at the stop where it loses a commit git no longer has"
#[test]
fn still_gains_the_commits_of_the_turn_at_the_stop_where_it_loses_a_commit_git_no_longer_has() {
    let _serial = serial();
    let Repo { repo } = &start();
    let there = There { known: vec![head(repo), "1".repeat(40)], made: Vec::new() };
    write_file(repo, "b.ts", "b");
    commit_all(repo, "agent");
    assert_eq!(observed(repo, &there, now_ms() - 1000).made, [head(repo)]);
}

// "loses the commits git no longer has, where it would otherwise tell nothing any more"
#[test]
fn loses_the_commits_git_no_longer_has_where_it_would_otherwise_tell_nothing_any_more() {
    let _serial = serial();
    let Repo { repo } = &start();
    let gone = "1".repeat(40);
    let there = There { known: vec![head(repo), gone], made: Vec::new() };
    assert_eq!(observed(repo, &there, now_ms()).known, [head(repo)]);
}
