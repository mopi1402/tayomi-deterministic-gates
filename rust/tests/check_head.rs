// The port of src/core/check-head.test.ts: a turn that moves HEAD to code it did not write.
mod common;
use common::*;

use deterministic_gates::check::{CheckedTurn, check_turn, start_turn};
use serde_json::{Value, json};
use std::process::{Command, Stdio};

const AS: [&str; 4] = ["-c", "user.name=test", "-c", "user.email=test@test.invalid"];

/// Removes a folder a test made beside its repo, as the finally of the TypeScript test does.
struct Removed(String);

impl Drop for Removed {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

/// git with the identity of the tests before its arguments.
fn git_as(repo: &str, args: &[&str]) -> String {
    git(repo, &[&AS[..], args].concat())
}

/// True when git, run with the identity of the tests, fails: what assert.throws sees.
fn git_as_fails(repo: &str, args: &[&str]) -> bool {
    let ran = Command::new("git")
        .args(AS)
        .args(args)
        .current_dir(repo)
        .stdin(Stdio::null())
        .output()
        .expect("git runs");
    !ran.status.success()
}

fn start(session: &str, repo: &str) {
    start_turn(session, repo).expect("the turn starts");
}

fn check(session: &str, repo: &str) -> CheckedTurn {
    check_turn(session, repo).expect("the turn is checked")
}

/// The checked turn, with what each gate said by its name.
struct Judged {
    turn: CheckedTurn,
}

impl Judged {
    /// The output of the gate, or None when it did not run: undefined in the TypeScript test.
    fn said(&self, name: &str) -> Option<&str> {
        self.turn.outcomes.iter().rfind(|outcome| outcome.name == name).map(|outcome| outcome.output.as_str())
    }
}

fn judged(t: &Turn) -> Judged {
    Judged { turn: check(&t.session, &t.repo) }
}

fn no_files() -> Vec<String> {
    Vec::new()
}

// On main, a.ts. On feature, b.ts and c.ts more. The lint gate names the files it is given, and fails.
fn before_each() -> Turn {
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

// main and feature each change a.ts their own way, then the turn starts on main.
fn start_in_conflict(t: &Turn) {
    let repo = &t.repo;
    write_file(repo, "a.ts", "a, on main");
    commit_all(repo, "main again");
    git(repo, &["checkout", "--quiet", "feature"]);
    write_file(repo, "a.ts", "a, on feature");
    commit_all(repo, "feature again");
    git(repo, &["checkout", "--quiet", "main"]);
    start(&t.session, repo);
}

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

// The turn commits d.ts on main, then rebases main on feature.
fn commit_then_rebase(t: &Turn) {
    let repo = &t.repo;
    start(&t.session, repo);
    write_file(repo, "d.ts", "d");
    commit_all(repo, "agent");
    git_as(repo, &["rebase", "--quiet", "feature"]);
}

// "judges nothing after a checkout alone, and says HEAD moved"
#[test]
fn judges_nothing_after_a_checkout_alone_and_says_head_moved() {
    let _serial = serial();
    let t = before_each();
    start(&t.session, &t.repo);
    git(&t.repo, &["checkout", "--quiet", "feature"]);
    let turn = judged(&t).turn;
    assert_eq!(turn.changed, no_files());
    assert_eq!(turn.outcomes.len(), 0);
    let note = turn.note.clone().unwrap_or_default();
    assert!(matches(&note, "HEAD moved during the turn to code it did not write", ""), "note: {note}");
}

// "judges only the file the turn wrote after a checkout"
#[test]
fn judges_only_the_file_the_turn_wrote_after_a_checkout() {
    let _serial = serial();
    let t = before_each();
    start(&t.session, &t.repo);
    git(&t.repo, &["checkout", "--quiet", "feature"]);
    write_file(&t.repo, "d.ts", "d");
    write_file(&t.repo, "b.ts", "b, edited");
    assert_eq!(judged(&t).said("lint"), Some("b.ts d.ts"));
}

// "judges a file the turn wrote before a checkout that kept it"
#[test]
fn judges_a_file_the_turn_wrote_before_a_checkout_that_kept_it() {
    let _serial = serial();
    let t = before_each();
    start(&t.session, &t.repo);
    write_file(&t.repo, "d.ts", "d");
    git(&t.repo, &["checkout", "--quiet", "feature"]);
    assert_eq!(judged(&t).said("lint"), Some("d.ts"));
}

// "judges what the agent commits on its branch as before, without a note"
#[test]
fn judges_what_the_agent_commits_on_its_branch_as_before_without_a_note() {
    let _serial = serial();
    let t = before_each();
    start(&t.session, &t.repo);
    write_file(&t.repo, "d.ts", "d");
    commit_all(&t.repo, "agent");
    let turn = judged(&t);
    assert_eq!(turn.said("lint"), Some("d.ts"));
    assert_eq!(turn.turn.note, None);
}

// "judges nothing a merge brought, as a pull does"
#[test]
fn judges_nothing_a_merge_brought_as_a_pull_does() {
    let _serial = serial();
    let t = before_each();
    start(&t.session, &t.repo);
    git_as(&t.repo, &["merge", "--quiet", "feature"]);
    assert_eq!(judged(&t).turn.outcomes.len(), 0);
}

// "judges nothing a reset to another commit brought"
#[test]
fn judges_nothing_a_reset_to_another_commit_brought() {
    let _serial = serial();
    let t = before_each();
    start(&t.session, &t.repo);
    git(&t.repo, &["reset", "--quiet", "--hard", "feature"]);
    assert_eq!(judged(&t).turn.outcomes.len(), 0);
}

// "still judges what the turn committed before a rebase, and nothing the rebase brought"
#[test]
fn still_judges_what_the_turn_committed_before_a_rebase_and_nothing_the_rebase_brought() {
    let _serial = serial();
    let t = before_each();
    commit_then_rebase(&t);
    assert_eq!(judged(&t).said("lint"), Some("d.ts"));
}

// "judges the file of a conflict the turn resolved in a merge, and no other file the merge brought"
#[test]
fn judges_the_file_of_a_conflict_the_turn_resolved_in_a_merge_and_no_other_file_the_merge_brought() {
    let _serial = serial();
    let t = before_each();
    start_in_conflict(&t);
    assert!(git_as_fails(&t.repo, &["merge", "--quiet", "feature"]));
    write_file(&t.repo, "a.ts", "a, resolved");
    commit_all(&t.repo, "merge");
    assert_eq!(judged(&t).said("lint"), Some("a.ts"));
}

// "judges the file of a conflict the turn resolved in a rebase"
#[test]
fn judges_the_file_of_a_conflict_the_turn_resolved_in_a_rebase() {
    let _serial = serial();
    let t = before_each();
    start_in_conflict(&t);
    assert!(git_as_fails(&t.repo, &["rebase", "--quiet", "feature"]));
    write_file(&t.repo, "a.ts", "a, resolved");
    git(&t.repo, &["add", "a.ts"]);
    git_as(&t.repo, &["-c", "core.editor=true", "rebase", "--continue"]);
    assert_eq!(judged(&t).said("lint"), Some("a.ts"));
}

// "and back to code the turn knows": the gate says whether the commit it is given as the turn start has d.ts.
fn before_each_back() -> Turn {
    let t = before_each();
    write_file(
        &t.repo,
        "had.mjs",
        r#"import { execFileSync } from "node:child_process"; try { execFileSync("git", ["cat-file", "-e", `${process.argv[2]}:d.ts`], { stdio: "ignore" }); console.log("had d.ts"); } catch { console.log("had no d.ts"); } process.exit(1)"#,
    );
    t.gates(&[json!({ "name": "had", "severity": "error", "files": "\\.ts$", "run": ["had.mjs", "{turn}"] })]);
    t
}

// "is a turn as any other when it leaves a branch and comes back, whatever it committed"
#[test]
fn is_a_turn_as_any_other_when_it_leaves_a_branch_and_comes_back_whatever_it_committed() {
    let _serial = serial();
    let t = before_each_back();
    start(&t.session, &t.repo);
    write_file(&t.repo, "d.ts", "d");
    commit_all(&t.repo, "agent");
    git(&t.repo, &["checkout", "--quiet", "feature"]);
    git(&t.repo, &["checkout", "--quiet", "main"]);
    let turn = judged(&t);
    assert_eq!(turn.said("had"), Some("had no d.ts"));
    assert_eq!(turn.turn.note, None);
}

// "judges what it commits again after a reset to an older commit"
#[test]
fn judges_what_it_commits_again_after_a_reset_to_an_older_commit() {
    let _serial = serial();
    let t = before_each_back();
    start(&t.session, &t.repo);
    git(&t.repo, &["checkout", "--quiet", "feature"]);
    check(&t.session, &t.repo);
    start(&t.session, &t.repo);
    git(&t.repo, &["reset", "--quiet", "--soft", "HEAD~1"]);
    write_file(&t.repo, "d.ts", "d");
    commit_all(&t.repo, "again");
    let turn = judged(&t);
    assert_eq!(turn.said("had"), Some("had no d.ts"));
    assert_eq!(turn.turn.changed, vec!["d.ts".to_string()]);
}

// "gives a gate a turn start without what the turn committed before a rebase"
#[test]
fn gives_a_gate_a_turn_start_without_what_the_turn_committed_before_a_rebase() {
    let _serial = serial();
    let t = before_each_back();
    commit_then_rebase(&t);
    assert_eq!(judged(&t).said("had"), Some("had no d.ts"));
}

// "judges nothing when it goes back to an older commit of its branch"
#[test]
fn judges_nothing_when_it_goes_back_to_an_older_commit_of_its_branch() {
    let _serial = serial();
    let t = before_each();
    git(&t.repo, &["checkout", "--quiet", "feature"]);
    start(&t.session, &t.repo);
    git(&t.repo, &["checkout", "--quiet", "main"]);
    assert_eq!(judged(&t).turn.outcomes.len(), 0);
}

// "judges the file of a conflict the turn resolved in a rebase that applies patches"
#[test]
fn judges_the_file_of_a_conflict_the_turn_resolved_in_a_rebase_that_applies_patches() {
    let _serial = serial();
    let t = before_each();
    start_in_conflict(&t);
    assert!(git_as_fails(&t.repo, &["rebase", "--quiet", "--apply", "feature"]));
    write_file(&t.repo, "a.ts", "a, resolved");
    git(&t.repo, &["add", "a.ts"]);
    git_as(&t.repo, &["rebase", "--continue"]);
    assert_eq!(judged(&t).said("lint"), Some("a.ts"));
}

// "judges what it committed in another worktree and merged, with no note"
#[test]
fn judges_what_it_committed_in_another_worktree_and_merged_with_no_note() {
    let _serial = serial();
    let t = before_each();
    start(&t.session, &t.repo);
    let side = Removed(format!("{}-side", t.repo));
    git(&t.repo, &["worktree", "add", "--quiet", "-b", "side", &side.0]);
    write_file(&side.0, "d.ts", "d");
    commit_all(&side.0, "in a worktree");
    git_as(&t.repo, &["merge", "--quiet", "side"]);
    let turn = judged(&t);
    assert_eq!(turn.said("lint"), Some("d.ts"));
    assert_eq!(turn.turn.note, None);
}

// "judges at the turn that brings it back a commit an earlier turn of the session left on another branch"
#[test]
fn judges_at_the_turn_that_brings_it_back_a_commit_an_earlier_turn_of_the_session_left_on_another_branch() {
    let _serial = serial();
    let t = before_each();
    start(&t.session, &t.repo);
    write_file(&t.repo, "d.ts", "d");
    commit_all(&t.repo, "agent");
    git(&t.repo, &["checkout", "--quiet", "feature"]);
    assert_eq!(judged(&t).turn.outcomes.len(), 0);
    start(&t.session, &t.repo);
    git(&t.repo, &["checkout", "--quiet", "main"]);
    assert_eq!(judged(&t).said("lint"), Some("d.ts"));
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

// "with a compared gate"
const TOOL: &str = r#"import { readdirSync } from "node:fs"; for (const file of readdirSync(".")) if (file.endsWith(".ts")) console.log(`${file}: unused`)"#;

fn dead() -> Value {
    json!({ "name": "dead", "severity": "error", "files": "\\.ts$", "run": ["dead.mjs"], "compare": "turn-start" })
}

// "counts only the lines that name a file of the turn"
#[test]
fn counts_only_the_lines_that_name_a_file_of_the_turn() {
    let _serial = serial();
    let t = before_each();
    write_file(&t.repo, "dead.mjs", TOOL);
    let mut keyed = dead();
    keyed["lineKey"] = json!("^(?<file>[^:]+)");
    t.gates(&[keyed]);
    start(&t.session, &t.repo);
    git(&t.repo, &["checkout", "--quiet", "feature"]);
    write_file(&t.repo, "d.ts", "d");
    assert_eq!(judged(&t).said("dead"), Some("d.ts: unused"));
}

// "does not compare one whose lines name no file, and says so"
#[test]
fn does_not_compare_one_whose_lines_name_no_file_and_says_so() {
    let _serial = serial();
    let t = before_each();
    write_file(&t.repo, "dead.mjs", TOOL);
    t.gates(&[dead()]);
    start(&t.session, &t.repo);
    git(&t.repo, &["checkout", "--quiet", "feature"]);
    write_file(&t.repo, "d.ts", "d");
    let turn = judged(&t).turn;
    assert_eq!(turn.outcomes.first().map(|outcome| outcome.ok), Some(true));
    let note = turn.note.clone().unwrap_or_default();
    assert!(
        matches(&note, "dead not compared: its report of the turn start is of the code HEAD left", ""),
        "note: {note}"
    );
}

// "still compares one whose lines name no file when the turn amends the commit it started on"
#[test]
fn still_compares_one_whose_lines_name_no_file_when_the_turn_amends_the_commit_it_started_on() {
    let _serial = serial();
    let t = before_each();
    write_file(&t.repo, "dead.mjs", TOOL);
    t.gates(&[dead()]);
    start(&t.session, &t.repo);
    write_file(&t.repo, "d.ts", "d");
    git(&t.repo, &["add", "--all"]);
    git_as(&t.repo, &["commit", "--quiet", "--amend", "--no-edit"]);
    let turn = judged(&t);
    assert_eq!(turn.said("dead"), Some("d.ts: unused"));
    assert_eq!(turn.turn.note, None);
}

// "does not hold the turn to a line that came with the only file a pull brought, which the turn then edited"
#[test]
fn does_not_hold_the_turn_to_a_line_that_came_with_the_only_file_a_pull_brought_which_the_turn_then_edited() {
    let _serial = serial();
    let t = before_each();
    write_file(&t.repo, "dead.mjs", TOOL);
    t.gates(&[dead()]);
    start(&t.session, &t.repo);
    git_as(&t.repo, &["merge", "--quiet", "feature"]);
    write_file(&t.repo, "b.ts", "b, edited");
    write_file(&t.repo, "c.ts", "c, edited");
    let turn = judged(&t).turn;
    assert_eq!(turn.outcomes.first().map(|outcome| outcome.ok), Some(true));
    let note = turn.note.clone().unwrap_or_default();
    assert!(matches(&note, "dead not compared", ""), "note: {note}");
}

// "leaves the next turn a report of the code HEAD moved to"
#[test]
fn leaves_the_next_turn_a_report_of_the_code_head_moved_to() {
    let _serial = serial();
    let t = before_each();
    write_file(&t.repo, "dead.mjs", TOOL);
    t.gates(&[dead()]);
    start(&t.session, &t.repo);
    git(&t.repo, &["checkout", "--quiet", "feature"]);
    check(&t.session, &t.repo);
    start(&t.session, &t.repo);
    write_file(&t.repo, "a.ts", "a, edited");
    assert_eq!(judged(&t).turn.outcomes.first().map(|outcome| outcome.ok), Some(true));
}
