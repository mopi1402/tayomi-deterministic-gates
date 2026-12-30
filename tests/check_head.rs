// A turn that moves HEAD to code it did not write.
mod common;
use common::moved_head::*;
use common::*;

use serde_json::{Value, json};

fn no_files() -> Vec<String> {
    Vec::new()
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
