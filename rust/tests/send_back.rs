// The port of src/core/send-back.test.ts, test for test.
mod common;
use common::*;

use deterministic_gates::run::Outcome;
use deterministic_gates::send_back::{Said, fingerprint, judge, waives_of};
use deterministic_gates::turn_state::SendBacks;

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(first, second)| (first.to_string(), second.to_string())).collect()
}

/// What a message waives, as pairs of a gate and its reason.
fn waived_by(message: &str) -> Vec<(String, String)> {
    waives_of(message).into_iter().map(|said| (said.gate, said.reason)).collect()
}

fn said(gate: &str, reason: &str) -> Said {
    Said { gate: gate.into(), reason: reason.into() }
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| name.to_string()).collect()
}

// describe("waivesOf")

// "reads each waive line of the message, with its reason between quotes or parentheses"
#[test]
fn reads_each_waive_line_of_the_message_with_its_reason_between_quotes_or_parentheses() {
    let _serial = serial();
    let message = [
        "I leave two gates red.",
        "",
        "[deterministic-gates:no-new-dead-code]: waive \"isReady kept, as asked\"",
        "[deterministic-gates:lint]: waive 'the rule contradicts the task'",
        "[deterministic-gates:tests]: waive (a question for you first)",
    ]
    .join("\n");
    assert_eq!(
        waived_by(&message),
        pairs(&[
            ("no-new-dead-code", "isReady kept, as asked"),
            ("lint", "the rule contradicts the task"),
            ("tests", "a question for you first"),
        ])
    );
}

// "reads nothing from another tag, prose, or a line with no reason"
#[test]
fn reads_nothing_from_another_tag_prose_or_a_line_with_no_reason() {
    let _serial = serial();
    let message = [
        "[view:lint]: waive \"not ours\"",
        "Write [deterministic-gates:lint]: waive \"reason\" to waive it.",
        "[deterministic-gates:lint]: waive",
    ]
    .join("\n");
    assert_eq!(waived_by(&message), pairs(&[]));
}

// describe("fingerprint")

// "stays the same when only numbers move, and changes with what the report says"
#[test]
fn stays_the_same_when_only_numbers_move_and_changes_with_what_the_report_says() {
    let _serial = serial();
    assert_eq!(
        fingerprint("src/a.ts:12 unused isReady\n  in 40 ms"),
        fingerprint("src/a.ts:15 unused isReady\nin 9 ms")
    );
    assert_ne!(fingerprint("src/a.ts:12 unused isReady"), fingerprint("src/a.ts:12 unused isDone"));
}

// describe("judge")

fn red(name: &str, output: &str) -> Outcome {
    Outcome { output: output.into(), ..outcome(name, false) }
}

// "binds a waiver to the report of the last check, and lets it fall once the report changes"
#[test]
fn binds_a_waiver_to_the_report_of_the_last_check_and_lets_it_fall_once_the_report_changes() {
    let _serial = serial();
    let first = judge(&ran(vec![red("lint", "one")], &[], 20.0).outcomes, &[], names(&["lint"]), 5.0, None);
    assert_eq!(first.send_back, true);
    let same = judge(
        &ran(vec![red("lint", "one")], &[], 20.0).outcomes,
        &[said("lint", "r")],
        names(&["lint"]),
        5.0,
        Some(first.state.clone()),
    );
    assert_eq!(same.send_back, false);
    assert_eq!(same.waived, pairs(&[("lint", "r")]));
    let changed = judge(
        &ran(vec![red("lint", "two")], &[], 20.0).outcomes,
        &[said("lint", "r")],
        names(&["lint"]),
        5.0,
        Some(first.state.clone()),
    );
    assert_eq!(changed.send_back, true);
    assert_eq!(changed.fallen, ["lint"]);
}

// "lets go a waive line for a gate that is not red, and names one no gate has"
#[test]
fn lets_go_a_waive_line_for_a_gate_that_is_not_red_and_names_one_no_gate_has() {
    let _serial = serial();
    let judged = judge(
        &ran(vec![outcome("lint", true)], &[], 20.0).outcomes,
        &[said("lint", "r"), said("nope", "r")],
        names(&["lint"]),
        5.0,
        None,
    );
    assert_eq!(judged.waived, pairs(&[]));
    assert_eq!(judged.unknown, ["nope"]);
    assert!(judged.state.waivers.is_empty(), "waivers: {:?}", judged.state.waivers);
}

// "stops sending back at the cap, and counts only the send-backs that happen"
#[test]
fn stops_sending_back_at_the_cap_and_counts_only_the_send_backs_that_happen() {
    let _serial = serial();
    let capped = judge(
        &ran(vec![outcome("lint", false)], &[], 20.0).outcomes,
        &[],
        names(&["lint"]),
        2.0,
        Some(SendBacks { count: 2.0, waivers: Vec::new(), reports: Vec::new() }),
    );
    assert_eq!(capped.send_back, false);
    assert_eq!(capped.count, 2.0);
}
