// The port of src/core/projects.test.ts, test for test.
mod common;
use common::*;

use deterministic_gates::projects::{Project, dirs_of, projects_of};

/// What beforeEach and afterEach give each test: a folder of its own, removed at the end.
struct Root {
    root: String,
}

fn root() -> Root {
    Root { root: temp_dir("gates-projects-") }
}

impl Root {
    /// Writes empty files, with the folders above them.
    fn files(&self, paths: &[&str]) {
        for path in paths {
            write_file(&self.root, path, "");
        }
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        remove(&self.root);
    }
}

fn list(files: &[&str]) -> Vec<String> {
    files.iter().map(|file| file.to_string()).collect()
}

/// assert.deepEqual on projects: a folder and its files, and no other field.
fn assert_projects(projects: Vec<Project>, expected: &[(&str, &[&str])]) {
    assert!(projects.iter().all(|project| project.dirs.is_none()), "a project holds dirs: {projects:?}");
    let read: Vec<(String, Vec<String>)> = projects.into_iter().map(|project| (project.dir, project.files)).collect();
    let expected: Vec<(String, Vec<String>)> =
        expected.iter().map(|(dir, files)| (dir.to_string(), list(files))).collect();
    assert_eq!(read, expected);
}

// describe("the projects of the changed files")

// "are the nearest folders above them that hold the marker, each with its files relative to it"
#[test]
fn are_the_nearest_folders_above_them_that_hold_the_marker_each_with_its_files_relative_to_it() {
    let _serial = serial();
    let made = root();
    made.files(&["api/go.mod", "api/main.go", "api/pkg/sum.go", "jobs/go.mod", "jobs/main.go"]);
    assert_projects(
        projects_of(&made.root, "go.mod", &list(&["jobs/main.go", "api/pkg/sum.go", "api/main.go"])),
        &[("api", &["pkg/sum.go", "main.go"]), ("jobs", &["main.go"])],
    );
}

// "tell a module nested in another from the one around it"
#[test]
fn tell_a_module_nested_in_another_from_the_one_around_it() {
    let _serial = serial();
    let made = root();
    made.files(&["cli/go.mod", "cli/main.go", "cli/test/go.mod", "cli/test/run.go"]);
    assert_projects(
        projects_of(&made.root, "go.mod", &list(&["cli/main.go", "cli/test/run.go"])),
        &[("cli", &["main.go"]), ("cli/test", &["run.go"])],
    );
}

// "leave out a file with no marker above it"
#[test]
fn leave_out_a_file_with_no_marker_above_it() {
    let _serial = serial();
    let made = root();
    made.files(&["api/go.mod", "api/main.go", "docs/tool.go", "root.go"]);
    assert_projects(
        projects_of(&made.root, "go.mod", &list(&["docs/tool.go", "root.go", "api/main.go"])),
        &[("api", &["main.go"])],
    );
}

// "hold a deleted file, even when its folder went with it"
#[test]
fn hold_a_deleted_file_even_when_its_folder_went_with_it() {
    let _serial = serial();
    let made = root();
    made.files(&["api/go.mod"]);
    assert_projects(
        projects_of(&made.root, "go.mod", &list(&["api/gone.go", "api/old/pkg/gone.go"])),
        &[("api", &["gone.go", "old/pkg/gone.go"])],
    );
}

// "hold nothing of a module deleted with its marker"
#[test]
fn hold_nothing_of_a_module_deleted_with_its_marker() {
    let _serial = serial();
    let made = root();
    made.files(&["api/go.mod"]);
    assert_projects(projects_of(&made.root, "go.mod", &list(&["gone/go.mod", "gone/main.go"])), &[]);
}

// "hold the marker itself, in its own folder"
#[test]
fn hold_the_marker_itself_in_its_own_folder() {
    let _serial = serial();
    let made = root();
    made.files(&["api/go.mod"]);
    assert_projects(projects_of(&made.root, "go.mod", &list(&["api/go.mod"])), &[("api", &["go.mod"])]);
}

// "name the root of the repo by a dot"
#[test]
fn name_the_root_of_the_repo_by_a_dot() {
    let _serial = serial();
    let made = root();
    made.files(&["go.mod", "main.go", "pkg/sum.go"]);
    assert_projects(
        projects_of(&made.root, "go.mod", &list(&["main.go", "pkg/sum.go"])),
        &[(".", &["main.go", "pkg/sum.go"])],
    );
}

// "never look for the marker above the root"
#[test]
fn never_look_for_the_marker_above_the_root() {
    let _serial = serial();
    let made = root();
    made.files(&["go.mod", "repo/main.go"]);
    assert_projects(projects_of(&join(&made.root, "repo"), "go.mod", &list(&["main.go"])), &[]);
}

// describe("the folders of the changed files")

// "are named once each and sorted, with ./ in front and a dot for the folder itself"
#[test]
fn are_named_once_each_and_sorted_with_dot_slash_in_front_and_a_dot_for_the_folder_itself() {
    let _serial = serial();
    let made = root();
    made.files(&["main.go", "pkg/sum.go", "pkg/sub.go", "pkg/deep/x.go", "cmd/run.go"]);
    assert_eq!(
        dirs_of(&made.root, &list(&["pkg/sum.go", "main.go", "pkg/deep/x.go", "cmd/run.go", "pkg/sub.go"])),
        [".", "./cmd", "./pkg", "./pkg/deep"]
    );
}

// "keep the folder of a deleted file, and leave out a folder that is gone"
#[test]
fn keep_the_folder_of_a_deleted_file_and_leave_out_a_folder_that_is_gone() {
    let _serial = serial();
    let made = root();
    made.files(&["pkg/sum.go"]);
    assert_eq!(dirs_of(&made.root, &list(&["pkg/deleted.go", "gone/x.go"])), ["./pkg"]);
}

// "are none for no file"
#[test]
fn are_none_for_no_file() {
    let _serial = serial();
    let made = root();
    assert_eq!(dirs_of(&made.root, &[]), Vec::<String>::new());
}
