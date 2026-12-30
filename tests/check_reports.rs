// The check of a turn: the reports of the turn start it compares with, and the ones it leaves.
mod common;
use common::check::*;
use common::*;

use deterministic_gates::check::start_turn;
use deterministic_gates::turn_state::{SendBacks, TurnState, write_turn};
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

// describe: the reports a check leaves for the next turn

fn report_left(changed: &str, kept: bool) {
    let t = compared(r#"console.log("fine")"#);
    start(&t);
    if !changed.is_empty() {
        write_file(&t.repo, changed, "{}");
    }
    check(&t);
    assert_eq!(cached_now(&t), if kept { Some("fine".to_string()) } else { None });
}

// "a turn that changed nothing keeps the start report"
#[test]
fn a_turn_that_changed_nothing_keeps_the_start_report() {
    let _serial = serial();
    report_left("", true);
}

// "a whole-project run keeps its report"
#[test]
fn a_whole_project_run_keeps_its_report() {
    let _serial = serial();
    report_left("a.ts", true);
}

// "a gate that did not run keeps none"
#[test]
fn a_gate_that_did_not_run_keeps_none() {
    let _serial = serial();
    report_left("tsconfig.json", false);
}

// describe: a prompt whose hook is stopped before the reports of its turn start are ready

// "has already started its turn: the send-backs of the turn before are gone"
#[test]
fn has_already_started_its_turn_the_send_backs_of_the_turn_before_are_gone() {
    let _serial = serial();
    let t = compared(r#"setTimeout(() => console.log("old"), 300)"#);
    start(&t);
    check(&t);
    let checked = state(&t);
    assert!(checked.is_some());
    let checked = checked.expect("a turn");
    let sent_back = SendBacks { count: 2.0, waivers: Vec::new(), reports: Vec::new() };
    write_turn(&t.session, &t.repo, &TurnState { send_backs: Some(sent_back), ..checked })
        .expect("the turn is written");
    write_file(&t.repo, "a.ts", "1");
    // The TypeScript test reads the turn while the start still waits for its reports. Here the start runs on a thread
    // of its own, and the turn is read as soon as it is written, which has to be before the start is over.
    let over = Arc::new(AtomicBool::new(false));
    let (git, session, repo, done) = (t.git(), t.session.clone(), t.repo.clone(), over.clone());
    let starting = std::thread::spawn(move || {
        let started = start_turn(git, &session, &repo);
        done.store(true, Ordering::SeqCst);
        started
    });
    let (started, was_over) = loop {
        let was_over = over.load(Ordering::SeqCst);
        let started = state(&t);
        if was_over || started.as_ref().is_some_and(|turn| !turn.checked) {
            break (started, was_over);
        }
        sleep(5);
    };
    assert!(!was_over, "the turn was not started before its reports were ready");
    assert_eq!(started.as_ref().map(|turn| turn.checked), Some(false));
    assert!(started.as_ref().is_some_and(|turn| turn.send_backs.is_none()), "send-backs: {started:?}");
    starting.join().expect("the start ends").expect("the turn starts");
}

// describe: a report out of time as the turn started

// "is no report: the turn says it has none to compare with, where its lines would all be new"
#[test]
fn is_no_report_the_turn_says_it_has_none_to_compare_with_where_its_lines_would_all_be_new() {
    let _serial = serial();
    let t = turn_in_memory();
    write_file(&t.repo, "tool.mjs", r#"setTimeout(() => console.log("old"), 3000)"#);
    t.gates(&[with(&dead(), json!({ "timeoutSeconds": 1 }))]);
    start(&t);
    assert_eq!(state(&t).map(|turn| turn.baselines), Some(Vec::new()));
}

// describe: a report that broke as the turn started

// "serves that turn, but is never kept for the next one"
#[test]
fn serves_that_turn_but_is_never_kept_for_the_next_one() {
    let _serial = serial();
    let t = compared(r#"console.log("boom"); process.exit(2)"#);
    start(&t);
    assert_eq!(state(&t).map(|turn| turn.baselines), Some(vec![("dead".to_string(), "boom".to_string())]));
    assert_eq!(cached_now(&t), None);
}

// describe: a report that broke as the turn started, after a turn that changed nothing

// "is still not kept: the next turn runs the command again"
#[test]
fn is_still_not_kept_the_next_turn_runs_the_command_again() {
    let _serial = serial();
    let t = compared(r#"console.log("boom"); process.exit(2)"#);
    start(&t);
    check(&t);
    assert_eq!(cached_now(&t), None);
}

// describe: a compared gate whose command breaks

// "fails every turn it breaks in, whether it broke as the turn started or since: neither is excused"
#[test]
fn fails_every_turn_it_breaks_in_whether_it_broke_as_the_turn_started_or_since_neither_is_excused() {
    let _serial = serial();
    let t = compared(r#"console.log("boom"); process.exit(2)"#);
    for file in ["a.ts", "b.ts"] {
        start(&t);
        write_file(&t.repo, file, "1");
        let checked = check(&t);
        let outcome = checked.outcomes.first();
        // A gate that is not out of time says undefined in TypeScript, false here.
        assert_eq!(
            outcome.map(|outcome| (outcome.ok, outcome.broken, outcome.timed_out)),
            Some((false, true, false)),
            "{file}"
        );
    }
}

// describe: a compared gate the agent leaves failing

// "fails the next turn too: what a turn added stays new until it is fixed"
#[test]
fn fails_the_next_turn_too_what_a_turn_added_stays_new_until_it_is_fixed() {
    let _serial = serial();
    let t = compared(
        r#"import { existsSync } from "node:fs"; console.log("fine"); if (existsSync("a.ts")) console.log("unused a");"#,
    );
    start(&t);
    write_file(&t.repo, "a.ts", "1");
    assert_eq!(first_output(&check(&t)), Some("unused a"));
    start(&t);
    write_file(&t.repo, "b.ts", "1");
    assert_eq!(first_output(&check(&t)), Some("unused a"));
}
