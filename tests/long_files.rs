// The helper that tells the files a turn left too long, then the helper run as the gates run it.
mod common;
use common::*;

use deterministic_gates::helpers::{Length, line_count, options_of, too_long};
use serde_json::json;

const MAX: usize = 10;

fn words(args: &[&str]) -> Vec<String> {
    args.iter().map(|word| word.to_string()).collect()
}

fn length(file: &str, was: Option<usize>, now: usize) -> Length {
    Length { file: file.to_string(), was, now }
}

fn lines(count: usize) -> String {
    "line\n".repeat(count)
}

// "counts the lines of a text, whether or not a line break ends the last"
#[test]
fn counts_the_lines_of_a_text_whether_or_not_a_line_break_ends_the_last() {
    assert_eq!(line_count(""), 0);
    assert_eq!(line_count("one\n"), 1);
    assert_eq!(line_count("one\ntwo"), 2);
    assert_eq!(line_count("one\n\n\n"), 3);
}

// "reads the limit wherever it stands, and 300 without one"
#[test]
fn reads_the_limit_wherever_it_stands_and_300_without_one() {
    assert_eq!(options_of(&words(&["a.ts", "b.ts"])), Ok((300, words(&["a.ts", "b.ts"]))));
    assert_eq!(options_of(&words(&["--max", "120", "a.ts"])), Ok((120, words(&["a.ts"]))));
    assert_eq!(options_of(&words(&["a.ts", "--max", "120"])), Ok((120, words(&["a.ts"]))));
}

// "refuses a limit that is not a number of lines"
#[test]
fn refuses_a_limit_that_is_not_a_number_of_lines() {
    let refused = Err("--max takes a number of lines.".to_string());
    assert_eq!(options_of(&words(&["--max", "many", "a.ts"])), refused);
    assert_eq!(options_of(&words(&["--max", "0", "a.ts"])), refused);
    assert_eq!(options_of(&words(&["a.ts", "--max"])), refused);
}

// "refuses a file the turn created above the limit"
#[test]
fn refuses_a_file_the_turn_created_above_the_limit() {
    assert_eq!(too_long(&[length("new.ts", None, 11)], 0, MAX), ["new.ts: 11 lines, 10 allowed"]);
}

// "leaves a file at the limit, and one under it"
#[test]
fn leaves_a_file_at_the_limit_and_one_under_it() {
    let found = too_long(&[length("new.ts", None, 10), length("old.ts", Some(3), 9)], 0, MAX);
    assert_eq!(found, [] as [String; 0]);
}

// "refuses a file the turn took above the limit, and says how long it was"
#[test]
fn refuses_a_file_the_turn_took_above_the_limit_and_says_how_long_it_was() {
    assert_eq!(too_long(&[length("old.ts", Some(8), 12)], 0, MAX), ["old.ts: 12 lines, 8 before, 10 allowed"]);
}

// "refuses a file already too long that the turn made longer"
#[test]
fn refuses_a_file_already_too_long_that_the_turn_made_longer() {
    assert_eq!(too_long(&[length("old.ts", Some(40), 41)], 0, MAX), ["old.ts: 41 lines, 40 before, 10 allowed"]);
}

// "leaves a file already too long that the turn edited without making it longer"
#[test]
fn leaves_a_file_already_too_long_that_the_turn_edited_without_making_it_longer() {
    let found = too_long(&[length("same.ts", Some(40), 40), length("shorter.ts", Some(40), 25)], 0, MAX);
    assert_eq!(found, [] as [String; 0]);
}

// "leaves a long file the turn moved, and the parts it split one into"
#[test]
fn leaves_a_created_file_no_longer_than_the_longest_file_the_turn_removed() {
    let moved = too_long(&[length("moved/old.ts", None, 40)], 40, MAX);
    let split = too_long(&[length("new.ts", None, 25), length("part.ts", None, 15)], 40, MAX);
    assert_eq!([moved, split], [[] as [String; 0], []]);
}

// "refuses a created file longer than any file the turn removed"
#[test]
fn refuses_a_created_file_longer_than_any_file_the_turn_removed() {
    assert_eq!(too_long(&[length("new.ts", None, 21)], 20, MAX), ["new.ts: 21 lines, 10 allowed"]);
}

fn gate() -> String {
    let run = json!(["{engine}/helpers/long-files.ts", "{turn}", "--max", "10", "{files}"]);
    let gate = json!({ "name": "no-new-long-files", "severity": "error", "files": "\\.py$", "run": run });
    json!({ "gates": [gate] }).to_string()
}

// The engine runs this helper itself, so the gate of the catalog is played through a whole turn.
#[test]
fn sends_the_agent_back_for_a_file_the_turn_made_too_long_as_the_gate_of_the_catalog_runs_it() {
    let _serial = serial();
    let agent = session();
    let repo = agent.repo_with(Some(&gate()));
    write_file(&repo, "a.py", &lines(8));
    commit_all(&repo, "start");
    agent.start(&repo, "startup");
    agent.prompt(&repo);
    write_file(&repo, "a.py", &lines(10));
    assert_eq!(said(&agent.stop(&repo), "decision"), "");
    agent.prompt(&repo);
    write_file(&repo, "a.py", &lines(12));
    let stopped = agent.stop(&repo);
    assert_eq!(said(&stopped, "decision"), "block");
    let reason = said(&stopped, "reason");
    let own = "Files the turn made too long: a long file holds several jobs, give each a file of its own.";
    assert!(reason.contains(&format!("{own}\na.py: 12 lines, 10 before, 10 allowed")), "{reason}");
}

// The files the turn removed are asked to the real git: the gate is given only the ones the turn left.
#[test]
fn leaves_a_long_file_the_turn_moved_and_refuses_one_longer_than_the_file_it_removed() {
    let _serial = serial();
    let agent = session();
    let repo = agent.repo_with(Some(&gate()));
    write_file(&repo, "old.py", &lines(40));
    commit_all(&repo, "start");
    agent.start(&repo, "startup");
    agent.prompt(&repo);
    std::fs::remove_file(join(&repo, "old.py")).expect("removed");
    write_file(&repo, "moved/old.py", &lines(40));
    assert_eq!(said(&agent.stop(&repo), "decision"), "");
    agent.prompt(&repo);
    std::fs::remove_file(join(&repo, "moved/old.py")).expect("removed");
    write_file(&repo, "new.py", &lines(41));
    let stopped = agent.stop(&repo);
    assert_eq!(said(&stopped, "decision"), "block");
    assert!(said(&stopped, "reason").contains("new.py: 41 lines, 10 allowed"), "{}", said(&stopped, "reason"));
}
