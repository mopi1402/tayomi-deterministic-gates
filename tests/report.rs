// What the owner and the agent are told of a check.
mod common;
use common::report::*;
use common::*;

use deterministic_gates::check::{CheckedTurn, Wording};
use deterministic_gates::config::Gate;
use deterministic_gates::js::{len16, strip_vt};
use deterministic_gates::outcome::{Block, Outcome};
use deterministic_gates::report::{duration, excerpt, reports, results, summary};
use serde_json::json;

// The characters a report keeps when the test gives none, as the default of excerpt in report.ts.
const REPORT_CHARS: f64 = 4000.0;

fn shown(text: &str) -> Vec<String> {
    strip_vt(text).split('\n').map(str::to_string).collect()
}

fn reports_of(turn: &CheckedTurn) -> Vec<String> {
    reports(turn, &turn.outcomes)
}

/// A turn that changed these files, where the one gate, lint, looked at none of them.
fn no_gate_ran(changed: &[&str]) -> CheckedTurn {
    CheckedTurn {
        changed: strings(changed),
        outcomes: Vec::new(),
        skipped: strings(&["lint"]),
        ms: 5.0,
        ..Default::default()
    }
}

fn no_waiver() -> Vec<(String, String)> {
    Vec::new()
}

// "reads in milliseconds under a second, in seconds above"
#[test]
fn reads_in_milliseconds_under_a_second_in_seconds_above() {
    let _serial = serial();
    assert_eq!(duration(404.4), "404 ms");
    assert_eq!(duration(5012.0), "5.0 s");
}

// "keeps a short report whole"
#[test]
fn keeps_a_short_report_whole() {
    let _serial = serial();
    assert_eq!(excerpt("lint report", REPORT_CHARS), "lint report");
}

// "keeps the start and the end of a long report, where tools put the problem"
#[test]
fn keeps_the_start_and_the_end_of_a_long_report_where_tools_put_the_problem() {
    let _serial = serial();
    let kept = excerpt(&format!("first line{}last line", "x".repeat(10_000)), REPORT_CHARS);
    assert!(kept.starts_with("first line"));
    assert!(kept.ends_with("last line"));
    assert!(matches(&kept, "characters cut", ""));
    assert!(len16(&kept) < 4100);
}

// "cuts a long list between two lines, and counts the lines cut"
#[test]
fn cuts_a_long_list_between_two_lines_and_counts_the_lines_cut() {
    let _serial = serial();
    let lines: Vec<String> = (0..200).map(|at| format!("src/file-{at}.ts:1-9 ~ src/other-{at}.ts:20-28")).collect();
    let excerpted = excerpt(&lines.join("\n"), REPORT_CHARS);
    let kept: Vec<String> = excerpted.split('\n').map(str::to_string).collect();
    let cut = kept.iter().position(|line| line.starts_with("[...")).expect("a line that says the cut");
    assert_eq!(kept[cut], format!("[... {} lines cut ...]", 200 - (kept.len() - 1)));
    assert_eq!(kept[..cut], lines[..cut]);
    assert_eq!(kept[cut + 1..], lines[lines.len() - (kept.len() - cut - 1)..]);
    assert!(len16(&kept.join("\n")) < 4100);
}

// "cuts inside a line too long to keep whole, where dropping it would leave almost nothing"
#[test]
fn cuts_inside_a_line_too_long_to_keep_whole_where_dropping_it_would_leave_almost_nothing() {
    let _serial = serial();
    let kept = excerpt(&format!("FAIL test a\nAssertionError: {}\n1 failed", "x".repeat(10_000)), REPORT_CHARS);
    assert!(kept.starts_with("FAIL test a\nAssertionError: xxx"));
    assert!(kept.ends_with("xxx\n1 failed"));
    assert!(matches(&kept, "characters cut", ""));
    assert!(len16(&kept) > 3900 && len16(&kept) < 4100, "{}", len16(&kept));
}

// "keeps as many characters as it is given"
#[test]
fn keeps_as_many_characters_as_it_is_given() {
    let _serial = serial();
    let lines: Vec<String> = (0..200).map(|at| format!("clone {at}")).collect();
    assert!(len16(&excerpt(&lines.join("\n"), 300.0)) < 340);
    assert_eq!(excerpt(&lines.join("\n"), 100_000.0), lines.join("\n"));
}

// A compared gate with no report from the turn start ran, and nothing judged what it said.
#[test]
fn shows_a_compared_gate_nothing_judged_apart_from_the_green_in_the_colour_of_a_gate_out_of_time() {
    let _serial = serial();
    let outcomes = vec![Outcome { not_compared: true, ..outcome("dead", true) }, outcome("lint", true)];
    let said = summary(&ran(outcomes, &[], 20.0), "", &no_waiver());
    assert_eq!(shown(&said), ["● gates  1/2 gates green in 20 ms · 1 not compared", "○ dead 10 ms", "✓ lint 10 ms"]);
    assert!(said.starts_with("\x1b[1;33m● gates"), "{said:?}");
}

// "names, after a red gate that runs in each project, the projects it failed in"
#[test]
fn names_after_a_red_gate_that_runs_in_each_project_the_projects_it_failed_in() {
    let _serial = serial();
    let outcomes = vec![
        Outcome { projects: strings(&["api", "jobs"]), ..outcome_in("vet", false, 1200.0) },
        outcome("lint", true),
    ];
    assert_eq!(
        shown(&summary(&ran(outcomes, &[], 1300.0), "", &no_waiver())),
        ["● gates  1/2 gates green in 1.3 s", "✗ vet [api, jobs] 1.2 s", "✓ lint 10 ms"]
    );
}

// "names, after a gate out of time, the projects it did not judge"
#[test]
fn names_after_a_gate_out_of_time_the_projects_it_did_not_judge() {
    let _serial = serial();
    let outcomes =
        vec![Outcome { timed_out: true, projects: strings(&["jobs"]), ..outcome_in("vet", false, 45_000.0) }];
    assert_eq!(shown(&summary(&ran(outcomes, &[], 45_000.0), "", &no_waiver()))[1], "⏱ vet [jobs] 45.0 s");
}

// "names the projects of a gate the agent waived too"
#[test]
fn names_the_projects_of_a_gate_the_agent_waived_too() {
    let _serial = serial();
    let outcomes = vec![Outcome { projects: strings(&["jobs"]), ..outcome_in("vet", false, 1200.0) }];
    let waived = vec![("vet".to_string(), "the report is wrong".to_string())];
    assert_eq!(shown(&summary(&ran(outcomes, &[], 1300.0), "", &waived))[1], "⚠︎ vet [jobs] 1.2 s");
}

// "totals, then each failure, then the passes on one line, slowest first"
#[test]
fn totals_then_each_failure_then_the_passes_on_one_line_slowest_first() {
    let _serial = serial();
    let outcomes =
        vec![outcome_in("lint", true, 300.0), outcome_in("tests", false, 5000.0), outcome_in("clones", true, 900.0)];
    assert_eq!(
        shown(&summary(&ran(outcomes, &[], 5100.0), "the agent is sent back to fix it", &no_waiver())),
        [
            "● gates  2/3 gates green in 5.1 s · the agent is sent back to fix it",
            "✗ tests 5.0 s",
            "✓ clones 900 ms  ✓ lint 300 ms",
        ]
    );
}

// "names six passes, then counts the rest"
#[test]
fn names_six_passes_then_counts_the_rest() {
    let _serial = serial();
    let outcomes: Vec<Outcome> =
        (0..8).map(|index| outcome_in(&format!("i{index}"), true, 100.0 - f64::from(index))).collect();
    let lines = shown(&summary(&ran(outcomes, &[], 200.0), "", &no_waiver()));
    let last = lines.last().cloned().unwrap_or_default();
    assert!(matches(&last, r"✓ i5 95 ms {2}\.\.\. \+2$", ""), "{last}");
}

// "names every pass, six to a line, when the repo asks for all of them"
#[test]
fn names_every_pass_six_to_a_line_when_the_repo_asks_for_all_of_them() {
    let _serial = serial();
    let outcomes: Vec<Outcome> =
        (0..8).map(|index| outcome_in(&format!("i{index}"), true, 100.0 - f64::from(index))).collect();
    let turn = CheckedTurn { show_all_passes: true, ..ran(outcomes, &[], 200.0) };
    assert_eq!(
        shown(&summary(&turn, "", &no_waiver()))[1..],
        ["✓ i0 100 ms  ✓ i1 99 ms  ✓ i2 98 ms  ✓ i3 97 ms  ✓ i4 96 ms  ✓ i5 95 ms", "✓ i6 94 ms  ✓ i7 93 ms"]
    );
}

// "names the gates the turn did not concern, after the passes"
#[test]
fn names_the_gates_the_turn_did_not_concern_after_the_passes() {
    let _serial = serial();
    let turn = ran(vec![outcome_in("lint", true, 2000.0)], &["tests", "clones"], 2100.0);
    let lines = shown(&summary(&turn, "", &no_waiver()));
    assert_eq!(lines[0], "● gates  1/1 gates green in 2.1 s · 2 skipped");
    assert_eq!(lines.last().map(String::as_str), Some("- tests  - clones  · no matching file changed"));
}

// "says how the stop ends, even when every gate passes"
#[test]
fn says_how_the_stop_ends_even_when_every_gate_passes() {
    let _serial = serial();
    let first = |text: String| shown(&text).first().cloned().unwrap_or_default();
    let stopped =
        summary(&ran(vec![outcome_in("lint", false, 10.0)], &[], 20.0), "stopped after 5 send-backs", &no_waiver());
    assert!(matches(&first(stopped), "5 send-backs$", ""));
    let after = summary(&ran(vec![outcome_in("lint", true, 10.0)], &[], 20.0), "after 1 send-back", &no_waiver());
    assert!(matches(&first(after), "· after 1 send-back$", ""));
}

// "says when the turn changed no file"
#[test]
fn says_when_the_turn_changed_no_file() {
    let _serial = serial();
    let turn = no_gate_ran(&[]);
    assert_eq!(shown(&summary(&turn, "", &no_waiver())), ["● gates", "✓ no file changed"]);
    assert_eq!(shown(&summary(&turn, "after 1 send-back", &no_waiver()))[0], "● gates · after 1 send-back");
}

// "says when the turn changed files no gate looks at, and names the skipped ones"
#[test]
fn says_when_the_turn_changed_files_no_gate_looks_at_and_names_the_skipped_ones() {
    let _serial = serial();
    let turn = no_gate_ran(&["a.swift", "b.md"]);
    assert_eq!(
        shown(&summary(&turn, "", &no_waiver())),
        ["● gates  no gate looks at the 2 changed files", "- lint  · no matching file changed"]
    );
}

// "ends with the note of the check"
#[test]
fn ends_with_the_note_of_the_check() {
    let _serial = serial();
    let turn = CheckedTurn {
        note: Some("no turn start recorded".into()),
        ..ran(vec![outcome_in("lint", true, 10.0)], &[], 20.0)
    };
    assert_eq!(shown(&summary(&turn, "", &no_waiver())).last().map(String::as_str), Some("no turn start recorded"));
}

// "give each gate of a check a status, with its report when it failed or broke, for a tool to read"
#[test]
fn give_each_gate_of_a_check_a_status_with_its_report_when_it_failed_or_broke_for_a_tool_to_read() {
    let _serial = serial();
    let turn = CheckedTurn {
        note: Some("dead not run, its entry is wrong: run is missing\nthe turn changed .gates.json".into()),
        ..ran(
            vec![
                outcome_in("lint", false, 900.0),
                outcome_in("typecheck", true, 1100.0),
                Outcome { output: "Cannot find module".into(), broken: true, ..outcome_in("tests", false, 40.0) },
                Outcome { timed_out: true, ..outcome_in("clones", false, 5000.0) },
            ],
            &["format"],
            7040.0,
        )
    };
    assert_eq!(
        results(&turn),
        json!({
            "ok": false,
            "durationMs": 7040,
            "gates": [
                { "name": "lint", "status": "failed", "durationMs": 900, "report": "lint report" },
                { "name": "typecheck", "status": "passed", "durationMs": 1100 },
                { "name": "tests", "status": "broken", "durationMs": 40, "report": "Cannot find module" },
                { "name": "clones", "status": "timed-out", "durationMs": 5000 },
                { "name": "format", "status": "skipped" },
            ],
            "notes": ["dead not run, its entry is wrong: run is missing", "the turn changed .gates.json"],
        })
    );
}

// "are not ok with a gate out of time: nothing judged it"
#[test]
fn are_not_ok_with_a_gate_out_of_time_nothing_judged_it() {
    let _serial = serial();
    let turn = ran(
        vec![outcome_in("lint", true, 10.0), Outcome { timed_out: true, ..outcome_in("clones", false, 5000.0) }],
        &[],
        20.0,
    );
    assert_eq!(
        results(&turn),
        json!({
            "ok": false,
            "durationMs": 20,
            "gates": [
                { "name": "lint", "status": "passed", "durationMs": 10 },
                { "name": "clones", "status": "timed-out", "durationMs": 5000 },
            ],
            "notes": [],
        })
    );
}

fn block(dir: &str, output: &str) -> Block {
    Block { dir: dir.into(), output: output.into() }
}

fn vet(blocks: Vec<Block>) -> Outcome {
    Outcome { output: "unused".into(), blocks: Some(blocks), ..outcome("vet", false) }
}

// reports of report.ts is given the outcomes and the wording alone.
fn turn_of(outcomes: Vec<Outcome>, wording: Wording) -> CheckedTurn {
    CheckedTurn { outcomes, wording, ..Default::default() }
}

// "holds a block per project, under its folder, and none for the root of the repo"
#[test]
fn holds_a_block_per_project_under_its_folder_and_none_for_the_root_of_the_repo() {
    let _serial = serial();
    let outcomes = vec![vet(vec![block(".", "root.go:1: a problem"), block("jobs", "main.go:2: another")])];
    assert_eq!(
        reports_of(&turn_of(outcomes, Wording::default())),
        ["## vet\nroot.go:1: a problem\n\nin jobs, paths relative to it:\nmain.go:2: another"]
    );
}

// "shares the characters of the gate between its blocks: a short one whole, and no heading cut"
#[test]
fn shares_the_characters_of_the_gate_between_its_blocks_a_short_one_whole_and_no_heading_cut() {
    let _serial = serial();
    let outcomes = vec![vet(vec![block("api", &long()), block("jobs", "main.go:2: another")])];
    let wording = wording_of(vec![Gate { max_report_chars: Some(600.0), ..worded("vet") }]);
    let report = reports_of(&turn_of(outcomes, wording)).first().cloned().unwrap_or_default();
    assert!(matches(&report, r"^## vet\nin api, paths relative to it:\nmain\.go:0: a problem\n", ""), "{report}");
    assert!(matches(&report, "lines cut", ""), "{report}");
    assert!(
        report.ends_with("main.go:199: a problem\n\nin jobs, paths relative to it:\nmain.go:2: another"),
        "{report}"
    );
    assert!(len16(&report) < 800, "{}", len16(&report));
}

// "ends with the projects the gate ran out of time for"
#[test]
fn ends_with_the_projects_the_gate_ran_out_of_time_for() {
    let _serial = serial();
    let outcomes = vec![Outcome { unjudged: strings(&["jobs", "web"]), ..vet(vec![block("api", "a problem")]) }];
    assert_eq!(
        reports_of(&turn_of(outcomes, Wording::default())),
        ["## vet\nin api, paths relative to it:\na problem\n\nout of time, so not judged: jobs, web"]
    );
}

// "omits the lines the gate omits in each block"
#[test]
fn omits_the_lines_the_gate_omits_in_each_block() {
    let _serial = serial();
    let outcomes = vec![vet(vec![block("api", "a problem\n  at frame"), block("jobs", "  at frame\nb")])];
    let wording = wording_of(vec![Gate { omit_lines: Some("^\\s+at ".into()), ..worded("vet") }]);
    assert_eq!(
        reports_of(&turn_of(outcomes, wording)),
        ["## vet\nin api, paths relative to it:\na problem\n\nin jobs, paths relative to it:\nb"]
    );
}
