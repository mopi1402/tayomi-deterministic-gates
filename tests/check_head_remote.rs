// A turn that moves HEAD to code it did not write, with a remote and with the turns before it.
mod common;
use common::moved_head::*;
use common::*;

use serde_json::json;
use std::process::Command;

// A turn commits d.ts on a branch of its own, and ends back on main.
fn leave_on_side(t: &Turn) {
    let repo = &t.repo;
    start(&t.session, repo);
    git(repo, &["checkout", "--quiet", "-b", "side"]);
    write_file(repo, "d.ts", "d");
    commit_all(repo, "agent");
    git(repo, &["checkout", "--quiet", "main"]);
    check(&t.session, repo);
}
// "with a remote": the bare repo main is pushed to, removed with the test. Declared after the turn, it goes first.
fn before_each_remote(t: &Turn) -> Removed {
    let remote = Removed(format!("{}-remote", t.repo));
    let made = Command::new("git").args(["init", "--quiet", "--bare", &remote.0]).output().expect("git runs");
    assert!(made.status.success(), "git init --bare failed");
    git(&t.repo, &["remote", "add", "origin", &remote.0]);
    git(&t.repo, &["push", "--quiet", "--set-upstream", "origin", "main"]);
    remote
}

// A clone of main of the remote with a commit of its own, dated before the turn, as a commit someone else pushed.
fn clone_with_their_commit(remote: &str, clone: &str) {
    let cloned =
        Command::new("git").args(["clone", "--quiet", "--branch", "main", remote, clone]).output().expect("git runs");
    assert!(cloned.status.success(), "git clone failed: {}", String::from_utf8_lossy(&cloned.stderr));
    write_file(clone, "theirs.ts", "theirs");
    git(clone, &["add", "--all"]);
    let committed = Command::new("git")
        .args(AS)
        .args(["commit", "--quiet", "-m", "theirs"])
        .current_dir(clone)
        .env("GIT_COMMITTER_DATE", "2020-01-01T00:00:00Z")
        .env("GIT_AUTHOR_DATE", "2020-01-01T00:00:00Z")
        .output()
        .expect("git runs");
    assert!(committed.status.success(), "git commit failed: {}", String::from_utf8_lossy(&committed.stderr));
}

// "judges what it commits and pushes, with no note"
#[test]
fn judges_what_it_commits_and_pushes_with_no_note() {
    let _serial = serial();
    let t = before_each();
    let _remote = before_each_remote(&t);
    start(&t.session, &t.repo);
    write_file(&t.repo, "d.ts", "d");
    commit_all(&t.repo, "agent");
    git(&t.repo, &["push", "--quiet", "origin", "main"]);
    let turn = judged(&t);
    assert_eq!(turn.said("lint"), Some("d.ts"));
    assert_eq!(turn.turn.note, None);
}

// "judges at the turn that brings it back a commit an earlier turn pushed on another branch"
#[test]
fn judges_at_the_turn_that_brings_it_back_a_commit_an_earlier_turn_pushed_on_another_branch() {
    let _serial = serial();
    let t = before_each();
    let _remote = before_each_remote(&t);
    start(&t.session, &t.repo);
    git(&t.repo, &["checkout", "--quiet", "-b", "mine"]);
    write_file(&t.repo, "d.ts", "d");
    commit_all(&t.repo, "agent");
    git(&t.repo, &["push", "--quiet", "--set-upstream", "origin", "mine"]);
    git(&t.repo, &["checkout", "--quiet", "main"]);
    assert_eq!(judged(&t).turn.outcomes.len(), 0);
    start(&t.session, &t.repo);
    git(&t.repo, &["checkout", "--quiet", "mine"]);
    assert_eq!(judged(&t).said("lint"), Some("d.ts"));
}

// "judges nothing of an older commit fetched with no branch of the remote, as the pull request of a fork"
#[test]
fn judges_nothing_of_an_older_commit_fetched_with_no_branch_of_the_remote_as_the_pull_request_of_a_fork() {
    let _serial = serial();
    let t = before_each();
    let remote = before_each_remote(&t);
    let fork = Removed(format!("{}-fork", t.repo));
    clone_with_their_commit(&remote.0, &fork.0);
    start(&t.session, &t.repo);
    git(&t.repo, &["fetch", "--quiet", &fork.0, "HEAD"]);
    git(&t.repo, &["checkout", "--quiet", "-b", "pr", "FETCH_HEAD"]);
    assert_eq!(judged(&t).turn.outcomes.len(), 0);
}

// "judges nothing a pull brought from the remote"
#[test]
fn judges_nothing_a_pull_brought_from_the_remote() {
    let _serial = serial();
    let t = before_each();
    let remote = before_each_remote(&t);
    let other = Removed(format!("{}-other", t.repo));
    clone_with_their_commit(&remote.0, &other.0);
    git(&other.0, &["push", "--quiet", "origin", "HEAD:main"]);
    start(&t.session, &t.repo);
    git_as(&t.repo, &["pull", "--quiet", "origin", "main"]);
    write_file(&t.repo, "d.ts", "d");
    assert_eq!(judged(&t).said("lint"), Some("d.ts"));
}

// "still judges a commit it left on another branch after a turn of the session in another repo"
#[test]
fn still_judges_a_commit_it_left_on_another_branch_after_a_turn_of_the_session_in_another_repo() {
    let _serial = serial();
    let t = before_each();
    leave_on_side(&t);
    let other = Removed(temp_repo());
    write_gates(&other.0, &[]);
    start(&t.session, &other.0);
    check(&t.session, &other.0);
    start(&t.session, &t.repo);
    git_as(&t.repo, &["merge", "--quiet", "side"]);
    assert_eq!(judged(&t).said("lint"), Some("d.ts"));
}

// "tells a checkout again once git lost a branch the session knew"
#[test]
fn tells_a_checkout_again_once_git_lost_a_branch_the_session_knew() {
    let _serial = serial();
    let t = before_each();
    let repo = &t.repo;
    git(repo, &["checkout", "--quiet", "-b", "gone"]);
    write_file(repo, "gone.ts", "gone");
    commit_all(repo, "gone");
    git(repo, &["checkout", "--quiet", "main"]);
    start(&t.session, repo);
    check(&t.session, repo);
    git(repo, &["branch", "--quiet", "-D", "gone"]);
    git(repo, &["reflog", "expire", "--expire=now", "--all"]);
    git(repo, &["gc", "--quiet", "--prune=now"]);
    start(&t.session, repo);
    check(&t.session, repo);
    start(&t.session, repo);
    git(repo, &["checkout", "--quiet", "feature"]);
    assert_eq!(judged(&t).turn.outcomes.len(), 0);
}

// "judges nothing when it goes back to main from a branch the session committed on in an earlier turn"
#[test]
fn judges_nothing_when_it_goes_back_to_main_from_a_branch_the_session_committed_on_in_an_earlier_turn() {
    let _serial = serial();
    let t = before_each();
    start(&t.session, &t.repo);
    git(&t.repo, &["checkout", "--quiet", "-b", "mine"]);
    write_file(&t.repo, "d.ts", "d");
    commit_all(&t.repo, "agent");
    assert_eq!(judged(&t).said("lint"), Some("d.ts"));
    start(&t.session, &t.repo);
    git(&t.repo, &["checkout", "--quiet", "main"]);
    let back = judged(&t).turn;
    assert_eq!(back.outcomes.len(), 0);
    let note = back.note.clone().unwrap_or_default();
    assert!(matches(&note, "HEAD moved during the turn", ""), "note: {note}");
    start(&t.session, &t.repo);
    git(&t.repo, &["checkout", "--quiet", "mine"]);
    write_file(&t.repo, "e.ts", "e");
    assert_eq!(judged(&t).said("lint"), Some("e.ts"));
}

// "still judges what it committed when the agent stops again after a send-back"
#[test]
fn still_judges_what_it_committed_when_the_agent_stops_again_after_a_send_back() {
    let _serial = serial();
    let t = before_each();
    start(&t.session, &t.repo);
    write_file(&t.repo, "d.ts", "d");
    commit_all(&t.repo, "agent");
    assert_eq!(judged(&t).said("lint"), Some("d.ts"));
    assert_eq!(judged(&t).said("lint"), Some("d.ts"));
}

// "judges what it committed in the main worktree when a later turn merges it from another worktree"
#[test]
fn judges_what_it_committed_in_the_main_worktree_when_a_later_turn_merges_it_from_another_worktree() {
    let _serial = serial();
    let t = before_each();
    leave_on_side(&t);
    let linked = Removed(format!("{}-linked", t.repo));
    git(&t.repo, &["worktree", "add", "--quiet", "-b", "linked", &linked.0]);
    start(&t.session, &linked.0);
    git_as(&linked.0, &["merge", "--quiet", "side"]);
    let turn = check(&t.session, &linked.0);
    let lint = turn.outcomes.iter().find(|outcome| outcome.name == "lint").map(|outcome| outcome.output.as_str());
    assert_eq!(lint, Some("d.ts"));
}

// "gives a gate the commit HEAD moved to as the turn start"
#[test]
fn gives_a_gate_the_commit_head_moved_to_as_the_turn_start() {
    let _serial = serial();
    let t = before_each();
    write_file(&t.repo, "start.mjs", "console.log(process.argv[2]); process.exit(1)");
    t.gates(&[json!({ "name": "start", "severity": "error", "files": "\\.ts$", "run": ["start.mjs", "{turn}"] })]);
    start(&t.session, &t.repo);
    git(&t.repo, &["checkout", "--quiet", "feature"]);
    write_file(&t.repo, "d.ts", "d");
    let feature = git(&t.repo, &["rev-parse", "feature"]);
    assert_eq!(judged(&t).said("start"), Some(feature.as_str()));
}
