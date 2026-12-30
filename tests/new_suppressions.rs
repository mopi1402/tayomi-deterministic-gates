// The helper that prints the rule suppressions a turn added, then the helper run as the gates run it.
mod common;
use common::*;

use deterministic_gates::helpers::{Suppression, held_by, new_past, new_suppressions};
use serde_json::json;

fn lines(found: Vec<Suppression>) -> Vec<usize> {
    found.into_iter().map(|suppression| suppression.line).collect()
}

// "finds the suppressions of each language the turn added, with their line"
#[test]
fn finds_the_suppressions_of_each_language_the_turn_added_with_their_line() {
    let _serial = serial();
    let after = [
        "const a = 1;",
        "// eslint-disable-next-line no-console",
        "// @ts-expect-error",
        "import os  # noqa: F401",
        "x = 1  # type: ignore",
        "//nolint:errcheck",
        "// prettier-ignore",
        "/* stylelint-disable-next-line color-named */",
    ]
    .join("\n");
    assert_eq!(lines(new_suppressions(Some("const a = 1;"), &after)), [2, 3, 4, 5, 6, 7, 8]);
}

#[test]
fn finds_the_ways_rust_silences_a_lint_or_the_formatter_and_leaves_an_expect_of_ordinary_code() {
    let _serial = serial();
    let after = [
        "fn main() {}",
        "#[allow(dead_code)]",
        "#![allow(clippy::too_many_arguments)]",
        "#[expect(unused_variables)]",
        "#[cfg_attr(test, allow(unused))]",
        "#[rustfmt::skip]",
        "let read = file.expect(\"a file\");",
        "#[derive(Debug)]",
    ]
    .join("\n");
    assert_eq!(lines(new_suppressions(Some("fn main() {}"), &after)), [2, 3, 4, 5, 6]);
}

// "leaves the suppressions already there as the turn started, moved or not"
#[test]
fn leaves_the_suppressions_already_there_as_the_turn_started_moved_or_not() {
    let _serial = serial();
    let before = "// eslint-disable-next-line no-console\nconsole.log(1);\n";
    let after = "const b = 2;\n// eslint-disable-next-line no-console\nconsole.log(1);\n";
    assert_eq!(new_suppressions(Some(before), after), []);
}

// "finds a suppression that says the same as one already there"
#[test]
fn finds_a_suppression_that_says_the_same_as_one_already_there() {
    let _serial = serial();
    let before = "// eslint-disable-next-line no-console\nconsole.log(1);\n";
    let after = format!("{before}// eslint-disable-next-line no-console\nconsole.log(2);\n");
    assert_eq!(lines(new_suppressions(Some(before), &after)), [3]);
}

// "leaves a suppression at the end of a line the turn changed"
#[test]
fn leaves_a_suppression_at_the_end_of_a_line_the_turn_changed() {
    let _serial = serial();
    assert_eq!(new_suppressions(Some("x = f(a)  # noqa: E501\n"), "x = f(a, b)  # noqa: E501\n"), []);
}

// "counts every suppression of a new file"
#[test]
fn counts_every_suppression_of_a_new_file() {
    let _serial = serial();
    assert_eq!(new_suppressions(None, "# noqa\nprint(1)\n"), [Suppression { line: 1, text: "# noqa".into() }]);
}

// "ignores the words of ordinary code"
#[test]
fn ignores_the_words_of_ordinary_code() {
    let _serial = serial();
    assert_eq!(new_suppressions(Some(""), "const ignore = { type: 'x' };\nfunction disable() {}\n"), []);
}

/// A turn that starts in a repo whose gate is the one of the catalog, with a file that holds one suppression.
fn turn_on_a_file_with_a_suppression() -> (Agent, String) {
    let run = json!(["{engine}/helpers/new-suppressions.ts", "{turn}", "{files}"]);
    let gate = json!({ "name": "no-new-suppressions", "severity": "error", "files": "\\.py$", "run": run });
    let agent = session();
    let repo = agent.repo_with(Some(&json!({ "gates": [gate] }).to_string()));
    write_file(&repo, "a.py", "import os  # noqa: F401\n");
    commit_all(&repo, "start");
    agent.start(&repo, "startup");
    agent.prompt(&repo);
    (agent, repo)
}

// The engine runs this helper itself, so the gate of the catalog is played through a whole turn.
#[test]
fn sends_the_agent_back_for_a_suppression_the_turn_added_as_the_gate_of_the_catalog_runs_it() {
    let _serial = serial();
    let (agent, repo) = turn_on_a_file_with_a_suppression();
    write_file(&repo, "a.py", "import os  # noqa: F401\nimport sys\n");
    assert_eq!(said(&agent.stop(&repo), "decision"), "");
    agent.prompt(&repo);
    write_file(&repo, "a.py", "import os  # noqa: F401\nimport sys  # noqa: F401\n");
    let stopped = agent.stop(&repo);
    assert_eq!(said(&stopped, "decision"), "block");
    let reason = said(&stopped, "reason");
    assert!(
        reason.contains("New rule suppressions: fix the code, never the check.\na.py:2: import sys  # noqa: F401"),
        "{reason}"
    );
}

// A file the turn moved, or split, holds what the file it came from held: the gate is given no file the turn removed.
#[test]
fn leaves_in_a_file_the_turn_created_the_suppressions_of_the_files_it_removed_each_one_once() {
    let _serial = serial();
    let mut held = held_by(&["import os  # noqa: F401\n", "import re  # noqa: F401\n"]);
    assert_eq!(new_past(&mut held, "import os  # noqa: F401\nimport re  # noqa: F401\n"), []);
    let again = new_past(&mut held, "import os  # noqa: F401\n");
    assert_eq!(again, [Suppression { line: 1, text: "import os  # noqa: F401".into() }]);
}

// The files the turn removed are asked to the real git.
#[test]
fn leaves_the_suppressions_of_a_file_the_turn_moved_and_finds_one_more_in_a_file_it_created() {
    let _serial = serial();
    let (agent, repo) = turn_on_a_file_with_a_suppression();
    std::fs::remove_file(join(&repo, "a.py")).expect("removed");
    write_file(&repo, "moved/a.py", "import os  # noqa: F401\n");
    assert_eq!(said(&agent.stop(&repo), "decision"), "");
    agent.prompt(&repo);
    write_file(&repo, "b.py", "import os  # noqa: F401\n");
    let stopped = agent.stop(&repo);
    assert_eq!(said(&stopped, "decision"), "block");
    assert!(said(&stopped, "reason").contains("b.py:1: import os  # noqa: F401"), "{}", said(&stopped, "reason"));
}
