// What the engine asks git, held on the git of the machine and on the one the tests keep in memory: the same
// answers, so that a test that runs on the second says what the first would.
mod common;
use common::*;

use deterministic_gates::snapshot::Git;
use std::slice::from_ref;

/// A repo of its own on a git, removed at the end.
struct Repo<'a> {
    on: &'a dyn Repos,
    dir: String,
}

impl Repo<'_> {
    fn git(&self) -> &dyn Git {
        self.on.git()
    }

    fn commit_all(&self) -> String {
        self.on.commit_all(&self.dir, "a commit");
        self.git().branch_tips(&self.dir).0.expect("a commit HEAD is on")
    }

    fn changed_since(&self, start: &str) -> Vec<String> {
        let end = self.git().working_tree(&self.dir).expect("a working tree");
        self.git().changed_since(&self.dir, start, &end).expect("the changed files")
    }
}

impl Drop for Repo<'_> {
    fn drop(&mut self) {
        remove(&self.dir);
    }
}

/// Runs the test on each git, in a repo of its own, and says which git it failed on.
fn on_each_git(test: impl Fn(&Repo)) {
    let gits: [(&str, &dyn Repos); 2] = [("the git of the machine", &REAL), ("the git in memory", &*MEMORY)];
    for (name, on) in gits {
        eprintln!("on {name}");
        let dir = temp_dir("gates-test-");
        on.init(&dir);
        test(&Repo { on, dir });
    }
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| name.to_string()).collect()
}

#[test]
fn finds_the_root_of_a_repo_from_a_folder_under_it_and_none_outside_a_repo() {
    on_each_git(|repo| {
        write_file(&repo.dir, "src/deep/a.ts", "a");
        let root = repo.git().repo_root(&join(&repo.dir, "src/deep")).expect("a root");
        assert_eq!(root, std::fs::canonicalize(&repo.dir).expect("the repo").to_string_lossy());
        let outside = temp_dir("gates-test-");
        assert_eq!(repo.git().repo_root(&outside), None);
        remove(&outside);
    });
}

#[test]
fn lists_the_files_of_a_repo_committed_or_not_without_the_ignored_ones() {
    on_each_git(|repo| {
        write_file(&repo.dir, ".gitignore", "ignored.ts\nnode_modules\n");
        write_file(&repo.dir, "committed.ts", "1");
        repo.commit_all();
        write_file(&repo.dir, "src/new.ts", "1");
        write_file(&repo.dir, "ignored.ts", "1");
        write_file(&repo.dir, "src/node_modules/tool/index.js", "1");
        // In no order the engine counts on.
        let mut listed = repo.git().list_files(&repo.dir).expect("the files");
        listed.sort();
        assert_eq!(listed, [".gitignore", "committed.ts", "src/new.ts"]);
    });
}

#[test]
fn names_the_working_tree_the_same_while_no_file_changes_and_otherwise_once_one_does() {
    on_each_git(|repo| {
        write_file(&repo.dir, "a.ts", "1");
        let tree = || repo.git().working_tree(&repo.dir).expect("a working tree");
        let before = tree();
        assert_eq!(tree(), before);
        write_file(&repo.dir, "a.ts", "2");
        assert_ne!(tree(), before);
        write_file(&repo.dir, "a.ts", "1");
        assert_eq!(tree(), before);
    });
}

#[test]
fn tells_the_files_edited_created_and_deleted_since_a_snapshot_without_the_ignored_ones() {
    on_each_git(|repo| {
        write_file(&repo.dir, ".gitignore", "ignored.ts\n");
        for file in ["kept.ts", "edited.ts", "removed.ts", "src/moved.ts"] {
            write_file(&repo.dir, file, "1");
        }
        repo.commit_all();
        write_file(&repo.dir, "before.ts", "there before the snapshot");
        let (start, tree) = repo.git().snapshot(&repo.dir).expect("a snapshot");
        assert_eq!(repo.changed_since(&start), names(&[]));
        assert_eq!(repo.changed_since(&tree), names(&[]));
        write_file(&repo.dir, "edited.ts", "2");
        write_file(&repo.dir, "new.ts", "1");
        write_file(&repo.dir, "ignored.ts", "1");
        remove(&join(&repo.dir, "removed.ts"));
        remove(&join(&repo.dir, "src/moved.ts"));
        write_file(&repo.dir, "lib/moved.ts", "1");
        assert_eq!(repo.changed_since(&start), ["edited.ts", "lib/moved.ts", "new.ts", "removed.ts", "src/moved.ts"]);
    });
}

#[test]
fn takes_a_snapshot_that_moves_no_branch_and_that_it_then_has() {
    on_each_git(|repo| {
        write_file(&repo.dir, "a.ts", "1");
        let head = repo.commit_all();
        write_file(&repo.dir, "a.ts", "2");
        let (start, _) = repo.git().snapshot(&repo.dir).expect("a snapshot");
        assert_ne!(start, head);
        assert!(repo.git().has_commit(&repo.dir, &start));
        assert!(!repo.git().has_commit(&repo.dir, "0123456789012345678901234567890123456789"));
        assert_eq!(repo.git().branch_tips(&repo.dir), (Some(head.clone()), vec![head]));
    });
}

#[test]
fn finds_every_file_new_since_the_empty_commit_and_since_the_last_commit_of_a_repo_with_none() {
    on_each_git(|repo| {
        write_file(&repo.dir, "a.ts", "1");
        write_file(&repo.dir, "src/b.ts", "1");
        assert_eq!(repo.git().branch_tips(&repo.dir), (None, Vec::new()));
        let empty = repo.git().empty_commit(&repo.dir).expect("an empty commit");
        assert_eq!(repo.changed_since(&empty), ["a.ts", "src/b.ts"]);
        let last = repo.git().last_commit(&repo.dir).expect("a last commit");
        assert_eq!(repo.changed_since(&last), ["a.ts", "src/b.ts"]);
    });
}

#[test]
fn gives_the_commit_head_is_on_as_the_last_commit_and_by_its_names() {
    on_each_git(|repo| {
        assert_eq!(repo.git().commit_named(&repo.dir, "HEAD"), None);
        write_file(&repo.dir, "a.ts", "1");
        let head = repo.commit_all();
        assert_eq!(repo.git().last_commit(&repo.dir).as_deref(), Ok(head.as_str()));
        assert_eq!(repo.git().commit_named(&repo.dir, "HEAD"), Some(head.clone()));
        assert_eq!(repo.git().commit_named(&repo.dir, &head), Some(head));
        assert_eq!(repo.git().commit_named(&repo.dir, "no-such-branch"), None);
    });
}

#[test]
fn tells_the_commits_past_the_known_ones_with_their_parents_and_which_commit_holds_which() {
    on_each_git(|repo| {
        write_file(&repo.dir, "a.ts", "1");
        let first = repo.commit_all();
        write_file(&repo.dir, "a.ts", "2");
        let second = repo.commit_all();
        write_file(&repo.dir, "a.ts", "3");
        let third = repo.commit_all();
        let git = repo.git();
        assert!(git.is_in(&repo.dir, &first, &third));
        assert!(git.is_in(&repo.dir, &third, &third));
        assert!(!git.is_in(&repo.dir, &third, &first));
        let past = git.commits_past(&repo.dir, from_ref(&third), from_ref(&first)).expect("the commits past");
        let told: Vec<(String, Vec<String>)> =
            past.iter().map(|commit| (commit.hash.clone(), commit.parents.clone())).collect();
        assert_eq!(told, [(third.clone(), vec![second.clone()]), (second, vec![first.clone()])]);
        let now = deterministic_gates::js::now_ms() as f64 / 1000.0;
        assert!(past.iter().all(|commit| (commit.at - now).abs() < 60.0), "at: {past:?}");
        assert_eq!(git.commits_past(&repo.dir, from_ref(&third), from_ref(&third)).map(|past| past.len()), Ok(0));
        let gone = "0123456789012345678901234567890123456789".to_string();
        assert!(git.commits_past(&repo.dir, &[third], &[gone]).is_err());
    });
}

#[test]
fn reads_files_as_a_commit_holds_them_and_nothing_for_one_it_does_not_have() {
    on_each_git(|repo| {
        write_file(&repo.dir, "a.ts", "as committed\n");
        write_file(&repo.dir, "src/b.ts", "b");
        let head = repo.commit_all();
        write_file(&repo.dir, "a.ts", "edited since");
        let asked = names(&["a.ts", "missing.ts", "src", "src/b.ts"]);
        let read = repo.git().files_as(&repo.dir, &head, &asked).expect("the files");
        assert_eq!(read, [Some("as committed\n".to_string()), None, None, Some("b".to_string())]);
        let (start, _) = repo.git().snapshot(&repo.dir).expect("a snapshot");
        let read = repo.git().files_as(&repo.dir, &start, &names(&["a.ts"])).expect("the files");
        assert_eq!(read, [Some("edited since".to_string())]);
    });
}

#[test]
fn names_a_folder_two_worktrees_would_share_one_per_repo() {
    on_each_git(|repo| {
        let other = temp_dir("gates-test-");
        repo.on.init(&other);
        let shared = repo.git().shared_dir(&repo.dir);
        assert_eq!(repo.git().shared_dir(&repo.dir), shared);
        assert_ne!(repo.git().shared_dir(&other), shared);
        remove(&other);
    });
}
