// The port of src/core/snapshot.test.ts, test for test.
mod common;
use common::*;

use deterministic_gates::js::now_ms;
use deterministic_gates::snapshot::{files_as, has_commit, last_commit, list_files, snapshot, working_tree, working_tree_of};

/// What beforeEach and afterEach give each test: a repo of its own, removed at the end.
struct Repo {
    repo: String,
}

fn start() -> Repo {
    let repo = temp_repo();
    write_file(&repo, ".gitignore", "ignored.ts\n");
    write_file(&repo, "kept.ts", "1");
    write_file(&repo, "edited.ts", "1");
    write_file(&repo, "removed.ts", "1");
    commit_all(&repo, "start");
    write_file(&repo, "edited.ts", "2");
    write_file(&repo, "before.ts", "untracked before the turn");
    Repo { repo }
}

impl Drop for Repo {
    fn drop(&mut self) {
        remove(&self.repo);
    }
}

/// The commit of a snapshot.
fn commit(repo: &str) -> String {
    snapshot(repo).expect("a snapshot").0
}

/// The tree of a snapshot.
fn tree(repo: &str) -> String {
    snapshot(repo).expect("a snapshot").1
}

/// changedSince with no end, which the TypeScript engine then takes from the working tree.
fn changed_since(repo: &str, start: &str) -> Vec<String> {
    let end = working_tree(repo).expect("a working tree");
    deterministic_gates::snapshot::changed_since(repo, start, &end).expect("the changed files")
}

// describe("a turn")

// "holds what changed after its start, untracked and deleted files included, ignored ones left out"
#[test]
fn holds_what_changed_after_its_start_untracked_and_deleted_files_included_ignored_ones_left_out() {
    let _serial = serial();
    let Repo { repo } = &start();
    let start = commit(repo);
    write_file(repo, "edited.ts", "3");
    write_file(repo, "new.ts", "added in the turn");
    write_file(repo, "ignored.ts", "ignored");
    remove(&join(repo, "removed.ts"));
    assert_eq!(changed_since(repo, &start), ["edited.ts", "new.ts", "removed.ts"]);
}

// "names a changed file as it is, accents and spaces included"
#[test]
fn names_a_changed_file_as_it_is_accents_and_spaces_included() {
    let _serial = serial();
    let Repo { repo } = &start();
    let start = commit(repo);
    write_file(repo, "café crème.ts", "added in the turn");
    assert_eq!(changed_since(repo, &start), ["café crème.ts"]);
}

// "sees a file rewritten to the same size within the second the index was written"
#[test]
fn sees_a_file_rewritten_to_the_same_size_within_the_second_the_index_was_written() {
    let _serial = serial();
    let Repo { repo } = &start();
    // Git trusts a file's size and date only when the index is older than the file, so a copy of the index that takes
    // a newer date hides this rewrite.
    sleep((1000 - now_ms().rem_euclid(1000)) as u64);
    write_file(repo, "kept.ts", "a");
    git(repo, &["add", "kept.ts"]);
    write_file(repo, "kept.ts", "b");
    sleep(1100);
    assert_eq!(git(repo, &["show", &format!("{}:kept.ts", commit(repo))]), "b");
}

// "sees a staged change and an unstaged change on top of it"
#[test]
fn sees_a_staged_change_and_an_unstaged_change_on_top_of_it() {
    let _serial = serial();
    let Repo { repo } = &start();
    write_file(repo, "kept.ts", "staged");
    git(repo, &["add", "kept.ts"]);
    let start = commit(repo);
    write_file(repo, "kept.ts", "edited after staging");
    assert_eq!(changed_since(repo, &start), ["kept.ts"]);
}

// "holds the same tree when the files are the same, and another one when they change"
#[test]
fn holds_the_same_tree_when_the_files_are_the_same_and_another_one_when_they_change() {
    let _serial = serial();
    let Repo { repo } = &start();
    let first = tree(repo);
    assert_eq!(tree(repo), first);
    write_file(repo, "edited.ts", "3");
    assert_ne!(tree(repo), first);
}

// "tells a start git still has from one it pruned"
#[test]
fn tells_a_start_git_still_has_from_one_it_pruned() {
    let _serial = serial();
    let Repo { repo } = &start();
    assert_eq!(has_commit(repo, &commit(repo)), true);
    assert_eq!(has_commit(repo, "0123456789abcdef0123456789abcdef01234567"), false);
}

// "runs from the last commit when its start was not recorded"
#[test]
fn runs_from_the_last_commit_when_its_start_was_not_recorded() {
    let _serial = serial();
    let Repo { repo } = &start();
    assert_eq!(changed_since(repo, &last_commit(repo).expect("a commit")), ["before.ts", "edited.ts"]);
}

// "runs from nothing in a repo with no commit yet"
#[test]
fn runs_from_nothing_in_a_repo_with_no_commit_yet() {
    let _serial = serial();
    let _made = start();
    let empty = Repo { repo: temp_repo() };
    write_file(&empty.repo, "first.ts", "1");
    assert_eq!(changed_since(&empty.repo, &last_commit(&empty.repo).expect("a commit")), ["first.ts"]);
}

// "records the files listed, so a file gone since the listing is left out without an error"
#[test]
fn records_the_files_listed_so_a_file_gone_since_the_listing_is_left_out_without_an_error() {
    let _serial = serial();
    let Repo { repo } = &start();
    let mut listed: Vec<String> = list_files(repo).unwrap().into_iter().filter(|file| file != "before.ts").collect();
    listed.push("gone.ts".into());
    let tree = working_tree_of(repo, &listed).unwrap();
    remove(&join(repo, "before.ts"));
    assert_eq!(tree, working_tree(repo).unwrap());
}

// "leaves the index, the branch and the status untouched"
#[test]
fn leaves_the_index_the_branch_and_the_status_untouched() {
    let _serial = serial();
    let Repo { repo } = &start();
    git(repo, &["add", "before.ts"]);
    let status = git(repo, &["status", "--porcelain"]);
    let head = git(repo, &["rev-parse", "HEAD"]);
    snapshot(repo).expect("a snapshot");
    assert_eq!(git(repo, &["status", "--porcelain"]), status);
    assert_eq!(git(repo, &["rev-parse", "HEAD"]), head);
}

// describe("filesAs")

// "reads files as a commit holds them, however long or named, and nothing for one the commit does not have"
#[test]
fn reads_files_as_a_commit_holds_them_however_long_or_named_and_nothing_for_one_the_commit_does_not_have() {
    let _serial = serial();
    let repo = &temp_repo();
    let long = "x".repeat(2 * 1024 * 1024);
    write_file(repo, "long.json", &long);
    write_file(repo, "é à.ts", "accentué\n");
    write_file(repo, "\nbreak.ts", "after a break");
    write_file(repo, "empty.ts", "");
    write_file(repo, "dir/in.ts", "inside");
    commit_all(repo, "one");
    write_file(repo, "dir/in.ts", "changed since");
    let names = ["long.json", "missing.json", "é à.ts", "\nbreak.ts", "empty.ts", "dir/in.ts", "dir"].map(String::from);
    let read = files_as(repo, "HEAD", &names);
    let none = files_as(repo, "HEAD", &[]);
    remove(repo);
    let text = |text: &str| Some(text.to_string());
    assert_eq!(read.unwrap(), [Some(long), None, text("accentué\n"), text("after a break"), text(""), text("inside"), None]);
    assert_eq!(none.unwrap(), Vec::<Option<String>>::new());
}

// "reads a thousand files in less than five seconds"
#[test]
fn reads_a_thousand_files_in_less_than_five_seconds() {
    let _serial = serial();
    let repo = &temp_repo();
    let names: Vec<String> = (0..1000).map(|at| format!("src/file-{at}.go")).collect();
    for name in &names {
        write_file(repo, name, &format!("package src // {name}\n"));
    }
    commit_all(repo, "one");
    let started = std::time::Instant::now();
    let read = files_as(repo, "HEAD", &names);
    let ms = started.elapsed().as_millis();
    remove(repo);
    assert_eq!(read.unwrap()[999].as_deref(), Some("package src // src/file-999.go\n"));
    assert!(ms < 5000, "{ms} ms");
}

// describe("a file whose name starts with a space or a line break")

// "is listed and counted as changed, at the root of the repo too"
#[test]
fn is_listed_and_counted_as_changed_at_the_root_of_the_repo_too() {
    let _serial = serial();
    let Repo { repo } = &start();
    let start = commit(repo);
    write_file(repo, " lead.ts", "1");
    write_file(repo, "\nbreak.ts", "1");
    assert_eq!(changed_since(repo, &start), ["\nbreak.ts", " lead.ts"]);
    assert!(list_files(repo).expect("the files").contains(&" lead.ts".to_string()));
}
